//! Loading the scans `GpuScans` admits: from `ram://`, held back in the main
//! world until measured, handed to the render world a few parts per frame
//! (`upload.rs`), and confirmed resident by the render world.

use std::collections::HashSet;

use bevy::asset::{LoadState, RecursiveDependencyLoadState, RenderAssetUsages};
use bevy::ecs::system::{ScheduleSystem, SystemParam};
use bevy::gltf::{Gltf, GltfLoaderSettings, GltfMaterial, GltfMesh};
use bevy::prelude::*;
use bevy::render::error_handler::RenderErrorHandler;
use bevy::render::{Render, RenderApp, RenderSystems};

#[cfg(not(target_arch = "wasm32"))]
use crate::assets::UhdFiles;
#[cfg(not(target_arch = "wasm32"))]
use crate::assets::ram_source::RamFill;
use crate::assets::uhd;
use crate::launch::{DEFAULT_VRAM_GB, LaunchOptions};
use crate::player::{Died, Respawn};
use crate::states::{AppState, InGamePhase};

use super::recovery::handle_render_error;
use super::residency::{ScanParts, ScanResidency, publish_scan_residency, scan_bytes};
use super::upload::{UploadQueue, release_scan_parts};
use super::vram::{settle_gpu_tier, track_vram_budget};
use super::{GpuScans, GpuTier, RelocationEnd, State, gb, scan_budget};

/// Loads the scans `GpuScans` admits, learns when they are on the GPU, and
/// keeps the budget on the driver's live VRAM reading.
pub struct GpuScansPlugin;

/// A scan moving on or off the GPU, for the `--trace-frames` log.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub enum ScanTraffic {
    /// Admitted: its file starts loading, seconds before it lands.
    Loading(&'static str),
    /// Dropped from the GPU.
    Left(&'static str),
    /// First frame on the GPU: the frame before paid its upload.
    Landed(&'static str),
}

impl Plugin for GpuScansPlugin {
    fn build(&self, app: &mut App) {
        // The budget until the first live reading, and for good where the
        // driver cannot report VRAM.
        let launch = app
            .world()
            .get_resource::<LaunchOptions>()
            .cloned()
            .unwrap_or_default();
        let vram_gb = launch.vram_gb.unwrap_or(DEFAULT_VRAM_GB);
        let residency = ScanResidency::default();
        app.insert_resource(GpuScans::entering(scan_budget(vram_gb)))
            .insert_resource(GpuTier::fallback(vram_gb, launch.gpu_tier))
            .insert_resource(residency.clone())
            .insert_resource(RenderErrorHandler(handle_render_error))
            .init_resource::<UploadQueue>()
            .add_message::<ScanTraffic>()
            .add_message::<Died>()
            .add_message::<Respawn>()
            .add_systems(
                First,
                (track_vram_budget, note_resident_scans).run_if(in_state(AppState::InGame)),
            )
            .add_systems(
                PreStartup,
                (settle_gpu_tier, crate::assets::configure_gltf_sampler).chain(),
            )
            .add_systems(Update, (measure_scans, release_scan_parts).chain());
        register_scan_admission(app, admit_scans);
        #[cfg(not(target_arch = "wasm32"))]
        app.add_systems(OnEnter(AppState::InGame), estimate_scans)
            .add_systems(
                Last,
                prefill_scans
                    .after(admit_scans)
                    .run_if(in_state(AppState::InGame)),
            );
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.insert_resource(residency).add_systems(
                Render,
                publish_scan_residency.in_set(RenderSystems::PrepareResources),
            );
        }
    }
}

/// Both gameplay and the headless planning fixture use this scheduling chain.
fn register_scan_admission<M>(
    app: &mut App,
    admission: impl IntoScheduleConfigs<ScheduleSystem, M>,
) {
    app.add_systems(
        Last,
        (note_respawn_coming, admission)
            .chain()
            .run_if(in_state(AppState::InGame)),
    );
}

/// The strong handles that keep a scan's GPU copy alive; dropping them frees it.
pub(super) struct ScanHandles {
    pub(super) gltf: Handle<Gltf>,
    /// The file's scene, known once the load finished.
    pub(super) scene: Option<Handle<WorldAsset>>,
}

impl GpuScans {
    /// Starts loading an admitted scan from `ram://` (or `assets/` where the
    /// fill left it), held back in the main world: `release_scan_parts` sends
    /// its meshes and images on, after which they live on the GPU only. The
    /// file loads once; its scene comes from the loaded glTF.
    fn load(&mut self, path: &'static str, server: &AssetServer) {
        let gltf = server
            .load_builder()
            .with_settings(held_back)
            .load(uhd(path));
        let scan = self.scan_mut(path);
        scan.handles = Some(ScanHandles { gltf, scene: None });
        scan.resident = false;
    }

    /// Drops an evicted scan's handles; Bevy then frees its GPU copy.
    pub(super) fn unload(&mut self, path: &'static str) {
        let scan = self.scan_mut(path);
        scan.handles = None;
        scan.resident = false;
    }

    /// The loading scans and their glTF assets.
    fn loading(&self) -> Vec<(&'static str, AssetId<Gltf>)> {
        self.scans
            .iter()
            .filter(|(_, scan)| scan.state == State::Loading)
            .filter_map(|(&path, scan)| Some((path, scan.handles.as_ref()?.gltf.id())))
            .collect()
    }

    /// The loading scan whose glTF asset this is.
    fn loading_path(&self, id: AssetId<Gltf>) -> Option<&'static str> {
        self.loading()
            .into_iter()
            .find_map(|(path, gltf)| (gltf == id).then_some(path))
    }

    /// The load finished: keeps the scene to show once the scan is resident,
    /// and its size (`None` keeps the estimate).
    pub(super) fn loaded(
        &mut self,
        path: &'static str,
        scene: Handle<WorldAsset>,
        bytes: Option<u64>,
    ) {
        if let Some(handles) = self.scan_mut(path).handles.as_mut() {
            handles.scene = Some(scene);
        }
        self.measured(path, bytes);
    }

    /// The load failed: the scan ends loaded at 0 bytes and confirmed, with
    /// nothing on the GPU, so it holds neither `settled` nor room and callers
    /// keep showing its mid tier. Once it has left, a retry is admitted at
    /// 0 bytes until measured.
    pub(super) fn fail(&mut self, path: &'static str) {
        self.measured(path, Some(0));
        let scan = self.scan_mut(path);
        scan.handles = None;
        scan.resident = true;
    }

    /// Marks a loaded scan resident; its bytes the first time, `None` after.
    pub(super) fn mark_resident(&mut self, path: &'static str) -> Option<u64> {
        let scan = self.scans.get_mut(path)?;
        let newly = scan.state == State::Loaded && scan.handles.is_some() && !scan.resident;
        scan.resident |= newly;
        newly.then_some(scan.bytes)
    }
}

/// Keeps a scan's meshes and images out of the render world until released.
fn held_back(settings: &mut GltfLoaderSettings) {
    settings.load_meshes = RenderAssetUsages::MAIN_WORLD;
    settings.load_materials = RenderAssetUsages::MAIN_WORLD;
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
        scans.mourning(now);
    }
    if death {
        // A new death wins even if a previous relocation was applied this frame.
        scans.relocating(now);
        info!("UHD scans: headroom held, nothing admitted, from the death to the respawn");
    } else if applied {
        scans.respawned(now);
        info!("UHD scans: relocation applied, admissions held for settling");
    }
}

/// Applies this frame's plan: evicted scans drop their handles, which frees
/// their GPU copy, and admitted ones start loading. It runs only in game, so
/// no `ram://` load starts before the fill is full.
pub(crate) fn admit_scans(
    mut scans: ResMut<GpuScans>,
    server: Res<AssetServer>,
    time: Res<Time<Real>>,
    (residency, mut uploads): (Res<ScanResidency>, ResMut<UploadQueue>),
    mut traffic: MessageWriter<ScanTraffic>,
) {
    let admission = scans.plan(time.elapsed_secs());
    match scans.take_relocation_ended() {
        Some(RelocationEnd::Settled) => info!("UHD scans: relocation reserve expired"),
        Some(RelocationEnd::OrphanedDeath) => {
            warn!(
                "UHD scans: death was never followed by a respawn or load within ten minutes; releasing orphaned relocation reserve (bug)"
            );
        }
        None => {}
    }
    for path in admission.evict {
        scans.unload(path);
        residency.lock().forget(path);
        uploads.forget(path);
        info!("UHD scan {path} left the GPU");
        traffic.write(ScanTraffic::Left(path));
    }
    for path in admission.load {
        scans.load(path, &server);
        traffic.write(ScanTraffic::Loading(path));
    }
}

/// Fills the budget's spare room less `PREFILL_HEADROOM_GB`, before anything
/// asks for the scans: proposes the next file of `UhdFiles` that fits, which
/// the next `admit_scans` loads if it still does. One at a time, as
/// `next_prefill` waits for the last to be measured. The web build has no
/// file lengths to size a scan by, so it cannot tell what fits and prefills
/// nothing.
#[cfg(not(target_arch = "wasm32"))]
fn prefill_scans(mut scans: ResMut<GpuScans>, files: Res<UhdFiles>) {
    if let Some(path) = scans.next_prefill(&files.0) {
        scans.prefill(path);
    }
}

/// The asset stores a finished scan is measured from.
#[derive(SystemParam)]
struct ScanAssets<'w> {
    server: Res<'w, AssetServer>,
    gltfs: Res<'w, Assets<Gltf>>,
    gltf_meshes: Res<'w, Assets<GltfMesh>>,
    materials: Res<'w, Assets<GltfMaterial>>,
    meshes: Res<'w, Assets<Mesh>>,
    images: Res<'w, Assets<Image>>,
}

impl ScanAssets<'_> {
    /// The meshes and images of a loaded scan: every primitive's mesh and
    /// every image its materials bind, each once.
    fn parts(&self, gltf: &Gltf) -> ScanParts {
        let meshes = gltf
            .meshes
            .iter()
            .filter_map(|mesh| self.gltf_meshes.get(mesh))
            .flat_map(|mesh| mesh.primitives.iter().map(|primitive| primitive.mesh.id()))
            .collect();
        let images: HashSet<_> = gltf
            .materials
            .iter()
            .filter_map(|material| self.materials.get(material))
            .flat_map(material_images)
            .collect();
        ScanParts {
            meshes,
            images: images.into_iter().collect(),
        }
    }
}

/// The images a glTF material binds: the five core PBR maps, all this build
/// reads (it enables no `pbr_*_textures` feature).
fn material_images(material: &GltfMaterial) -> impl Iterator<Item = AssetId<Image>> + '_ {
    [
        &material.base_color_texture,
        &material.emissive_texture,
        &material.metallic_roughness_texture,
        &material.normal_map_texture,
        &material.occlusion_texture,
    ]
    .into_iter()
    .flatten()
    .map(Handle::id)
}

/// Measures each scan whose load finished this frame, queues its parts for
/// upload and hands them to the render world to confirm. A failed load, or a
/// file without a scene, ends confirmed at 0 bytes.
fn measure_scans(
    mut loads: MessageReader<AssetEvent<Gltf>>,
    assets: ScanAssets,
    mut scans: ResMut<GpuScans>,
    (residency, mut uploads): (Res<ScanResidency>, ResMut<UploadQueue>),
) {
    for event in loads.read() {
        let &AssetEvent::LoadedWithDependencies { id } = event else {
            continue;
        };
        let (Some(path), Some(gltf)) = (scans.loading_path(id), assets.gltfs.get(id)) else {
            continue;
        };
        let Some(scene) = gltf
            .default_scene
            .clone()
            .or_else(|| gltf.scenes.first().cloned())
        else {
            error!("UHD scan {path} has no scene to show");
            scans.fail(path);
            continue;
        };
        let parts = assets.parts(gltf);
        let bytes = scan_bytes(&parts, &assets.meshes, &assets.images);
        if bytes.is_none() {
            warn!(
                "UHD scan {path} left for the GPU before it was measured; it counts at its estimate"
            );
        }
        scans.loaded(path, scene, bytes);
        uploads.push(path, &parts);
        residency.lock().waiting.insert(path, parts);
    }
    for (path, id) in scans.loading() {
        if let Some(
            (LoadState::Failed(err), _, _) | (_, _, RecursiveDependencyLoadState::Failed(err)),
        ) = assets.server.get_load_states(id)
        {
            error!("UHD scan {path} failed to load: {err}");
            scans.fail(path);
        }
    }
}

/// Copies the render world's confirmations into `GpuScans` and logs each
/// scan's first frame on the GPU.
fn note_resident_scans(
    mut scans: ResMut<GpuScans>,
    residency: Res<ScanResidency>,
    mut traffic: MessageWriter<ScanTraffic>,
) {
    let residency = residency.lock();
    for &path in &residency.ready {
        if let Some(bytes) = scans.mark_resident(path) {
            let (used, budget) = (gb(scans.used()), gb(scans.budget()));
            info!(
                "UHD scan {path} on the GPU ({} MB); {used:.1} of {budget:.1} GB",
                bytes >> 20
            );
            traffic.write(ScanTraffic::Landed(path));
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::super::{PREFILL_HEADROOM_GB, gib};
    use super::*;

    const MB: u64 = 1 << 20;

    #[test]
    fn prefill_loads_one_scan_at_a_time_and_stops_short_of_the_budget() {
        let files = ["a", "b", "c"];
        let mut scans = GpuScans::new(gib(PREFILL_HEADROOM_GB) + 400 * MB);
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
            .init_resource::<FrameAdmissions>();
        register_scan_admission(&mut app, record_admissions);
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
        assert!(app.world().resource::<GpuScans>().is_idle_of_relocation());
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
        assert!(!app.world().resource::<GpuScans>().is_idle_of_relocation());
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
        assert!(!app.world().resource::<GpuScans>().is_idle_of_relocation());
    }

    #[test]
    fn an_orphaned_death_outside_the_splash_is_released_by_the_watchdog() {
        let mut app = relocation_app();
        app.world_mut().write_message(crew_death());
        assert!(frame(&mut app, 1.0).is_empty());
        // The phase stays Running: no splash, and no respawn ever follows.
        let released = (0..700).any(|_| frame(&mut app, 1.0) == ["plant"]);
        assert!(released, "the watchdog releases an orphaned hold");
        assert!(app.world().resource::<GpuScans>().is_idle_of_relocation());
    }

    #[test]
    fn a_post_update_death_stops_admission_that_frame() {
        let mut app = relocation_app();
        app.add_systems(PostUpdate, |mut died: MessageWriter<Died>| {
            died.write(crew_death());
        });
        assert!(frame(&mut app, 1.0).is_empty(), "death before Last");
        assert!(!app.world().resource::<GpuScans>().is_idle_of_relocation());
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
