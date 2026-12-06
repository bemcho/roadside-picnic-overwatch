//! The GPU governor: steps the sun's shadow quality up while the GPU has time
//! to spare in each frame and down when it overruns, judged by the GPU time
//! the timestamp queries measure (`gpu_time`) against the frame budget.
//!
//! The knobs are the ones that change without compiling a pipeline: the
//! shadow cascades (uniforms) and the shadow map's size (a texture in Bevy's
//! per-frame texture cache). The card's size still decides the starting level
//! (`GpuTier`), and `--gpu-tier` pins it there.

use bevy::ecs::system::SystemParam;
use bevy::light::{
    CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLightShadowMap, PointLightShadowMap,
};
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::window::{Monitor, PresentMode, PrimaryMonitor, PrimaryWindow};

use crate::assets::gpu_scans::{GpuScans, GpuTier, TierLevel};
use crate::launch::LaunchOptions;
use crate::states::InGamePhase;

use super::gpu_time::{GpuFrameTime, read_gpu_frame_time};

/// One rung of the ladder: how the sun's shadows are drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowLevel {
    pub name: &'static str,
    pub cascades: usize,
    /// Width and height of each cascade's map (a power of two).
    pub map_size: usize,
    /// Scales how far from the camera shadows are drawn.
    pub reach: f32,
}

/// The ladder, cheapest first. `BALANCED` is the game's look before the
/// governor (Bevy's four 2048 px cascades).
pub const LADDER: [ShadowLevel; 6] = [
    ShadowLevel {
        name: "Low",
        cascades: 2,
        map_size: 1024,
        reach: 0.6,
    },
    ShadowLevel {
        name: "Reduced",
        cascades: 3,
        map_size: 2048,
        reach: 0.8,
    },
    ShadowLevel {
        name: "Balanced",
        cascades: 4,
        map_size: 2048,
        reach: 1.0,
    },
    ShadowLevel {
        name: "High",
        cascades: 4,
        map_size: 4096,
        reach: 1.0,
    },
    ShadowLevel {
        name: "Extended",
        cascades: 4,
        map_size: 4096,
        reach: 1.5,
    },
    ShadowLevel {
        name: "Precision",
        cascades: 4,
        map_size: 8192,
        reach: 2.0,
    },
];
pub const BALANCED: usize = 2;
const TOP: usize = LADDER.len() - 1;
const EXTENDED: usize = TOP - 1;

/// Bevy allocates one D32 texture array shared across views, including spot
/// maps.
fn large_shadow_bytes(directional_lights: usize, spot_lights: usize) -> u64 {
    let layers = (directional_lights * LADDER[TOP].cascades + spot_lights).max(1);
    layers as u64 * LADDER[TOP].map_size as u64 * LADDER[TOP].map_size as u64 * 4
}

/// Reserve growth between driver readings: one new array and room for
/// another if the descriptor changes again (e.g. a headlamp toggle).
/// Sleeping cameras can retain expired cached arrays; the driver measures
/// those allocations, not this reservation.
fn precision_shadow_reservation(directional_lights: usize, spot_lights: usize) -> u64 {
    // The sun and moon hand off shadows: allow for one even if neither
    // casts them at this instant. Include hidden spotlights in the cap.
    let largest = large_shadow_bytes(directional_lights.max(1), spot_lights);
    // Even an identical descriptor may need a new array after cache expiry.
    2 * largest
}

/// GPU time, as a share of the frame budget, under which a window counts as
/// headroom, and over which as an overrun. Between them the level holds.
const UP_BELOW: f32 = 0.85;
const DOWN_ABOVE: f32 = 1.0;
/// The whole frame, as a share of the budget, up to which frames are on time
/// (vsync jitter stays under it).
const FRAME_ON_TIME: f32 = 1.1;
/// Seconds of samples averaged into one judgement.
const WINDOW_SECONDS: f32 = 1.0;
/// Windows in a row it takes to step up (sustained headroom) or down.
const UP_WINDOWS: u32 = 5;
const DOWN_WINDOWS: u32 = 2;
/// Seconds after a step whose samples are dropped: the new shadow maps are
/// allocated then.
const SETTLE_SECONDS: f32 = 1.0;
/// Seconds a level stepped down from is barred, doubling each time it fails
/// again up to the most; a level that held longer than the most before
/// failing starts over from the least.
const RETRY_SECONDS: f32 = 60.0;
const RETRY_MAX_SECONDS: f32 = 480.0;
/// The frame rate judged when the display's is unknown, higher, or not waited for.
const DEFAULT_TARGET_FPS: f32 = 60.0;

impl ShadowLevel {
    /// The sun's cascades with the camera `distance` metres from its focus:
    /// shadows out to 2.5 times that (150 m to 3 km), times the reach, the
    /// first cascade ending at half of it.
    pub fn cascades_at(&self, distance: f32) -> CascadeShadowConfig {
        let maximum_distance = (distance * 2.5).clamp(150.0, 3_000.0) * self.reach;
        // Bevy's default is 4 cascades, 1 where WebGL2 allows no more.
        let most = CascadeShadowConfigBuilder::default().num_cascades;
        CascadeShadowConfigBuilder {
            num_cascades: self.cascades.min(most),
            maximum_distance,
            first_cascade_far_bound: (distance * 0.5).max(10.0),
            ..default()
        }
        .build()
    }
}

/// The level a tier starts at: today's look on Modest and Strong cards, one
/// rung up on Exceptional ones and the previous ceiling on Ultra.
pub fn start_level(tier: TierLevel) -> usize {
    match tier {
        TierLevel::Modest | TierLevel::Strong => BALANCED,
        TierLevel::Exceptional => BALANCED + 1,
        TierLevel::Ultra => EXTENDED,
    }
}

/// Milliseconds the GPU may take per frame: `target_fps`'s interval when
/// given; otherwise the display's refresh interval (`refresh_mhz`, waited for
/// when `vsync`), never shorter than 60 FPS's, lengthened to the CPU's own
/// frame (`cpu_ms`), as GPU work inside it costs no frame rate, but to twice
/// the interval at most (30 FPS on a 60 Hz display), so a hitch is no headroom.
pub fn frame_budget_ms(
    refresh_mhz: Option<u32>,
    vsync: bool,
    target_fps: Option<f32>,
    cpu_ms: f32,
) -> f32 {
    let fastest = 1000.0 / DEFAULT_TARGET_FPS;
    if let Some(fps) = target_fps {
        return 1000.0 / fps;
    }
    let target = refresh_mhz
        .filter(|&mhz| vsync && mhz > 0)
        .map_or(fastest, |mhz| (1_000_000.0 / mhz as f32).max(fastest));
    target.max(cpu_ms.min(2.0 * target))
}

/// One window of samples: GPU time and the whole frame as shares of the budget.
#[derive(Default, Debug)]
struct Samples {
    start: f32,
    sum: f32,
    frame_sum: f32,
    count: u32,
}

/// The shadow level and the controller that moves it.
#[derive(Resource, Debug)]
pub struct GpuQuality {
    level: usize,
    ceiling: usize,
    window: Samples,
    under: u32,
    over: u32,
    settle_until: f32,
    /// When the current level was entered.
    entered: f32,
    /// Per level: barred until, and the next bar's length.
    barred_until: [f32; LADDER.len()],
    backoff: [f32; LADDER.len()],
}

impl Default for GpuQuality {
    fn default() -> Self {
        Self::starting_at(BALANCED)
    }
}

impl GpuQuality {
    pub fn starting_at(level: usize) -> Self {
        Self {
            level: level.min(EXTENDED),
            ceiling: EXTENDED,
            window: Samples::default(),
            under: 0,
            over: 0,
            settle_until: 0.0,
            entered: 0.0,
            barred_until: [0.0; LADDER.len()],
            backoff: [RETRY_SECONDS; LADDER.len()],
        }
    }

    fn for_tier(tier: TierLevel) -> Self {
        let mut quality = Self::starting_at(start_level(tier));
        if tier == TierLevel::Ultra {
            quality.ceiling = TOP;
        }
        quality
    }

    pub fn level(&self) -> usize {
        self.level
    }

    pub fn shadows(&self) -> ShadowLevel {
        LADDER[self.level]
    }

    /// Takes one frame's `gpu_ms` and whole `frame_ms` against `budget_ms` at
    /// `now` seconds, and says whether the level changed.
    pub fn observe(
        &mut self,
        now: f32,
        gpu_ms: f32,
        frame_ms: f32,
        budget_ms: f32,
        large_shadow_room: bool,
    ) -> bool {
        if now < self.settle_until || budget_ms <= 0.0 {
            return false;
        }
        if self.window.count == 0 {
            self.window.start = now;
        } else if now - self.window.start >= WINDOW_SECONDS {
            let count = self.window.count as f32;
            let (gpu, frame) = (self.window.sum / count, self.window.frame_sum / count);
            self.window = Samples {
                start: now,
                ..default()
            };
            if self.judge(now, gpu, frame <= FRAME_ON_TIME, large_shadow_room) {
                return true;
            }
        }
        self.window.sum += gpu_ms / budget_ms;
        self.window.frame_sum += frame_ms / budget_ms;
        self.window.count += 1;
        false
    }

    /// Counts a closed window whose mean GPU time was `gpu` of the budget,
    /// and steps when enough in a row say so. Headroom counts only while the
    /// frames came `on_time`: when something else makes them late, more
    /// shadows cost it too (their casters are culled and queued on the CPU).
    fn judge(&mut self, now: f32, gpu: f32, on_time: bool, large_shadow_room: bool) -> bool {
        (self.under, self.over) = if gpu < UP_BELOW && on_time {
            (self.under + 1, 0)
        } else if gpu > DOWN_ABOVE {
            (0, self.over + 1)
        } else {
            (0, 0)
        };
        if self.over >= DOWN_WINDOWS && self.level > 0 {
            self.bar_level(now);
            self.step_to(self.level - 1, now);
            true
        } else if self.under >= UP_WINDOWS
            && self.level < self.ceiling
            && (self.level < EXTENDED || large_shadow_room)
            && now >= self.barred_until[self.level + 1]
        {
            self.step_to(self.level + 1, now);
            true
        } else {
            false
        }
    }

    /// Bars the current level, which overran, from coming back for a while:
    /// twice as long as last time, or the least if it held long before.
    fn bar_level(&mut self, now: f32) {
        let level = self.level;
        let bar = if now - self.entered > RETRY_MAX_SECONDS {
            RETRY_SECONDS
        } else {
            self.backoff[level]
        };
        self.barred_until[level] = now + bar;
        self.backoff[level] = (bar * 2.0).min(RETRY_MAX_SECONDS);
    }

    fn step_to(&mut self, level: usize, now: f32) {
        self.level = level;
        self.under = 0;
        self.over = 0;
        self.window = Samples::default();
        self.settle_until = now + SETTLE_SECONDS;
        self.entered = now;
    }
}

/// Steps the sun's shadows with the GPU's measured headroom, from the tier's
/// starting level; `--gpu-tier` pins the level there.
pub struct GpuGovernorPlugin;

impl Plugin for GpuGovernorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GpuQuality>()
            .init_resource::<MainCpuTime>()
            .add_systems(Startup, start_gpu_quality)
            .add_systems(First, note_main_frame_start)
            .add_systems(Last, note_main_cpu_time)
            .add_systems(
                Update,
                (
                    govern_gpu_quality
                        .after(read_gpu_frame_time)
                        .run_if(governor_unpinned),
                    size_shadow_maps.run_if(resource_changed::<GpuQuality>),
                )
                    .chain(),
            );
    }
}

/// The main app's CPU time per frame (`First` to `Last`), smoothed: the
/// frame the CPU takes whatever the GPU does.
#[derive(Resource, Default, Debug)]
pub struct MainCpuTime {
    pub ms: f32,
    started: Option<Instant>,
}

fn note_main_frame_start(mut cpu: ResMut<MainCpuTime>) {
    cpu.started = Some(Instant::now());
}

fn note_main_cpu_time(mut cpu: ResMut<MainCpuTime>) {
    if let Some(started) = cpu.started.take() {
        let ms = started.elapsed().as_secs_f32() * 1000.0;
        cpu.ms += (ms - cpu.ms) * 0.1;
    }
}

/// Starts the shadows at the settled tier's level.
fn start_gpu_quality(
    tier: Res<GpuTier>,
    mut quality: ResMut<GpuQuality>,
    points: Option<ResMut<PointLightShadowMap>>,
) {
    *quality = GpuQuality::for_tier(tier.level());
    if tier.level() == TierLevel::Ultra
        && let Some(mut points) = points
    {
        points.size = 2048;
    }
    info!("GPU: shadows start at {}", quality.shadows().name);
}

/// `--gpu-tier` pins the level at the tier's start.
fn governor_unpinned(launch: Option<Res<LaunchOptions>>) -> bool {
    launch.is_none_or(|launch| launch.gpu_tier.is_none())
}

#[derive(SystemParam)]
struct GovernorInputs<'w, 's> {
    monitors: Query<'w, 's, &'static Monitor, With<PrimaryMonitor>>,
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    scans: Option<ResMut<'w, GpuScans>>,
    phase: Option<Res<'w, State<InGamePhase>>>,
    directional: Query<'w, 's, &'static DirectionalLight>,
    spots: Query<'w, 's, &'static SpotLight>,
}

impl GovernorInputs<'_, '_> {
    fn shadow_bytes(&self) -> u64 {
        let directional = self
            .directional
            .iter()
            .filter(|light| light.shadow_maps_enabled)
            .count();
        let spots = self
            .spots
            .iter()
            .filter(|light| light.shadow_maps_enabled)
            .count();
        precision_shadow_reservation(directional, spots)
    }
}

/// Feeds each frame's GPU time, once reported, to the governor against the
/// frame budget, checks Precision memory pressure independently, and logs a step.
fn govern_gpu_quality(
    gpu: Res<GpuFrameTime>,
    cpu: Res<MainCpuTime>,
    launch: Option<Res<LaunchOptions>>,
    time: Res<Time<Real>>,
    mut quality: ResMut<GpuQuality>,
    mut inputs: GovernorInputs,
) {
    let now = time.elapsed_secs();
    let cap = launch.as_ref().and_then(|launch| launch.vram_gb);
    let shadow_bytes = if quality.ceiling == TOP && quality.level >= EXTENDED {
        inputs.shadow_bytes()
    } else {
        0
    };

    // Memory pressure is independent of the timestamp feed and the game's
    // phase. Scan admission in Last must see the reserve, or the downgrade,
    // even during the settle window or a pause.
    if quality.level == TOP
        && !inputs
            .scans
            .as_mut()
            .is_some_and(|scans| scans.reserve_shadows(shadow_bytes, cap))
    {
        quality.bar_level(now);
        quality.step_to(EXTENDED, now);
        if let Some(scans) = inputs.scans.as_mut() {
            scans.release_shadows();
        }
        info!("GPU: shadows Precision -> Extended (VRAM budget)");
        return;
    }
    if !inputs
        .phase
        .as_ref()
        .is_some_and(|phase| *phase.get() == InGamePhase::Running)
    {
        return;
    }
    let (true, Some(gpu_ms)) = (gpu.fresh, gpu.ms) else {
        return;
    };
    let refresh = inputs
        .monitors
        .iter()
        .next()
        .and_then(|monitor| monitor.refresh_rate_millihertz);
    let vsync = inputs.windows.single().is_ok_and(|window| {
        matches!(
            window.present_mode,
            PresentMode::AutoVsync | PresentMode::Fifo | PresentMode::FifoRelaxed
        )
    });
    let target = launch.as_ref().and_then(|launch| launch.target_fps);
    let room = quality.ceiling == TOP
        && quality.level == EXTENDED
        && inputs
            .scans
            .as_ref()
            .is_some_and(|scans| scans.shadow_room(shadow_bytes, cap));
    let budget = frame_budget_ms(refresh, vsync, target, cpu.ms);
    let from = quality.shadows().name;
    let was_precision = quality.level == TOP;
    if quality.bypass_change_detection().observe(
        now,
        gpu_ms,
        time.delta_secs() * 1000.0,
        budget,
        room,
    ) {
        if let Some(scans) = inputs.scans.as_mut() {
            if quality.level == TOP {
                // Same exclusive resource borrow as the room check above.
                let reserved = scans.reserve_shadows(shadow_bytes, cap);
                debug_assert!(reserved);
            } else if was_precision {
                scans.release_shadows();
            }
        }
        quality.set_changed();
        info!(
            "GPU: shadows {from} -> {} (frame budget {budget:.1} ms)",
            quality.shadows().name
        );
    }
}

/// Gives the sun's shadow maps the level's size. Bevy allocates them in its
/// per-frame texture cache, so the new size takes one allocation.
fn size_shadow_maps(quality: Res<GpuQuality>, map: Option<ResMut<DirectionalLightShadowMap>>) {
    if let Some(mut map) = map {
        map.size = quality.shadows().map_size;
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    /// Feeds `seconds` of 60 FPS samples at `share` of a 16.7 ms budget from
    /// `*now`, and returns the levels it stepped to.
    fn run(quality: &mut GpuQuality, now: &mut f32, seconds: f32, share: f32) -> Vec<usize> {
        let mut steps = Vec::new();
        let end = *now + seconds;
        while *now < end {
            if quality.observe(*now, share * 16.7, 16.7, 16.7, true) {
                steps.push(quality.level());
            }
            *now += 1.0 / 60.0;
        }
        steps
    }

    #[test]
    fn a_frame_late_for_another_reason_does_not_step_up() {
        // The GPU idles half the budget, but the frames come at 30 FPS:
        // the CPU or the render thread is late, and more shadows cost them.
        let mut quality = GpuQuality::starting_at(BALANCED);
        let mut now = 0.0;
        let mut stepped = false;
        while now < 30.0 {
            stepped |= quality.observe(now, 0.5 * 16.7, 33.4, 16.7, true);
            now += 1.0 / 30.0;
        }
        assert!(!stepped, "now at {}", quality.shadows().name);
        assert!(
            run(&mut quality, &mut now, 4.5, 0.5).is_empty(),
            "frames on time again count five windows from zero"
        );
        // The window open when they came back still holds late frames.
        assert_eq!(run(&mut quality, &mut now, 2.0, 0.5), [BALANCED + 1]);
    }

    #[test]
    fn a_frame_a_little_late_still_has_headroom() {
        // Vsync jitter: frames 5% over the interval are on time.
        let mut quality = GpuQuality::starting_at(BALANCED);
        let mut now = 0.0;
        let mut steps = Vec::new();
        while now < 6.5 {
            if quality.observe(now, 0.5 * 16.7, 17.5, 16.7, true) {
                steps.push(quality.level());
            }
            now += 1.0 / 60.0;
        }
        assert_eq!(steps, [BALANCED + 1]);
    }

    #[test]
    fn sustained_headroom_steps_up_one_level_at_a_time() {
        let mut quality = GpuQuality::starting_at(BALANCED);
        let mut now = 0.0;
        assert!(
            run(&mut quality, &mut now, 4.5, 0.5).is_empty(),
            "five windows first"
        );
        assert_eq!(run(&mut quality, &mut now, 1.0, 0.5), [3]);
        assert!(
            run(&mut quality, &mut now, 5.3, 0.5).is_empty(),
            "the settle second, then five windows again"
        );
        assert_eq!(run(&mut quality, &mut now, 1.0, 0.5), [4]);
        assert!(
            run(&mut quality, &mut now, 30.0, 0.5).is_empty(),
            "the top holds"
        );
    }

    #[test]
    fn between_the_thresholds_the_level_holds() {
        let mut quality = GpuQuality::starting_at(BALANCED);
        let mut now = 0.0;
        assert!(run(&mut quality, &mut now, 60.0, 0.92).is_empty());
        assert_eq!(quality.level(), BALANCED);
    }

    #[test]
    fn sustained_overrun_steps_down_to_low_and_no_further() {
        let mut quality = GpuQuality::starting_at(BALANCED);
        let mut now = 0.0;
        assert!(
            run(&mut quality, &mut now, 1.5, 1.3).is_empty(),
            "one window is a blip"
        );
        assert_eq!(run(&mut quality, &mut now, 1.0, 1.3), [1]);
        assert_eq!(run(&mut quality, &mut now, 3.5, 1.3), [0]);
        assert!(run(&mut quality, &mut now, 30.0, 1.3).is_empty());
    }

    #[test]
    fn a_single_window_over_between_headroom_resets_the_count() {
        let mut quality = GpuQuality::starting_at(BALANCED);
        let mut now = 0.0;
        assert!(run(&mut quality, &mut now, 3.5, 0.5).is_empty());
        assert!(run(&mut quality, &mut now, 1.0, 1.3).is_empty());
        assert!(
            run(&mut quality, &mut now, 4.0, 0.5).is_empty(),
            "headroom counts from zero again"
        );
    }

    #[test]
    fn samples_right_after_a_step_are_dropped() {
        let mut quality = GpuQuality::starting_at(BALANCED);
        let mut now = 0.0;
        assert_eq!(run(&mut quality, &mut now, 2.5, 1.3), [1]);
        // The new maps' allocation spikes the first second; it must not count.
        assert!(run(&mut quality, &mut now, 0.4, 5.0).is_empty());
        assert!(run(&mut quality, &mut now, 1.5, 0.9).is_empty());
        assert_eq!(quality.level(), 1);
    }

    #[test]
    fn a_level_that_failed_is_barred_and_backs_off() {
        let mut quality = GpuQuality::starting_at(BALANCED);
        let mut now = 0.0;
        // Up to High, which overruns: back to Balanced, High barred for 60 s.
        assert_eq!(run(&mut quality, &mut now, 5.5, 0.5), [3]);
        assert_eq!(run(&mut quality, &mut now, 3.0, 1.3), [2]);
        let failed = now;
        let seconds = failed + 59.0 - now;
        assert!(run(&mut quality, &mut now, seconds, 0.5).is_empty());
        assert_eq!(run(&mut quality, &mut now, 2.0, 0.5), [3]);
        // Fails again: barred for 120 s now.
        assert_eq!(run(&mut quality, &mut now, 3.0, 1.3), [2]);
        let failed = now;
        let seconds = failed + 118.0 - now;
        assert!(run(&mut quality, &mut now, seconds, 0.5).is_empty());
        assert_eq!(run(&mut quality, &mut now, 2.5, 0.5), [3]);
    }

    #[test]
    fn a_level_that_held_long_before_failing_is_barred_the_least() {
        let mut quality = GpuQuality::starting_at(BALANCED);
        let mut now = 0.0;
        assert_eq!(run(&mut quality, &mut now, 5.5, 0.5), [3]);
        assert_eq!(run(&mut quality, &mut now, 3.0, 1.3), [2]);
        assert_eq!(run(&mut quality, &mut now, 62.0, 0.5), [3]);
        // Held for ten minutes: a later failure is a new situation.
        assert!(run(&mut quality, &mut now, 600.0, 0.9).is_empty());
        assert_eq!(run(&mut quality, &mut now, 3.0, 1.3), [2]);
        let failed = now;
        let seconds = failed + 62.0 - now;
        assert_eq!(run(&mut quality, &mut now, seconds, 0.5), [3]);
    }

    #[test]
    fn the_budget_is_the_refresh_interval_but_never_past_60_fps() {
        let budget = |mhz, vsync| frame_budget_ms(mhz, vsync, None, 5.0);
        assert!((budget(Some(60_000), true) - 16.667).abs() < 0.01);
        assert!(
            (budget(Some(144_000), true) - 16.667).abs() < 0.01,
            "144 Hz: judged at 60"
        );
        assert!((budget(Some(50_000), true) - 20.0).abs() < 0.01);
        assert!(
            (budget(None, true) - 16.667).abs() < 0.01,
            "unknown refresh"
        );
        assert!(
            (budget(Some(30_000), false) - 16.667).abs() < 0.01,
            "not waiting for vsync: 60 FPS"
        );
    }

    #[test]
    fn a_target_frame_rate_replaces_the_display_and_the_cpu_frame() {
        assert!((frame_budget_ms(Some(60_000), true, Some(30.0), 5.0) - 33.333).abs() < 0.01);
        assert!(
            (frame_budget_ms(Some(60_000), true, Some(120.0), 15.0) - 8.333).abs() < 0.01,
            "asked for, it is the budget whatever the CPU takes"
        );
    }

    #[test]
    fn a_cpu_bound_frame_lends_the_gpu_its_time_down_to_30_fps() {
        let budget = |cpu_ms| frame_budget_ms(Some(60_000), true, None, cpu_ms);
        assert!(
            (budget(25.0) - 25.0).abs() < 0.01,
            "the GPU may take what the CPU does"
        );
        assert!(
            (budget(80.0) - 33.333).abs() < 0.01,
            "a hitch is not headroom"
        );
    }

    #[test]
    fn each_tier_starts_at_its_level() {
        assert_eq!(start_level(TierLevel::Modest), BALANCED);
        assert_eq!(start_level(TierLevel::Strong), BALANCED);
        assert_eq!(start_level(TierLevel::Exceptional), BALANCED + 1);
        assert_eq!(start_level(TierLevel::Ultra), EXTENDED);
    }

    #[test]
    fn balanced_shadows_are_the_games_look_before_the_governor() {
        let fitted = LADDER[BALANCED].cascades_at(40.0);
        let before = CascadeShadowConfigBuilder {
            maximum_distance: 150.0,
            first_cascade_far_bound: 20.0,
            ..default()
        }
        .build();
        assert_eq!(fitted.bounds, before.bounds);
        assert_eq!(
            LADDER[BALANCED].map_size,
            DirectionalLightShadowMap::default().size
        );
    }

    #[test]
    fn the_level_sets_the_cascade_count_and_reach() {
        let low = LADDER[0].cascades_at(400.0);
        assert_eq!(low.bounds.len(), 2);
        assert!(
            (low.bounds[1] - 1000.0 * 0.6).abs() < 0.5,
            "{:?}",
            low.bounds
        );
        let extended = LADDER[EXTENDED].cascades_at(400.0);
        assert_eq!(extended.bounds.len(), 4);
        assert!((extended.bounds[3] - 1500.0).abs() < 0.5);
        assert_eq!(LADDER[EXTENDED].map_size, 4096);
        let precision = LADDER[TOP].cascades_at(400.0);
        assert_eq!(precision.bounds.len(), 4);
        assert!((precision.bounds[3] - 2000.0).abs() < 0.5);
        assert_eq!(LADDER[TOP].map_size, 8192);
        assert_eq!(large_shadow_bytes(1, 0), 1 << 30);
        assert_eq!(large_shadow_bytes(1, 1), 5 * (1 << 28));
    }

    #[test]
    fn only_ultra_with_memory_headroom_can_climb_to_precision() {
        for tier in [TierLevel::Modest, TierLevel::Strong, TierLevel::Exceptional] {
            let mut quality = GpuQuality::for_tier(tier);
            let mut now = 0.0;
            run(&mut quality, &mut now, 60.0, 0.5);
            assert_eq!(quality.level(), EXTENDED);
        }
        let mut quality = GpuQuality::for_tier(TierLevel::Ultra);
        let mut now = 0.0;
        while now < 30.0 {
            assert!(!quality.observe(now, 8.0, 16.7, 16.7, false));
            now += 1.0 / 60.0;
        }
        assert_eq!(quality.level(), EXTENDED);
        assert_eq!(run(&mut quality, &mut now, 2.0, 0.5), [TOP]);
        assert_eq!(run(&mut quality, &mut now, 4.0, 1.3), [EXTENDED]);
    }

    #[test]
    fn precision_falls_back_on_a_contracted_budget_without_timing_samples() {
        let mut world = World::new();
        let mut quality = GpuQuality::for_tier(TierLevel::Ultra);
        quality.step_to(TOP, 0.0);
        world.insert_resource(quality);
        let mut scans = GpuScans::new(4 << 30);
        scans.note_usage(10 << 30, 15 << 30);
        assert!(scans.reserve_shadows(large_shadow_bytes(1, 0), None));
        // A new reading arrives while an upload is in flight, so the
        // computed scan budget might still reflect the old ceiling.
        scans.note_usage(11 << 30, 12 << 30);
        world.insert_resource(scans);
        world.init_resource::<GpuFrameTime>();
        world.init_resource::<MainCpuTime>();
        world.init_resource::<Time<Real>>();
        world.run_system_once(govern_gpu_quality).expect("runs");
        let quality = world.resource::<GpuQuality>();
        assert_eq!(quality.level(), EXTENDED);
        assert!(quality.barred_until[TOP] > 0.0);
    }

    #[test]
    fn precision_reserves_overlapping_arrays_before_a_headlamp_toggle() {
        let mut world = World::new();
        let mut quality = GpuQuality::for_tier(TierLevel::Ultra);
        // Close the fifth under-budget window on the next governor call.
        quality.under = UP_WINDOWS - 1;
        quality.window = Samples {
            start: 0.0,
            sum: 0.5,
            frame_sum: 1.0,
            count: 1,
        };
        world.insert_resource(quality);
        world.insert_resource(State::new(InGamePhase::Running));
        let mut time = Time::<Real>::default();
        time.advance_by(std::time::Duration::from_secs(1));
        world.insert_resource(time);
        let mut gpu = GpuFrameTime::default();
        gpu.ms = Some(8.0);
        gpu.fresh = true;
        world.insert_resource(gpu);
        world.init_resource::<MainCpuTime>();

        const GIB: u64 = 1 << 30;
        let usage = 7 * GIB;
        let budget = 15 * GIB;
        let mut scans = GpuScans::new(budget - usage - GIB / 2);
        scans.note_usage(usage, budget);
        world.insert_resource(scans);
        world.spawn(DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        });
        // Two lit carrier floods; the headlamp and the three remaining
        // shadow-capable vehicle lamps exist but are initially hidden.
        let spot = || SpotLight {
            shadow_maps_enabled: true,
            ..default()
        };
        for _ in 0..2 {
            world.spawn((spot(), Visibility::Inherited));
        }
        let headlamp = world.spawn((spot(), Visibility::Hidden)).id();
        for _ in 0..3 {
            world.spawn((spot(), Visibility::Hidden));
        }

        world.run_system_once(govern_gpu_quality).expect("promotes");
        assert_eq!(world.resource::<GpuQuality>().level(), TOP);

        // A second descriptor is allocated before the driver can measure
        // the first. Last may spend the entire remaining scan budget.
        world.entity_mut(headlamp).insert(Visibility::Inherited);
        world.run_system_once(govern_gpu_quality).expect("rechecks");
        assert_eq!(world.resource::<GpuQuality>().level(), TOP);
        let scan_room = world.resource::<GpuScans>().budget();
        let overlap = large_shadow_bytes(1, 2) + large_shadow_bytes(1, 3);
        assert!(usage + scan_room + overlap + GIB / 2 <= budget);

        // Budget for two new arrays between readings, not all live arrays.
        assert_eq!(
            usage + scan_room + 2 * large_shadow_bytes(1, 6) + GIB / 2,
            budget
        );
    }

    #[test]
    fn retained_precision_arrays_contract_scan_budget_and_step_down() {
        use crate::assets::gpu_scans::{VramReading, tests::fake_loaded};

        const GIB: u64 = 1 << 30;
        let mut world = World::new();
        let mut quality = GpuQuality::for_tier(TierLevel::Ultra);
        quality.step_to(TOP, 0.0);
        world.insert_resource(quality);
        world.init_resource::<GpuFrameTime>();
        world.init_resource::<MainCpuTime>();
        world.init_resource::<Time<Real>>();
        world.init_resource::<DirectionalLightShadowMap>();
        world.spawn(DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        });
        for _ in 0..6 {
            world.spawn(SpotLight {
                shadow_maps_enabled: true,
                ..default()
            });
        }

        let mut scans = GpuScans::new(9 * GIB);
        for path in ["a", "b", "c"] {
            fake_loaded(&mut scans, path, GIB, 0.0);
        }
        let first = VramReading {
            usage: 8 * GIB + GIB / 2,
            budget: 15 * GIB,
            card: 16 * GIB,
        };
        scans.note_usage(first.usage, first.budget);
        assert!(scans.apply_reading(first, None, 0.0));
        world.insert_resource(scans);
        world.run_system_once(govern_gpu_quality).expect("reserves");
        assert_eq!(world.resource::<GpuQuality>().level(), TOP);
        assert_eq!(world.resource::<GpuScans>().budget(), 4 * GIB);
        world
            .run_system_once(size_shadow_maps)
            .expect("sizes Precision maps");
        assert_eq!(
            world.resource::<DirectionalLightShadowMap>().size,
            LADDER[TOP].map_size
        );

        // The next reading sees the new 8192 px array and two extra arrays
        // still held by sleeping probe cameras. No scans landed in between.
        let retained = VramReading {
            usage: first.usage
                + large_shadow_bytes(1, 4)
                + large_shadow_bytes(1, 5)
                + large_shadow_bytes(1, 6),
            ..first
        };
        assert!(retained.usage + GIB / 2 > retained.budget);
        {
            let mut scans = world.resource_mut::<GpuScans>();
            scans.note_usage(retained.usage, retained.budget);
            assert!(scans.apply_reading(retained, None, 1.0));
            assert_eq!(scans.budget(), 0);
        }
        world
            .resource_mut::<Time<Real>>()
            .advance_by(std::time::Duration::from_secs(1));
        world
            .run_system_once(govern_gpu_quality)
            .expect("steps down");
        world
            .run_system_once(size_shadow_maps)
            .expect("shrinks maps");
        let quality = world.resource::<GpuQuality>();
        assert_eq!(quality.level(), EXTENDED);
        assert_eq!(quality.barred_until[TOP], 1.0 + RETRY_SECONDS);
        assert_eq!(quality.backoff[TOP], 2.0 * RETRY_SECONDS);
        assert_eq!(
            world.resource::<DirectionalLightShadowMap>().size,
            LADDER[EXTENDED].map_size
        );

        let mut scans = world.resource_mut::<GpuScans>();
        let admission = scans.plan(1.0);
        assert_eq!(admission.evict, ["a"]);
        assert!(admission.load.is_empty());
        assert_eq!(scans.resident_bytes(), 2 * GIB);

        // Even when the growth reserve is released on the following reading,
        // the retained arrays are part of the measured non-scan peak. The
        // evicted scan's bytes may still be in usage, as they are here.
        scans.note_usage(retained.usage, retained.budget);
        assert!(scans.apply_reading(retained, None, 2.0));
        assert_eq!(scans.budget(), 2 * GIB + GIB / 4);
    }

    #[test]
    fn point_maps_only_grow_on_ultra() {
        for level in [
            TierLevel::Modest,
            TierLevel::Strong,
            TierLevel::Exceptional,
            TierLevel::Ultra,
        ] {
            let mut world = World::new();
            world.insert_resource(GpuTier::fallback(6.0, Some(level)));
            world.init_resource::<GpuQuality>();
            world.init_resource::<PointLightShadowMap>();
            world.run_system_once(start_gpu_quality).expect("runs");
            assert_eq!(
                world.resource::<PointLightShadowMap>().size,
                if level == TierLevel::Ultra {
                    2048
                } else {
                    1024
                }
            );
        }
    }

    #[test]
    fn a_forced_tier_pins_the_level() {
        let mut world = World::new();
        assert!(world.run_system_once(governor_unpinned).expect("runs"));
        world.insert_resource(LaunchOptions::default());
        assert!(world.run_system_once(governor_unpinned).expect("runs"));
        world.insert_resource(LaunchOptions {
            gpu_tier: Some(TierLevel::Strong),
            ..default()
        });
        assert!(!world.run_system_once(governor_unpinned).expect("runs"));
    }

    #[test]
    fn the_shadows_start_at_the_tiers_level() {
        let mut world = World::new();
        world.insert_resource(GpuTier::fallback(6.0, Some(TierLevel::Exceptional)));
        world.init_resource::<GpuQuality>();
        world.run_system_once(start_gpu_quality).expect("runs");
        assert_eq!(world.resource::<GpuQuality>().level(), BALANCED + 1);
    }
}
