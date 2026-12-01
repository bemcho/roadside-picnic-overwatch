//! The GPU time of a frame, from Bevy's timestamp queries
//! (`RenderDiagnosticsPlugin`): the sum of the render passes' `elapsed_gpu`.
//!
//! Utilization cannot judge headroom: with vsync the GPU idles until the next
//! refresh however close it came to missing it. The time each frame's passes
//! take on the GPU can.

use bevy::diagnostic::DiagnosticsStore;
use bevy::platform::time::Instant;
use bevy::prelude::*;

/// The GPU time of the newest frame the timestamp queries reported, in
/// milliseconds; `None` until one came (or for good where the backend has no
/// timestamp queries: Metal, WebGPU, WebGL2).
#[derive(Resource, Default, Debug)]
pub struct GpuFrameTime {
    pub ms: Option<f32>,
    /// A frame reported since the last `Update`: the governor counts each once.
    pub fresh: bool,
    /// When the newest frame's diagnostics were stored.
    synced: Option<Instant>,
}

/// The newest frame in `store`: when it was stored and the sum of its
/// top-level passes' GPU times (`render/<pass>/elapsed_gpu`; nested spans are
/// inside them). Views that run the same pass (the Golden Sphere's probe
/// cameras) store one measurement each under one name, all at the frame's
/// instant, so every one of those counts.
pub fn newest_gpu_frame(store: &DiagnosticsStore) -> Option<(Instant, f64)> {
    let passes: Vec<_> = store
        .iter()
        .filter(|diagnostic| is_pass_gpu_time(diagnostic.path().as_str()))
        .collect();
    let newest = passes
        .iter()
        .filter_map(|pass| pass.measurement())
        .map(|measurement| measurement.time)
        .max()?;
    let ms = passes
        .iter()
        .flat_map(|pass| pass.measurements())
        .filter(|measurement| measurement.time == newest)
        .map(|measurement| measurement.value)
        .sum();
    Some((newest, ms))
}

/// `render/<pass>/elapsed_gpu`, one level deep.
fn is_pass_gpu_time(path: &str) -> bool {
    path.strip_prefix("render/")
        .and_then(|rest| rest.strip_suffix("/elapsed_gpu"))
        .is_some_and(|pass| !pass.contains('/'))
}

/// Copies the newest reported frame into `GpuFrameTime`, marking it fresh
/// only when it is new.
pub fn read_gpu_frame_time(store: Res<DiagnosticsStore>, mut gpu: ResMut<GpuFrameTime>) {
    gpu.fresh = false;
    let Some((synced, ms)) = newest_gpu_frame(&store) else {
        return;
    };
    if gpu.synced != Some(synced) {
        *gpu = GpuFrameTime {
            ms: Some(ms as f32),
            fresh: true,
            synced: Some(synced),
        };
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::diagnostic::{Diagnostic, DiagnosticMeasurement, DiagnosticPath};

    use super::*;

    fn record(store: &mut DiagnosticsStore, path: &'static str, time: Instant, value: f64) {
        let path = DiagnosticPath::new(path);
        if store.get(&path).is_none() {
            store.add(Diagnostic::new(path.clone()));
        }
        if let Some(diagnostic) = store.get_mut(&path) {
            diagnostic.add_measurement(DiagnosticMeasurement { time, value });
        }
    }

    #[test]
    fn a_frame_sums_its_top_level_passes_gpu_time() {
        let mut store = DiagnosticsStore::default();
        let now = Instant::now();
        record(
            &mut store,
            "render/main_opaque_pass_3d/elapsed_gpu",
            now,
            9.0,
        );
        record(&mut store, "render/shadow_pass/elapsed_gpu", now, 4.5);
        record(
            &mut store,
            "render/shadow_pass/cascade_1/elapsed_gpu",
            now,
            2.0,
        );
        record(
            &mut store,
            "render/main_opaque_pass_3d/elapsed_cpu",
            now,
            3.0,
        );
        let (synced, ms) = newest_gpu_frame(&store).expect("a frame was stored");
        assert_eq!(synced, now);
        assert!(
            (ms - 13.5).abs() < 1e-9,
            "nested spans and CPU time stay out: {ms}"
        );
    }

    #[test]
    fn only_the_newest_frame_counts_and_every_view_of_it() {
        let mut store = DiagnosticsStore::default();
        let old = Instant::now();
        let new = old + Duration::from_millis(16);
        record(
            &mut store,
            "render/main_opaque_pass_3d/elapsed_gpu",
            old,
            30.0,
        );
        record(
            &mut store,
            "render/main_opaque_pass_3d/elapsed_gpu",
            new,
            8.0,
        );
        // A probe camera's pass under the same name, in the same frame.
        record(
            &mut store,
            "render/main_opaque_pass_3d/elapsed_gpu",
            new,
            1.5,
        );
        record(&mut store, "render/bloom/elapsed_gpu", old, 5.0);
        let (synced, ms) = newest_gpu_frame(&store).expect("a frame was stored");
        assert_eq!(synced, new);
        assert!((ms - 9.5).abs() < 1e-9, "{ms}");
    }

    #[test]
    fn without_gpu_timings_there_is_no_frame() {
        let mut store = DiagnosticsStore::default();
        record(&mut store, "render/bloom/elapsed_cpu", Instant::now(), 1.0);
        assert!(newest_gpu_frame(&store).is_none());
    }

    #[test]
    fn a_frame_is_fresh_once() {
        let mut app = App::new();
        let mut store = DiagnosticsStore::default();
        record(&mut store, "render/bloom/elapsed_gpu", Instant::now(), 2.0);
        app.insert_resource(store)
            .init_resource::<GpuFrameTime>()
            .add_systems(Update, read_gpu_frame_time);
        app.update();
        let gpu = app.world().resource::<GpuFrameTime>();
        assert!(gpu.fresh);
        assert_eq!(gpu.ms, Some(2.0));
        app.update();
        let gpu = app.world().resource::<GpuFrameTime>();
        assert!(!gpu.fresh, "the same frame is not counted twice");
        assert_eq!(gpu.ms, Some(2.0));
    }
}
