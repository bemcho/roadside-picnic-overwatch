//! Render tuning that keeps the CPU from holding the GPU back, rigs out of
//! sight from costing bone animation, the sun's shadows within the time the
//! GPU has per frame (`governor`, on `gt_gpu`), how finely the ground's and
//! hangar's surfaces are drawn (`surfaces`), and the start-up GPU check.

use bevy::camera::visibility::VisibilitySystems;
use bevy::light::SimulationLightSystems;
use bevy::light::cluster::GlobalClusterSettings;
use bevy::prelude::*;

mod governor;
mod rigs;
mod surfaces;

pub(crate) use governor::{BALANCED, LADDER, ShadowGovernorPlugin};
pub use gt_surface::{SurfaceDetail, SurfaceKey};
pub(crate) use rigs::{SeenRigs, freeze_unseen_rigs, note_seen_rigs};
pub(crate) use surfaces::choose_surfaces;

/// Tunes Bevy's renderer once its plugins are built.
pub struct RenderTuningPlugin;

impl Plugin for RenderTuningPlugin {
    fn build(&self, app: &mut App) {
        // The governor adds `RenderDiagnosticsPlugin`: GPU timestamps per
        // render pass, the GPU time each frame takes (`gt_gpu::GpuFrameTime`).
        app.add_plugins((
            ShadowGovernorPlugin,
            surfaces::SurfaceDetailPlugin,
            gt_surface::SurfacePlugin,
        ));
        // Once every view, the shadow cascades included, has marked what it sees.
        app.init_resource::<SeenRigs>().add_systems(
            PostUpdate,
            (note_seen_rigs, freeze_unseen_rigs)
                .chain()
                .after(VisibilitySystems::CheckVisibility)
                .after(SimulationLightSystems::CheckLightVisibility),
        );
    }

    // Plugins finish in the order they were added, so `PbrPlugin::finish` has
    // inserted the cluster settings by now.
    fn finish(&self, app: &mut App) {
        use_cpu_clustering(app.world_mut());
    }
}

/// Refuses to start on the wrong GPU (`gt_gpu::GpuCheckPlugin`), with the
/// game's texts. `--allow-slow-gpu` or `ROADSIDE_ALLOW_SLOW_GPU=1` turns the
/// refusal into a warning.
#[cfg(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd"
))]
pub fn gpu_check() -> gt_gpu::GpuCheckPlugin {
    use crate::ui::text::{
        GPU_BAIL_CPU, GPU_BAIL_TITLE, GPU_BAIL_UNUSABLE_NVIDIA, GPU_WARN_INTEGRATED,
    };

    let allow_slow = gt_gpu::GpuCheckPlugin::from_args(std::env::args()).allow_slow
        || std::env::var("ROADSIDE_ALLOW_SLOW_GPU").is_ok_and(|value| value == "1");
    gt_gpu::GpuCheckPlugin {
        allow_slow,
        messages: gt_gpu::CheckMessages {
            cpu: GPU_BAIL_CPU.into(),
            unusable_nvidia: GPU_BAIL_UNUSABLE_NVIDIA.into(),
            integrated: GPU_WARN_INTEGRATED.into(),
            bail_title: GPU_BAIL_TITLE.into(),
        },
    }
}

/// Assigns lights to clusters on the CPU. Bevy 0.20's GPU clustering rebuilds
/// each view's cluster buffers on the CPU every frame; when the driver holds the
/// GPU at low clocks that took 44 ms a frame on the player's camera alone (8-11
/// FPS, 15-16 with this). The CPU path costs 0.2 ms a frame for the game's few
/// dozen lamps, and the same at full clocks.
pub fn use_cpu_clustering(world: &mut World) {
    if let Some(mut settings) = world.get_resource_mut::<GlobalClusterSettings>() {
        settings.gpu_clustering = None;
    }
}

#[cfg(test)]
mod tests {
    use bevy::light::cluster::GlobalClusterGpuSettings;

    use super::*;

    #[test]
    fn bevy_is_switched_to_cpu_light_clustering() {
        let mut world = World::new();
        world.insert_resource(GlobalClusterSettings {
            supports_storage_buffers: true,
            clustered_decals_are_usable: true,
            gpu_clustering: Some(GlobalClusterGpuSettings {
                initial_z_slice_list_capacity: 1024,
                initial_index_list_capacity: 65536,
            }),
            max_uniform_buffer_clusterable_objects: 256,
            view_cluster_bindings_max_indices: 65536,
        });
        use_cpu_clustering(&mut world);
        let settings = world.resource::<GlobalClusterSettings>();
        assert!(settings.gpu_clustering.is_none());
        assert!(
            settings.supports_storage_buffers,
            "the rest stays as Bevy chose"
        );
    }

    #[cfg(any(
        windows,
        target_os = "linux",
        target_os = "android",
        target_os = "freebsd"
    ))]
    #[test]
    fn the_gpu_check_speaks_the_games_text() {
        use gt_gpu::{Adapter, Kind, PciGpu, Verdict, verdict};

        let intel = Adapter {
            name: "Intel(R) UHD Graphics 630".into(),
            vendor: 0x8086,
            device: 0x3e9b,
            kind: Kind::Integrated,
        };
        let nvidia = PciGpu {
            vendor: 0x10de,
            device: 0x1f95,
        };
        let messages = gpu_check().messages;
        let Verdict::Bail(message) = verdict(&intel, &[nvidia], false, &messages) else {
            panic!("an unusable NVIDIA card bails");
        };
        assert!(message.starts_with("Roadside Picnic would run on Intel(R) UHD Graphics 630"));
        assert!(message.contains("(NVIDIA GPU, PCI 10de:1f95)"), "{message}");
        assert!(message.contains("ROADSIDE_ALLOW_SLOW_GPU=1"), "{message}");
        assert_eq!(messages.bail_title, "Roadside Picnic cannot start");
    }

    #[test]
    fn without_a_renderer_the_switch_does_nothing() {
        let mut world = World::new();
        use_cpu_clustering(&mut world);
        assert!(!world.contains_resource::<GlobalClusterSettings>());
    }
}
