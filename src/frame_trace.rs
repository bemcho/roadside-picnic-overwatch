//! Roadside's columns for `--trace-frames <FILE>`: one CSV row per in-game
//! frame, for hunting hitches without a `trace_chrome` build. `gt_playtest`
//! writes the file, with no header; the columns are
//! `frame_index,elapsed_s,camera_height_y,admitted,evicted,landed,gpu_ms,vram_mb,shadows,
//! opaque_ms`,
//! each scan list `;`-joined. TraceLab (`~/Projects/Hobby/julia-projects`,
//! `--frames`) reads the first five. `landed` names the scans first on the GPU
//! this frame, so the gap before their row is the frame that uploaded them.
//! `gpu_ms` is the GPU time of the newest frame the timestamp queries
//! reported (a few frames back; empty when none came this frame), `vram_mb`
//! the game's VRAM use at the driver's last reading (once a second),
//! `shadows` the GPU governor's shadow level (0 Low to 5 Precision),
//! `opaque_ms` the main opaque pass's share of `gpu_ms`, where the ground and
//! the hangar are drawn (empty like `gpu_ms`).

use bevy::diagnostic::{DiagnosticPath, DiagnosticsStore};
use bevy::platform::time::Instant;
use bevy::prelude::*;
use gt_gpu::{GpuFrameTime, GpuQuality};
use gt_playtest::{FrameTracePlugin, FrameTraceSystems, TraceColumns};
use gt_stream::StreamSystems;

use crate::assets::gpu_scans::{GpuScans, ScanTraffic};
use crate::player::PlayerCamera;
use crate::states::AppState;

/// The columns after `frame_index,elapsed_s`, which `gt_playtest` fills.
const COLUMNS: [&str; 8] = [
    "camera_height_y",
    "admitted",
    "evicted",
    "landed",
    "gpu_ms",
    "vram_mb",
    "shadows",
    "opaque_ms",
];

/// Bevy's span round the main camera's opaque pass.
const OPAQUE_PASS: DiagnosticPath =
    DiagnosticPath::const_new("render/main_opaque_pass_3d/elapsed_gpu");

/// Writes the trace when `--trace-frames` names a file. Add it after
/// `DefaultPlugins` (the trace logs as it opens) and `GpuScansPlugin`, whose
/// `ScanTraffic` it reads.
pub struct FrameColumnsPlugin;

impl Plugin for FrameColumnsPlugin {
    fn build(&self, app: &mut App) {
        let trace = FrameTracePlugin {
            header: false,
            ..FrameTracePlugin::from_args(std::env::args(), AppState::InGame, COLUMNS.to_vec())
        };
        if trace.path.is_some() {
            app.add_systems(
                Last,
                fill_frame_columns
                    .after(StreamSystems)
                    .before(FrameTraceSystems)
                    .run_if(in_state(AppState::InGame)),
            );
        }
        app.add_plugins(trace);
    }
}

fn fill_frame_columns(
    cameras: Query<&Transform, With<PlayerCamera>>,
    mut traffic: MessageReader<ScanTraffic>,
    (gpu, scans, quality): (Res<GpuFrameTime>, Res<GpuScans>, Res<GpuQuality>),
    (diagnostics, mut opaque_seen): (Res<DiagnosticsStore>, Local<Option<Instant>>),
    mut columns: ResMut<TraceColumns>,
) {
    let traffic: Vec<_> = traffic.read().copied().collect();
    let cells = frame_cells(
        cameras.single().ok().map(|camera| camera.translation.y),
        &traffic,
        gpu.ms.filter(|_| gpu.fresh),
        scans.driver_usage().map(|bytes| bytes >> 20),
        quality.level,
        new_opaque_ms(&diagnostics, &mut opaque_seen),
    );
    for (name, cell) in COLUMNS.into_iter().zip(cells) {
        columns.set(name, cell);
    }
}

/// The opaque pass's GPU time in the newest reported frame, summed over the
/// views that ran it (as `gpu_ms` is); `None` when that frame is `seen`.
fn new_opaque_ms(store: &DiagnosticsStore, seen: &mut Option<Instant>) -> Option<f32> {
    let pass = store.get(&OPAQUE_PASS)?;
    let newest = pass.measurement()?.time;
    if seen.replace(newest) == Some(newest) {
        return None;
    }
    let ms: f64 = pass
        .measurements()
        .filter(|measurement| measurement.time == newest)
        .map(|measurement| measurement.value)
        .sum();
    Some(ms as f32)
}

/// One frame's cells, in `COLUMNS` order.
fn frame_cells(
    camera_y: Option<f32>,
    traffic: &[ScanTraffic],
    gpu_ms: Option<f32>,
    vram_mb: Option<u64>,
    shadows: usize,
    opaque_ms: Option<f32>,
) -> [String; COLUMNS.len()] {
    let scans = |pick: fn(&ScanTraffic) -> Option<&'static str>| {
        traffic
            .iter()
            .filter_map(pick)
            .collect::<Vec<_>>()
            .join(";")
    };
    [
        format!("{:.2}", camera_y.unwrap_or(f32::NAN)),
        scans(|scan| match scan {
            ScanTraffic::Loading(path) => Some(path),
            _ => None,
        }),
        scans(|scan| match scan {
            ScanTraffic::Left(path) => Some(path),
            _ => None,
        }),
        scans(|scan| match scan {
            ScanTraffic::Landed(path) => Some(path),
            _ => None,
        }),
        millis(gpu_ms),
        vram_mb.map_or(String::new(), |mb| mb.to_string()),
        shadows.to_string(),
        millis(opaque_ms),
    ]
}

fn millis(ms: Option<f32>) -> String {
    ms.map_or(String::new(), |ms| format!("{ms:.2}"))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::diagnostic::{Diagnostic, DiagnosticMeasurement};
    use gt_playtest::csv_row;

    use super::*;

    #[test]
    fn a_row_lists_each_kind_of_scan_traffic_in_its_column() {
        let traffic = [
            ScanTraffic::Loading("a.glb"),
            ScanTraffic::Landed("c.glb"),
            ScanTraffic::Loading("b.glb"),
            ScanTraffic::Left("d.glb"),
        ];
        let cells = frame_cells(Some(2.5), &traffic, Some(14.256), Some(3_210), 3, Some(6.5));
        assert_eq!(
            csv_row(7, 12.34567, &cells),
            "7,12.3457,2.50,a.glb;b.glb,d.glb,c.glb,14.26,3210,3,6.50\n"
        );
    }

    #[test]
    fn a_quiet_frame_leaves_the_scan_columns_empty() {
        let cells = frame_cells(Some(41.0), &[], None, None, 2, None);
        assert_eq!(
            csv_row(0, 0.0, &cells),
            "0,0.0000,41.00,,,,,,2,\n",
            "nor does a frame without GPU timings or a VRAM reading fill those"
        );
    }

    #[test]
    fn the_camera_cell_reads_nan_without_a_camera() {
        let cells = frame_cells(None, &[], None, None, 2, None);
        assert_eq!(cells[0], "NaN");
    }

    /// Stores `value` for the opaque pass at `time`, as the render app does.
    fn record(store: &mut DiagnosticsStore, time: Instant, value: f64) {
        if store.get(&OPAQUE_PASS).is_none() {
            store.add(Diagnostic::new(OPAQUE_PASS));
        }
        if let Some(pass) = store.get_mut(&OPAQUE_PASS) {
            pass.add_measurement(DiagnosticMeasurement { time, value });
        }
    }

    #[test]
    fn opaque_ms_is_the_newest_frames_opaque_pass_once() {
        let mut store = DiagnosticsStore::default();
        let mut seen = None;
        assert_eq!(new_opaque_ms(&store, &mut seen), None, "nothing yet");
        let first = Instant::now();
        record(&mut store, first, 4.0);
        assert_eq!(new_opaque_ms(&store, &mut seen), Some(4.0));
        assert_eq!(new_opaque_ms(&store, &mut seen), None, "the same frame");
        // Two views of the next frame.
        let next = first + Duration::from_millis(16);
        record(&mut store, next, 5.0);
        record(&mut store, next, 1.5);
        assert_eq!(new_opaque_ms(&store, &mut seen), Some(6.5));
    }
}
