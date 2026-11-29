//! `--trace-frames <FILE>`: one CSV row per in-game frame, for hunting hitches
//! without a `trace_chrome` build. No header; the columns are
//! `frame_index,elapsed_s,camera_height_y,admitted,evicted,landed`, each scan
//! list `;`-joined. TraceLab (`~/Projects/Hobby/julia-projects`, `--frames`)
//! reads the first five. `landed` names the scans first on the GPU this frame,
//! so the gap before their row is the frame that uploaded them.

use std::fs::File;
use std::io::{BufWriter, Write};

use bevy::diagnostic::FrameCount;
use bevy::prelude::*;

use crate::assets::gpu_scans::{ScanTraffic, admit_scans};
use crate::launch::LaunchOptions;
use crate::player::PlayerCamera;
use crate::states::AppState;

/// Writes the trace when `--trace-frames` names a file. Add it after
/// `GpuScansPlugin`, whose `ScanTraffic` it reads.
pub struct FrameTracePlugin;

impl Plugin for FrameTracePlugin {
    fn build(&self, app: &mut App) {
        let Some(path) = app
            .world()
            .get_resource::<LaunchOptions>()
            .and_then(|launch| launch.trace_frames.clone())
        else {
            return;
        };
        match File::create(&path) {
            Ok(file) => {
                info!("Tracing frames to {}", path.display());
                app.insert_resource(FrameTrace(Some(BufWriter::new(file))))
                    .add_systems(
                        Last,
                        trace_frame
                            .after(admit_scans)
                            .run_if(in_state(AppState::InGame)),
                    );
            }
            Err(error) => warn!("--trace-frames cannot write {}: {error}", path.display()),
        }
    }
}

/// The open trace file; `None` once a write failed.
#[derive(Resource)]
struct FrameTrace(Option<BufWriter<File>>);

/// Appends this frame's row, flushed at once so a killed run keeps its trace.
fn trace_frame(
    frames: Res<FrameCount>,
    time: Res<Time<Real>>,
    cameras: Query<&Transform, With<PlayerCamera>>,
    mut traffic: MessageReader<ScanTraffic>,
    mut trace: ResMut<FrameTrace>,
) {
    let traffic: Vec<_> = traffic.read().copied().collect();
    let Some(file) = trace.0.as_mut() else {
        return;
    };
    let camera_y = cameras
        .single()
        .map_or(f32::NAN, |camera| camera.translation.y);
    let row = frame_row(frames.0, time.elapsed_secs_f64(), camera_y, &traffic);
    if let Err(error) = file.write_all(row.as_bytes()).and_then(|()| file.flush()) {
        warn!("--trace-frames stopped: {error}");
        trace.0 = None;
    }
}

/// One CSV row, newline included.
fn frame_row(index: u32, elapsed_s: f64, camera_y: f32, traffic: &[ScanTraffic]) -> String {
    let scans = |pick: fn(&ScanTraffic) -> Option<&'static str>| {
        traffic
            .iter()
            .filter_map(pick)
            .collect::<Vec<_>>()
            .join(";")
    };
    let admitted = scans(|scan| match scan {
        ScanTraffic::Loading(path) => Some(path),
        _ => None,
    });
    let evicted = scans(|scan| match scan {
        ScanTraffic::Left(path) => Some(path),
        _ => None,
    });
    let landed = scans(|scan| match scan {
        ScanTraffic::Landed(path) => Some(path),
        _ => None,
    });
    format!("{index},{elapsed_s:.4},{camera_y:.2},{admitted},{evicted},{landed}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_lists_each_kind_of_scan_traffic_in_its_column() {
        let traffic = [
            ScanTraffic::Loading("a.glb"),
            ScanTraffic::Landed("c.glb"),
            ScanTraffic::Loading("b.glb"),
            ScanTraffic::Left("d.glb"),
        ];
        assert_eq!(
            frame_row(7, 12.34567, 2.5, &traffic),
            "7,12.3457,2.50,a.glb;b.glb,d.glb,c.glb\n"
        );
    }

    #[test]
    fn a_quiet_frame_leaves_the_scan_columns_empty() {
        assert_eq!(frame_row(0, 0.0, 41.0, &[]), "0,0.0000,41.00,,,\n");
    }
}
