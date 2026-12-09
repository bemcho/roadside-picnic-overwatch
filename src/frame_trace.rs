//! Roadside's columns for `--trace-frames <FILE>`: one CSV row per in-game
//! frame, for hunting hitches without a `trace_chrome` build. `gt_playtest`
//! writes the file, with no header; the columns are
//! `frame_index,elapsed_s,camera_height_y,admitted,evicted,landed,gpu_ms,vram_mb,shadows`,
//! each scan list `;`-joined. TraceLab (`~/Projects/Hobby/julia-projects`,
//! `--frames`) reads the first five. `landed` names the scans first on the GPU
//! this frame, so the gap before their row is the frame that uploaded them.
//! `gpu_ms` is the GPU time of the newest frame the timestamp queries
//! reported (a few frames back; empty when none came this frame), `vram_mb`
//! the game's VRAM use at the driver's last reading (once a second),
//! `shadows` the GPU governor's shadow level (0 Low to 5 Precision).

use bevy::prelude::*;
use gt_gpu::{GpuFrameTime, GpuQuality};
use gt_playtest::{FrameTracePlugin, FrameTraceSystems, TraceColumns};
use gt_stream::StreamSystems;

use crate::assets::gpu_scans::{GpuScans, ScanTraffic};
use crate::player::PlayerCamera;
use crate::states::AppState;

/// The columns after `frame_index,elapsed_s`, which `gt_playtest` fills.
const COLUMNS: [&str; 7] = [
    "camera_height_y",
    "admitted",
    "evicted",
    "landed",
    "gpu_ms",
    "vram_mb",
    "shadows",
];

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
    mut columns: ResMut<TraceColumns>,
) {
    let traffic: Vec<_> = traffic.read().copied().collect();
    let cells = frame_cells(
        cameras.single().ok().map(|camera| camera.translation.y),
        &traffic,
        gpu.ms.filter(|_| gpu.fresh),
        scans.driver_usage().map(|bytes| bytes >> 20),
        quality.level,
    );
    for (name, cell) in COLUMNS.into_iter().zip(cells) {
        columns.set(name, cell);
    }
}

/// One frame's cells, in `COLUMNS` order.
fn frame_cells(
    camera_y: Option<f32>,
    traffic: &[ScanTraffic],
    gpu_ms: Option<f32>,
    vram_mb: Option<u64>,
    shadows: usize,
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
        gpu_ms.map_or(String::new(), |ms| format!("{ms:.2}")),
        vram_mb.map_or(String::new(), |mb| mb.to_string()),
        shadows.to_string(),
    ]
}

#[cfg(test)]
mod tests {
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
        let cells = frame_cells(Some(2.5), &traffic, Some(14.256), Some(3_210), 3);
        assert_eq!(
            csv_row(7, 12.34567, &cells),
            "7,12.3457,2.50,a.glb;b.glb,d.glb,c.glb,14.26,3210,3\n"
        );
    }

    #[test]
    fn a_quiet_frame_leaves_the_scan_columns_empty() {
        let cells = frame_cells(Some(41.0), &[], None, None, 2);
        assert_eq!(
            csv_row(0, 0.0, &cells),
            "0,0.0000,41.00,,,,,,2\n",
            "nor does a frame without GPU timings or a VRAM reading fill those"
        );
    }

    #[test]
    fn the_camera_cell_reads_nan_without_a_camera() {
        let cells = frame_cells(None, &[], None, None, 2);
        assert_eq!(cells[0], "NaN");
    }
}
