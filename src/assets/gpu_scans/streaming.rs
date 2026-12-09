//! Roadside's wiring of `gt_stream`: the plugin with Roadside's values, the
//! scans' sizes from the `ram://` fill, the prefill over `UhdFiles`, and the
//! death hold, which tells the books a relocation is coming.

use bevy::prelude::*;
use bevy::render::error_handler::RenderErrorHandler;
use gt_stream::{StreamPlugin, StreamSystems, recover_from_out_of_memory};

#[cfg(not(target_arch = "wasm32"))]
use crate::assets::UhdFiles;
#[cfg(not(target_arch = "wasm32"))]
use crate::assets::ram_source::RamFill;
use crate::assets::uhd;
use crate::launch::{DEFAULT_VRAM_GB, LaunchOptions};
use crate::player::{Died, Respawn};
use crate::states::{AppState, InGamePhase};

use super::vram::{log_gpu_card, settle_gpu_tier};
use super::{DESKTOP_GB, GAME_VRAM_GB, GpuScans, GpuTier, StreamRules};

/// Loads the scans `GpuScans` admits through `gt_stream`, learns when they are
/// on the GPU, and keeps the budget on the driver's live VRAM reading.
pub struct GpuScansPlugin;

impl Plugin for GpuScansPlugin {
    fn build(&self, app: &mut App) {
        let launch = app
            .world()
            .get_resource::<LaunchOptions>()
            .cloned()
            .unwrap_or_default();
        let vram_gb = launch.vram_gb.unwrap_or(DEFAULT_VRAM_GB);
        app.add_plugins(stream_plugin(&launch))
            .insert_resource(GpuTier::fallback(vram_gb, launch.gpu_tier))
            .insert_resource(RenderErrorHandler(recover_from_out_of_memory))
            .add_message::<Died>()
            .add_message::<Respawn>()
            .add_systems(
                PreStartup,
                (settle_gpu_tier, crate::assets::configure_gltf_sampler).chain(),
            )
            .add_systems(
                First,
                log_gpu_card
                    .after(StreamSystems)
                    .run_if(in_state(AppState::InGame)),
            );
        add_death_hold(app);
        #[cfg(not(target_arch = "wasm32"))]
        app.add_systems(OnEnter(AppState::InGame), estimate_scans)
            .add_systems(
                Last,
                prefill_scans
                    .after(StreamSystems)
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// `gt_stream`'s plugin with Roadside's values. The budget it assumes until the
/// first live reading, and for good where the driver cannot report VRAM, is the
/// card (`--vram`, else the default) less the rest of the game and the desktop.
pub(super) fn stream_plugin(launch: &LaunchOptions) -> StreamPlugin<AppState> {
    StreamPlugin {
        rules: StreamRules::default(),
        assumed_card_gb: launch.vram_gb.unwrap_or(DEFAULT_VRAM_GB),
        fallback_rest_gb: GAME_VRAM_GB + DESKTOP_GB,
        vram_cap_gb: launch.vram_gb,
        entering: true,
        asset_path: uhd,
        log_noun: "UHD scan",
        log_nouns: "UHD scans",
        ..StreamPlugin::new(AppState::InGame)
    }
}

/// The death hold: `note_respawn_coming` runs in `Last` before `StreamSystems`,
/// so a death in Update or PostUpdate stops admissions that same frame. Shared
/// by the plugin and the death tests, so the tests run production's ordering.
fn add_death_hold(app: &mut App) {
    app.add_systems(
        Last,
        note_respawn_coming
            .before(StreamSystems)
            .run_if(in_state(AppState::InGame)),
    );
}

/// Sizes every UHD scan from its file before the first `plan`: a scan never
/// estimated would count as 0 bytes and fit anywhere. The splash turns ready
/// only once the fill is full, so every file's length is known by now. The
/// web build has no fill: there each scan counts 0 bytes until `measured`
/// sizes it after its first load.
#[cfg(not(target_arch = "wasm32"))]
fn estimate_scans(fill: Res<RamFill>, mut scans: ResMut<GpuScans>) {
    for &(path, len) in fill.file_lens() {
        scans.estimate(path, len);
    }
}

/// Runs in Last before admissions, so a death in Update or PostUpdate
/// stops admissions that frame. A normal death's Respawn is sent during
/// Dead; keep it unread until Running, when the player has applied it.
/// Loads send Respawn before Update and restore the save in PostUpdate.
fn note_respawn_coming(
    mut died: MessageReader<Died>,
    mut respawns: MessageReader<Respawn>,
    mut scans: ResMut<GpuScans>,
    time: Res<Time<Real>>,
    phase: Option<Res<bevy::prelude::State<InGamePhase>>>,
) {
    let now = time.elapsed_secs();
    let death = died.read().count() > 0;
    let in_phase =
        |wanted: InGamePhase| phase.as_deref().is_some_and(|phase| *phase.get() == wanted);
    let applied = in_phase(InGamePhase::Running) && respawns.read().count() > 0;
    if in_phase(InGamePhase::Dead) {
        scans.still_relocating(now);
    }
    if death {
        // A new death wins even if a previous relocation was applied this frame.
        scans.relocating(now);
        info!("UHD scans: headroom held, nothing admitted, from the death to the respawn");
    } else if applied {
        scans.relocated(now);
        info!("UHD scans: relocation applied, admissions held for settling");
    }
}

/// Fills the budget's spare room less `StreamRules::headroom_gb`, before anything
/// asks for the scans: proposes the next file of `UhdFiles` that fits, which
/// the next admission loads if it still does. One at a time, as
/// `next_prefill` waits for the last to be measured. The web build has no
/// file lengths to size a scan by, so it cannot tell what fits and prefills
/// nothing.
#[cfg(not(target_arch = "wasm32"))]
fn prefill_scans(mut scans: ResMut<GpuScans>, files: Res<UhdFiles>) {
    if let Some(path) = scans.next_prefill(&files.0) {
        scans.prefill(path);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    #[test]
    fn prefill_loads_one_scan_at_a_time_and_stops_short_of_the_budget() {
        let files = ["a", "b", "c"];
        let headroom = (StreamRules::default().headroom_gb * (1u64 << 30) as f32) as u64;
        let mut scans = GpuScans::new(headroom + 400 * MB);
        for path in files {
            scans.estimate(path, 100 * MB); // 165 MB on the GPU each
        }
        let mut app = App::new();
        app.insert_resource(scans)
            .insert_resource(UhdFiles(files.to_vec()))
            .add_systems(Update, prefill_scans);
        let frame = |app: &mut App| {
            app.update();
            app.world_mut().resource_mut::<GpuScans>().plan(0.0).load
        };

        assert_eq!(frame(&mut app), ["a"]);
        assert!(frame(&mut app).is_empty(), "a is still loading");
        app.world_mut()
            .resource_mut::<GpuScans>()
            .measured("a", Some(165 * MB));
        assert_eq!(frame(&mut app), ["b"]);
        app.world_mut()
            .resource_mut::<GpuScans>()
            .measured("b", Some(165 * MB));
        assert!(
            frame(&mut app).is_empty(),
            "c does not fit the 70 MB left beyond the headroom"
        );
    }
}

#[cfg(test)]
mod death_tests {
    use std::time::Duration;

    use bevy::state::app::StatesPlugin;

    use super::*;

    #[derive(Resource, Default)]
    struct FrameAdmissions(Vec<&'static str>);

    fn record_admissions(
        mut scans: ResMut<GpuScans>,
        time: Res<Time<Real>>,
        mut admissions: ResMut<FrameAdmissions>,
    ) {
        admissions.0 = scans.plan(time.elapsed_secs()).load;
    }

    fn relocation_app() -> App {
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .insert_state(AppState::InGame)
            .add_sub_state::<InGamePhase>()
            .init_resource::<Time<Real>>()
            .insert_resource(GpuScans::new(1 << 30))
            .add_message::<Died>()
            .add_message::<Respawn>()
            .init_resource::<FrameAdmissions>()
            .add_systems(
                Last,
                record_admissions
                    .in_set(StreamSystems)
                    .run_if(in_state(AppState::InGame)),
            );
        add_death_hold(&mut app);
        app.update();
        app
    }

    fn frame(app: &mut App, seconds: f32) -> Vec<&'static str> {
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_secs_f32(seconds));
        app.world_mut()
            .resource_mut::<GpuScans>()
            .want("plant", 0.0);
        app.update();
        std::mem::take(&mut app.world_mut().resource_mut::<FrameAdmissions>().0)
    }

    fn crew_death() -> Died {
        Died {
            who: crate::player::Who::Kirill,
            cause: crate::player::Cause::default(),
            at: Vec3::ZERO,
        }
    }

    #[test]
    fn an_update_death_stops_admission_that_frame_and_waits_for_the_applied_respawn() {
        let mut app = relocation_app();
        assert!(!app.world().resource::<GpuScans>().is_relocating());
        app.add_systems(
            Update,
            |mut died: MessageWriter<Died>, mut sent: Local<bool>| {
                if !*sent {
                    *sent = true;
                    died.write(crew_death());
                }
            },
        );
        assert!(frame(&mut app, 1.0).is_empty(), "same frame as death");
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Dead);
        assert!(frame(&mut app, 30.0).is_empty(), "long real-time stall");
        for _ in 0..3 {
            assert!(frame(&mut app, 30.0).is_empty(), "still Dead during stalls");
        }

        // Like mourn: request a respawn during Dead's Update, transition to
        // Running on the next frame. The request itself is not the teleport.
        app.add_systems(
            Update,
            (|mut respawns: MessageWriter<Respawn>, mut next: ResMut<NextState<InGamePhase>>| {
                respawns.write(Respawn);
                next.set(InGamePhase::Running);
            })
            .run_if(in_state(InGamePhase::Dead)),
        );
        assert!(frame(&mut app, 1.0).is_empty(), "wake requested");
        assert!(
            frame(&mut app, 10.0).is_empty(),
            "wake applied after another stall"
        );
        assert!(frame(&mut app, 2.0).is_empty(), "still settling");
        assert_eq!(frame(&mut app, 1.0), ["plant"]);
    }

    #[test]
    fn a_death_splash_longer_than_the_watchdog_never_releases_the_hold() {
        let mut app = relocation_app();
        app.world_mut().write_message(crew_death());
        assert!(frame(&mut app, 1.0).is_empty());
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Dead);
        for minute in 1..=13 {
            assert!(
                frame(&mut app, 60.0).is_empty(),
                "still mourning after {minute} minutes of stalls"
            );
        }
        assert!(app.world().resource::<GpuScans>().is_relocating());
    }

    #[test]
    fn stalls_before_the_splash_phase_applies_do_not_release_the_hold() {
        let mut app = relocation_app();
        // Like a mutant's death in PostUpdate: the splash's Update has not seen it yet.
        app.add_systems(
            PostUpdate,
            |mut died: MessageWriter<Died>, mut sent: Local<bool>| {
                if !*sent {
                    *sent = true;
                    died.write(crew_death());
                }
            },
        );
        assert!(frame(&mut app, 1.0).is_empty(), "death before Last");
        assert!(
            frame(&mut app, 700.0).is_empty(),
            "a 700 s stall while the phase is still Running"
        );
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Dead);
        assert!(
            frame(&mut app, 700.0).is_empty(),
            "and another as Dead applies"
        );
        assert!(frame(&mut app, 700.0).is_empty(), "and one more while Dead");
        assert!(app.world().resource::<GpuScans>().is_relocating());
    }

    #[test]
    fn an_orphaned_death_outside_the_splash_is_released_by_the_watchdog() {
        let mut app = relocation_app();
        app.world_mut().write_message(crew_death());
        assert!(frame(&mut app, 1.0).is_empty());
        // The phase stays Running: no splash, and no respawn ever follows.
        let released = (0..700).any(|_| frame(&mut app, 1.0) == ["plant"]);
        assert!(released, "the watchdog releases an orphaned hold");
        assert!(!app.world().resource::<GpuScans>().is_relocating());
    }

    #[test]
    fn a_post_update_death_stops_admission_that_frame() {
        let mut app = relocation_app();
        app.add_systems(PostUpdate, |mut died: MessageWriter<Died>| {
            died.write(crew_death());
        });
        assert!(frame(&mut app, 1.0).is_empty(), "death before Last");
        assert!(app.world().resource::<GpuScans>().is_relocating());
    }

    #[test]
    fn a_running_respawn_starts_a_settle_but_a_new_death_wins_a_mixed_batch() {
        let mut app = relocation_app();
        app.world_mut().write_message(Respawn);
        assert!(
            frame(&mut app, 1.0).is_empty(),
            "ordinary load also relocates"
        );
        app.world_mut().write_message(Respawn);
        app.world_mut().write_message(crew_death());
        assert!(frame(&mut app, 1.0).is_empty());
        assert!(
            frame(&mut app, 4.0).is_empty(),
            "new death holds past the settle"
        );
        app.world_mut().write_message(Respawn);
        assert!(frame(&mut app, 1.0).is_empty());
        assert_eq!(frame(&mut app, 3.0), ["plant"]);
    }
}
