//! Roadside's shadow ladder on `gt_gpu`'s GPU governor, which steps it up
//! while the GPU has time to spare in each frame and down when it overruns.
//!
//! The knobs are the ones that change without compiling a pipeline: the
//! shadow cascades (uniforms, set by the camera from `LADDER`) and the shadow
//! map's size (a texture in Bevy's per-frame texture cache, sized by the
//! governor). The card's size still decides the starting level (`GpuTier`),
//! and `--gpu-tier` pins it there. Precision, the top rung, is Ultra's alone
//! and only while the scan budget has room for its shadow array: this module
//! caps the governor there (`QualityCeiling`) and holds the room it takes.

use bevy::ecs::system::SystemParam;
use bevy::light::{CascadeShadowConfig, CascadeShadowConfigBuilder, PointLightShadowMap};
use bevy::prelude::*;
use gt_gpu::{GpuGovernorPlugin, GpuQuality, QualityCeiling, QualityStart, QualityStepped, Rung};

use crate::assets::gpu_scans::{GpuScans, GpuTier, TierLevel};
use crate::launch::LaunchOptions;
use crate::states::InGamePhase;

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

/// The rung each graphics preset caps the ladder at, after Auto: Low, Medium
/// (`BALANCED`) and High.
pub const PRESET_CAPS: [usize; 3] = [0, BALANCED, BALANCED + 1];

/// The highest rung a preset allows: 0 (Auto), and any index past the list,
/// cap nothing; Low is the bottom rung.
pub fn preset_cap(preset: usize) -> usize {
    preset
        .checked_sub(1)
        .and_then(|index| PRESET_CAPS.get(index))
        .copied()
        .unwrap_or(TOP)
}

/// The two limits on the governor's ceiling: what the card and VRAM allow
/// (`room`, written by `start_shadows` and `cap_shadows`), and the player's
/// preset (`preset`, `read_preset`). The lower one wins.
#[derive(Resource)]
struct ShadowCaps {
    room: usize,
    preset: usize,
}

impl ShadowCaps {
    fn ceiling(&self) -> QualityCeiling {
        QualityCeiling(self.room.min(self.preset))
    }
}

/// Why the ceiling drops under Precision. `gt_gpu` logs the step itself, so
/// this line must not read like one (`GPU: shadows A -> B`).
const NO_PRECISION_ROOM: &str = "GPU: VRAM budget lowers the shadows ceiling to Extended";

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

/// The ladder as the governor sees it: each rung's name and map size.
fn rungs() -> Vec<Rung> {
    LADDER
        .iter()
        .map(|level| Rung {
            name: level.name,
            shadow_map_size: level.map_size,
        })
        .collect()
}

/// Where the governor starts on the tier's card, and how high it may go:
/// Precision only on Ultra (and there only with room, `cap_shadows`).
pub fn quality_start(tier: TierLevel) -> QualityStart {
    let ceiling = if tier == TierLevel::Ultra {
        TOP
    } else {
        EXTENDED
    };
    QualityStart {
        start: start_level(tier),
        ceiling: Some(ceiling),
    }
}

/// Steps the sun's shadows with the GPU's measured headroom, from the tier's
/// starting level; `--gpu-tier` pins the level there and no governor runs.
/// Add it after the `LaunchOptions` resource.
pub struct ShadowGovernorPlugin;

impl Plugin for ShadowGovernorPlugin {
    fn build(&self, app: &mut App) {
        let forced = app
            .world()
            .get_resource::<LaunchOptions>()
            .and_then(|launch| launch.gpu_tier);
        add_shadow_governor(app, forced, std::env::args());
    }
}

/// The governor on `LADDER` (`--target-fps` read from `args`), pinned at the
/// `forced` tier's level, and Roadside's start, ceiling and reserve around it.
fn add_shadow_governor(
    app: &mut App,
    forced: Option<TierLevel>,
    args: impl IntoIterator<Item = String>,
) {
    let pin = forced.map(start_level);
    app.add_plugins(GpuGovernorPlugin {
        ladder: rungs(),
        start: BALANCED,
        ceiling: EXTENDED,
        pin,
        log_noun: "shadows",
        log_noun_plural: true,
        ..GpuGovernorPlugin::from_args(args, InGamePhase::Running)
    })
    .insert_resource(ShadowCaps {
        room: EXTENDED,
        preset: TOP,
    })
    .add_systems(Startup, grow_point_maps_on_ultra)
    // The preset reaches the shadows the frame `gt_settings` takes it, before
    // the governor's `Update` reads the ceiling. Both run whatever the phase.
    .add_systems(
        PreUpdate,
        (read_preset, apply_shadow_ceiling)
            .chain()
            .after(gt_settings::SettingsSystems::Apply),
    );
    if pin.is_none() {
        app.add_systems(Startup, start_shadows)
            .add_systems(PreUpdate, cap_shadows.before(read_preset))
            .add_systems(PostUpdate, hold_precision_room);
    }
}

/// The player's preset, as a cap on the ladder. A pinned `--gpu-tier` level is
/// capped too, and Auto gives the room's own limit back.
fn read_preset(
    mut changes: MessageReader<gt_settings::PresetChanged>,
    mut caps: ResMut<ShadowCaps>,
) {
    for changed in changes.read() {
        let cap = preset_cap(changed.0);
        if caps.preset != cap {
            caps.preset = cap;
        }
    }
}

/// The ceiling the two limits leave. Only ever written when they change: the
/// governor takes each write for a new ceiling.
fn apply_shadow_ceiling(caps: Res<ShadowCaps>, mut ceiling: ResMut<QualityCeiling>) {
    ceiling.set_if_neq(caps.ceiling());
}

/// Ultra cards draw the lamps' shadows at twice Bevy's size.
fn grow_point_maps_on_ultra(tier: Res<GpuTier>, points: Option<ResMut<PointLightShadowMap>>) {
    if tier.level() == TierLevel::Ultra
        && let Some(mut points) = points
    {
        points.size = 2048;
    }
}

/// Starts the governor at the settled tier's level (`PreStartup` settles it),
/// with the room that tier's ceiling leaves.
fn start_shadows(tier: Res<GpuTier>, mut caps: ResMut<ShadowCaps>, mut commands: Commands) {
    let start = quality_start(tier.level());
    caps.room = start.ceiling.unwrap_or(TOP);
    commands.insert_resource(start);
}

/// The lights whose shadows share Bevy's one shadow texture array.
#[derive(SystemParam)]
struct ShadowCasters<'w, 's> {
    directional: Query<'w, 's, &'static DirectionalLight>,
    spots: Query<'w, 's, &'static SpotLight>,
}

impl ShadowCasters<'_, '_> {
    /// The room Precision's arrays need (`precision_shadow_reservation`).
    fn precision_bytes(&self) -> u64 {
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

/// Lets an Ultra card's governor climb to Precision only while the scan
/// budget has room for its arrays, and renews that room each frame Precision
/// holds; without it the ceiling drops and the governor steps down this
/// frame. Every frame, in any phase and whatever the GPU timings: memory
/// pressure does not wait for them, and scan admission (`Last`) must see the
/// reserve or the step down. The ceiling is written only when it changes, as
/// the governor takes each write for a new ceiling.
fn cap_shadows(
    tier: Res<GpuTier>,
    launch: Option<Res<LaunchOptions>>,
    quality: Res<GpuQuality>,
    casters: ShadowCasters,
    mut scans: Option<ResMut<GpuScans>>,
    mut caps: ResMut<ShadowCaps>,
) {
    if tier.level() != TierLevel::Ultra || quality.level < EXTENDED {
        return;
    }
    let cap = launch.and_then(|launch| launch.vram_gb);
    let bytes = casters.precision_bytes();
    let room = scans.as_mut().is_some_and(|scans| {
        if quality.level == TOP {
            scans.reserve_shadows(bytes, cap)
        } else {
            scans.shadow_room(bytes, cap)
        }
    });
    let room = if room { TOP } else { EXTENDED };
    if caps.room != room {
        caps.room = room;
        if room == EXTENDED && quality.level == TOP {
            info!("{NO_PRECISION_ROOM}");
        }
    }
}

/// Takes Precision's room in the frame the governor steps up to it, and lets
/// it go on the step down, before that frame's scan admission (`Last`). A
/// scan measured larger since `cap_shadows` found the room (or a light
/// switched on) can leave none: the ceiling then drops at once, and the
/// governor steps back next frame.
fn hold_precision_room(
    mut steps: MessageReader<QualityStepped>,
    launch: Option<Res<LaunchOptions>>,
    casters: ShadowCasters,
    mut scans: Option<ResMut<GpuScans>>,
    mut caps: ResMut<ShadowCaps>,
    mut ceiling: ResMut<QualityCeiling>,
) {
    let cap = launch.and_then(|launch| launch.vram_gb);
    for step in steps.read() {
        let Some(scans) = scans.as_mut() else {
            continue;
        };
        if step.to == TOP {
            if !scans.reserve_shadows(casters.precision_bytes(), cap) {
                // At once: the ceiling drops here, not one frame later.
                caps.room = EXTENDED;
                let wanted = caps.ceiling();
                if ceiling.set_if_neq(wanted) {
                    info!("{NO_PRECISION_ROOM}");
                }
            }
        } else if step.from == TOP {
            scans.release_shadows();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::Duration;

    use bevy::diagnostic::{Diagnostic, DiagnosticMeasurement, DiagnosticPath, DiagnosticsStore};
    use bevy::ecs::schedule::{ScheduleLabel, SingleThreadedExecutor};
    use bevy::light::DirectionalLightShadowMap;
    use bevy::log::tracing_subscriber::{self, util::SubscriberInitExt};
    use bevy::platform::time::Instant;
    use bevy::state::app::StatesPlugin;
    use bevy::time::TimeUpdateStrategy;
    use gt_gpu::GovernorSystems;

    use super::*;
    use crate::assets::gpu_scans::{VramReading, tests::fake_loaded};

    const GIB: u64 = 1 << 30;
    const FRAME: Duration = Duration::from_micros(16_667);
    /// GPU milliseconds per frame well inside a 60 FPS budget, and over it.
    const HEADROOM_MS: f64 = 1.0;
    const OVERRUN_MS: f64 = 30.0;

    /// The instant the render app stamps a frame's GPU timings with.
    #[derive(Resource)]
    struct GpuClock(Instant);

    /// Scans on a 15 GiB driver budget with room for Precision's arrays.
    fn roomy_scans() -> GpuScans {
        let mut scans = GpuScans::new(4 * GIB);
        scans.note_usage(4 * GIB, 15 * GIB);
        scans
    }

    /// A headless game on a `tier` card (`forced` as `--gpu-tier` would)
    /// with `scans` and the sun, in `Running`, after its first frame.
    fn game_on(tier: TierLevel, forced: bool, scans: GpuScans) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME))
            .insert_resource(State::new(InGamePhase::Running))
            .insert_resource(GpuTier::fallback(6.0, Some(tier)))
            .insert_resource(scans)
            .insert_resource(GpuClock(Instant::now()))
            .init_resource::<DirectionalLightShadowMap>()
            .init_resource::<PointLightShadowMap>();
        app.world_mut().spawn(DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        });
        // The crate's preset message and its `Apply` set: the real app's
        // `settings_plugin` adds them, and the ceiling is ordered after them.
        app.add_message::<gt_settings::PresetChanged>()
            .configure_sets(PreUpdate, gt_settings::SettingsSystems::Apply);
        add_shadow_governor(&mut app, forced.then_some(tier), Vec::<String>::new());
        app.update();
        app
    }

    fn level(app: &App) -> usize {
        app.world().resource::<GpuQuality>().level
    }

    fn ceiling(app: &App) -> usize {
        app.world().resource::<QualityCeiling>().0
    }

    fn scans_of(app: &mut App) -> Mut<'_, GpuScans> {
        app.world_mut().resource_mut::<GpuScans>()
    }

    /// One frame whose passes took `gpu_ms` on the GPU, as the render app
    /// reports them; `None` reports nothing.
    fn frame(app: &mut App, gpu_ms: Option<f64>) {
        if let Some(value) = gpu_ms {
            let mut clock = app.world_mut().resource_mut::<GpuClock>();
            clock.0 += FRAME;
            let time = clock.0;
            let path = DiagnosticPath::const_new("render/main_pass/elapsed_gpu");
            let mut store = app.world_mut().resource_mut::<DiagnosticsStore>();
            if store.get(&path).is_none() {
                store.add(Diagnostic::new(path.clone()));
            }
            if let Some(pass) = store.get_mut(&path) {
                pass.add_measurement(DiagnosticMeasurement { time, value });
            }
        }
        app.update();
    }

    /// Runs `seconds` of frames at `gpu_ms` and returns the levels stepped to.
    fn run(app: &mut App, seconds: f32, gpu_ms: Option<f64>) -> Vec<usize> {
        let mut steps = Vec::new();
        for _ in 0..(seconds * 60.0) as u32 {
            let before = level(app);
            frame(app, gpu_ms);
            if level(app) != before {
                steps.push(level(app));
            }
        }
        steps
    }

    /// Runs headroom frames until the level steps; true when it reached
    /// Precision then with the room already held for this frame's admission.
    fn climb_to_precision(app: &mut App) -> bool {
        for _ in 0..12 * 60 {
            frame(app, Some(HEADROOM_MS));
            if level(app) != EXTENDED {
                return level(app) == TOP && app.world().resource::<GpuScans>().shadows_reserved();
            }
        }
        false
    }

    /// What the game logged, as text.
    #[derive(Clone, Default)]
    struct LogText(Arc<Mutex<Vec<u8>>>);

    impl LogText {
        /// The text logged since the last call.
        fn take(&self) -> String {
            let mut bytes = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            String::from_utf8_lossy(&std::mem::take(&mut *bytes)).into_owned()
        }
    }

    impl io::Write for LogText {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let mut bytes = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            bytes.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// A scan measures larger between the governor's step up and the reserve
    /// in `PostUpdate`, as `measure_scans` can find it.
    fn grow_scan_at_precision(app: &mut App) {
        app.add_systems(
            Update,
            (|quality: Res<GpuQuality>, mut scans: ResMut<GpuScans>| {
                if quality.level == TOP {
                    scans.measured("a", Some(3 * GIB));
                }
            })
            .after(GovernorSystems),
        );
    }

    /// Sends a preset, as `gt_settings` does when the player picks one, and
    /// runs one frame.
    fn send_preset(app: &mut App, preset: usize) {
        app.world_mut()
            .write_message(gt_settings::PresetChanged(preset));
        app.update();
    }

    #[test]
    fn preset_caps_match_the_labels() {
        assert_eq!(
            PRESET_CAPS.len(),
            crate::ui::text::GRAPHICS_PRESETS.len(),
            "one cap per preset after Auto"
        );
        assert_eq!(preset_cap(0), TOP, "Auto caps nothing");
        assert_eq!(preset_cap(1), 0, "Low is the bottom rung");
        assert_eq!(preset_cap(2), BALANCED, "Medium is Balanced");
        assert_eq!(preset_cap(3), BALANCED + 1, "High");
        assert_eq!(preset_cap(9), TOP, "past the list, as Auto");
    }

    #[test]
    fn a_preset_caps_the_shadows_at_once() {
        let mut app = game_on(TierLevel::Strong, false, roomy_scans());
        assert_eq!(level(&app), BALANCED);
        send_preset(&mut app, 1);
        assert_eq!(level(&app), 0, "Low, the same frame");
        assert_eq!(ceiling(&app), 0);
        send_preset(&mut app, 0);
        assert_eq!(ceiling(&app), EXTENDED, "Auto gives the room back");
    }

    #[test]
    fn a_pinned_tier_stays_under_the_preset() {
        let mut app = game_on(TierLevel::Exceptional, true, roomy_scans());
        assert_eq!(level(&app), BALANCED + 1);
        send_preset(&mut app, 2);
        assert_eq!(level(&app), BALANCED, "Medium under the pin");
        send_preset(&mut app, 0);
        assert_eq!(level(&app), BALANCED + 1, "Auto back to the pin");
    }

    #[test]
    fn precision_needs_the_preset_and_the_room() {
        let mut app = game_on(TierLevel::Ultra, false, roomy_scans());
        send_preset(&mut app, 3);
        assert_eq!(
            ceiling(&app),
            BALANCED + 1,
            "High holds under the room's Precision"
        );
        send_preset(&mut app, 0);
        assert_eq!(ceiling(&app), TOP, "Auto leaves the room's own limit");
    }

    #[test]
    fn each_tier_starts_at_its_level() {
        assert_eq!(start_level(TierLevel::Modest), BALANCED);
        assert_eq!(start_level(TierLevel::Strong), BALANCED);
        assert_eq!(start_level(TierLevel::Exceptional), BALANCED + 1);
        assert_eq!(start_level(TierLevel::Ultra), EXTENDED);
        assert_eq!(quality_start(TierLevel::Strong).ceiling, Some(EXTENDED));
        assert_eq!(quality_start(TierLevel::Ultra).ceiling, Some(TOP));
    }

    #[test]
    fn the_shadows_start_at_the_tiers_level_without_a_climb() {
        for (tier, start) in [
            (TierLevel::Modest, "Balanced"),
            (TierLevel::Strong, "Balanced"),
            (TierLevel::Exceptional, "High"),
            (TierLevel::Ultra, "Extended"),
        ] {
            let mut app = game_on(tier, false, roomy_scans());
            let quality = *app.world().resource::<GpuQuality>();
            assert_eq!(quality.level, start_level(tier), "{tier:?}");
            assert_eq!(quality.name, start, "{tier:?}");
            assert_eq!(
                app.world().resource::<DirectionalLightShadowMap>().size,
                LADDER[start_level(tier)].map_size,
                "{tier:?}"
            );
            let allowed = if tier == TierLevel::Ultra {
                TOP
            } else {
                EXTENDED
            };
            assert_eq!(ceiling(&app), allowed, "{tier:?}");
            // Headroom earns the first step after five seconds, one rung up
            // from the start: a start that had already climbed would not.
            assert_eq!(
                run(&mut app, 8.0, Some(HEADROOM_MS)),
                [start_level(tier) + 1],
                "{tier:?}"
            );
        }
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
        assert_eq!(rungs()[BALANCED].name, "Balanced");
        assert_eq!(rungs()[TOP].shadow_map_size, 8192);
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
            let mut app = game_on(tier, false, roomy_scans());
            run(&mut app, 60.0, Some(HEADROOM_MS));
            assert_eq!(level(&app), EXTENDED, "{tier:?}");
            assert!(!app.world().resource::<GpuScans>().shadows_reserved());
        }
        // No driver reading yet: no room is known.
        let mut app = game_on(TierLevel::Ultra, false, GpuScans::new(4 * GIB));
        assert!(run(&mut app, 30.0, Some(HEADROOM_MS)).is_empty());
        assert_eq!((level(&app), ceiling(&app)), (EXTENDED, EXTENDED));
        scans_of(&mut app).note_usage(4 * GIB, 15 * GIB);
        assert_eq!(run(&mut app, 2.0, Some(HEADROOM_MS)), [TOP]);
        assert_eq!(run(&mut app, 4.0, Some(OVERRUN_MS)), [EXTENDED]);
    }

    #[test]
    fn precision_is_reserved_with_the_step_up_and_released_with_the_step_down() {
        let mut app = game_on(TierLevel::Ultra, false, roomy_scans());
        assert!(!scans_of(&mut app).shadows_reserved());
        assert!(climb_to_precision(&mut app), "reserved in the step's frame");
        assert_eq!(
            app.world().resource::<DirectionalLightShadowMap>().size,
            8192
        );
        // Overruns step down; the step's frame lets the room go, which the
        // next driver reading then frees.
        let mut released = false;
        for _ in 0..4 * 60 {
            frame(&mut app, Some(OVERRUN_MS));
            if level(&app) == EXTENDED {
                let reading = VramReading {
                    usage: 4 * GIB,
                    budget: 15 * GIB,
                    card: 16 * GIB,
                };
                let mut scans = scans_of(&mut app);
                assert!(scans.apply_reading(reading, None, 0.0));
                released = !scans.shadows_reserved();
                break;
            }
        }
        assert!(released, "now at {}", level(&app));
    }

    #[test]
    fn a_failed_reserve_on_the_step_up_lowers_the_ceiling() {
        let mut card_scans = roomy_scans();
        fake_loaded(&mut card_scans, "a", GIB, 0.0);
        let mut app = game_on(TierLevel::Ultra, false, card_scans);
        // `cap_shadows` finds the room in PreUpdate, then it is gone.
        grow_scan_at_precision(&mut app);
        assert!(!climb_to_precision(&mut app), "no room left to reserve");
        assert_eq!((level(&app), ceiling(&app)), (TOP, EXTENDED));
        frame(&mut app, None);
        assert_eq!(level(&app), EXTENDED);
        assert!(!scans_of(&mut app).shadows_reserved());
        assert_eq!(
            app.world().resource::<DirectionalLightShadowMap>().size,
            LADDER[EXTENDED].map_size
        );
    }

    #[test]
    fn only_the_lowered_ceiling_is_logged_not_its_return() {
        // A second subscriber: with only one, `tracing` may cache a log
        // line as unwanted when another test's thread reaches it first.
        let _other = tracing_subscriber::registry().set_default();
        let log = LogText::default();
        let writer = log.clone();
        let _capture = tracing_subscriber::fmt()
            .with_writer(move || writer.clone())
            .finish()
            .set_default();
        let mut card_scans = roomy_scans();
        fake_loaded(&mut card_scans, "a", GIB, 0.0);
        let mut app = game_on(TierLevel::Ultra, false, card_scans);
        // The capture hears this thread only.
        for schedule in [PreUpdate.intern(), PostUpdate.intern()] {
            app.edit_schedule(schedule, |schedule| {
                schedule.set_executor(SingleThreadedExecutor::new());
            });
        }
        grow_scan_at_precision(&mut app);

        assert!(!climb_to_precision(&mut app), "no room left to reserve");
        assert_eq!(log.take().matches(NO_PRECISION_ROOM).count(), 1);
        // The room is back before the governor steps down: the reserve is
        // renewed and the ceiling returns to Precision.
        scans_of(&mut app).measured("a", Some(GIB));
        frame(&mut app, None);
        assert_eq!((level(&app), ceiling(&app)), (TOP, TOP));
        assert!(scans_of(&mut app).shadows_reserved());
        let logged = log.take();
        assert!(!logged.contains(NO_PRECISION_ROOM), "{logged}");
    }

    #[test]
    fn precision_falls_back_on_a_contracted_budget_without_timing_samples() {
        let mut app = game_on(TierLevel::Ultra, false, roomy_scans());
        assert!(climb_to_precision(&mut app));
        // Paused, with no GPU timings: the governor judges nothing, yet a
        // new reading with too little room still steps down at once.
        app.insert_resource(State::new(InGamePhase::Paused));
        scans_of(&mut app).note_usage(11 * GIB, 12 * GIB);
        frame(&mut app, None);
        assert_eq!((level(&app), ceiling(&app)), (EXTENDED, EXTENDED));
        // Precision is barred for a while even with the room back.
        app.insert_resource(State::new(InGamePhase::Running));
        let reading = VramReading {
            usage: 4 * GIB,
            budget: 15 * GIB,
            card: 16 * GIB,
        };
        let mut scans = scans_of(&mut app);
        scans.note_usage(reading.usage, reading.budget);
        assert!(scans.apply_reading(reading, None, 1.0));
        assert!(run(&mut app, 30.0, Some(HEADROOM_MS)).is_empty());
        assert_eq!(ceiling(&app), TOP);
    }

    #[test]
    fn precision_reserves_overlapping_arrays_before_a_headlamp_toggle() {
        let usage = 7 * GIB;
        let budget = 15 * GIB;
        let mut card_scans = GpuScans::new(budget - usage - GIB / 2);
        card_scans.note_usage(usage, budget);
        let mut app = game_on(TierLevel::Ultra, false, card_scans);
        // Two lit carrier floods; the headlamp and the three remaining
        // shadow-capable vehicle lamps exist but are hidden.
        let spot = || SpotLight {
            shadow_maps_enabled: true,
            ..default()
        };
        for _ in 0..2 {
            app.world_mut().spawn((spot(), Visibility::Inherited));
        }
        let headlamp = app.world_mut().spawn((spot(), Visibility::Hidden)).id();
        for _ in 0..3 {
            app.world_mut().spawn((spot(), Visibility::Hidden));
        }
        assert!(climb_to_precision(&mut app));

        // A second descriptor is allocated before the driver can measure
        // the first. Last may spend the entire remaining scan budget.
        app.world_mut()
            .entity_mut(headlamp)
            .insert(Visibility::Inherited);
        frame(&mut app, Some(HEADROOM_MS));
        assert_eq!(level(&app), TOP);
        let scan_room = app.world().resource::<GpuScans>().budget();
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
        let mut card_scans = GpuScans::new(9 * GIB);
        for path in ["a", "b", "c"] {
            fake_loaded(&mut card_scans, path, GIB, 0.0);
        }
        let first = VramReading {
            usage: 8 * GIB + GIB / 2,
            budget: 15 * GIB,
            card: 16 * GIB,
        };
        card_scans.note_usage(first.usage, first.budget);
        assert!(card_scans.apply_reading(first, None, 0.0));
        let mut app = game_on(TierLevel::Ultra, false, card_scans);
        for _ in 0..6 {
            app.world_mut().spawn(SpotLight {
                shadow_maps_enabled: true,
                ..default()
            });
        }
        assert!(climb_to_precision(&mut app));
        assert_eq!(scans_of(&mut app).budget(), 4 * GIB);
        assert_eq!(
            app.world().resource::<DirectionalLightShadowMap>().size,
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
            let mut scans = scans_of(&mut app);
            scans.note_usage(retained.usage, retained.budget);
            assert!(scans.apply_reading(retained, None, 1.0));
            assert_eq!(scans.budget(), 0);
        }
        frame(&mut app, None);
        assert_eq!(level(&app), EXTENDED);
        assert_eq!(
            app.world().resource::<DirectionalLightShadowMap>().size,
            LADDER[EXTENDED].map_size
        );

        let mut scans = scans_of(&mut app);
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
        for tier in [
            TierLevel::Modest,
            TierLevel::Strong,
            TierLevel::Exceptional,
            TierLevel::Ultra,
        ] {
            for forced in [false, true] {
                let app = game_on(tier, forced, roomy_scans());
                let wanted = if tier == TierLevel::Ultra { 2048 } else { 1024 };
                let size = app.world().resource::<PointLightShadowMap>().size;
                assert_eq!(size, wanted, "{tier:?}, forced {forced}");
            }
        }
    }

    #[test]
    fn a_forced_tier_pins_the_level() {
        let mut app = game_on(TierLevel::Strong, true, roomy_scans());
        assert_eq!(level(&app), BALANCED);
        assert!(run(&mut app, 10.0, Some(OVERRUN_MS)).is_empty(), "overrun");
        assert!(
            run(&mut app, 10.0, Some(HEADROOM_MS)).is_empty(),
            "headroom"
        );
        // A forced Ultra holds Extended, room or not, and reserves nothing.
        let mut app = game_on(TierLevel::Ultra, true, roomy_scans());
        assert_eq!(level(&app), EXTENDED);
        assert!(run(&mut app, 10.0, Some(HEADROOM_MS)).is_empty());
        assert!(!scans_of(&mut app).shadows_reserved());
    }
}
