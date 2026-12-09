//! Which UHD scans hold a copy on the GPU: the files that are scans, and
//! Roadside's states wired into the template's `gt_stream`.
//!
//! The books and the pipeline are `gt_stream`'s: `GpuScans` is its
//! `StreamedModels`, which callers `want` and `pin` scans in each frame and
//! show a scan's `scene` from once it is on the GPU; `plan` says what to load
//! and what to drop, and its plugin loads the admitted scans render-only,
//! measures them, hands them to the render world a few parts a frame, learns
//! from the render world when they are resident, keeps the budget on the
//! driver's live VRAM reading and survives an out-of-memory error. Its numbers
//! (`StreamRules`) are Roadside's, held by its defaults.
//!
//! This module and its children keep what is Roadside's: which files are scans
//! (`assets::uhd`, `UhdFiles`, the `ram://` fill; `streaming`), the fallback
//! budget's numbers, the distance callers start wanting a scan at, the GPU
//! effects tier (`tier`, `vram`) and the death hold (`streaming::note_respawn_coming`).

mod streaming;
pub mod tier;
mod vram;

#[cfg(test)]
mod trace;

#[cfg(test)]
pub use gt_stream::VramReading;
pub use gt_stream::{StreamRules, StreamTraffic as ScanTraffic, StreamedModels as GpuScans};
pub use streaming::GpuScansPlugin;
pub use tier::{GpuTier, TierLevel};
pub(crate) use vram::settle_gpu_tier;

/// Metres short of the range where a scan shows at which callers start wanting
/// it, so it is on the GPU by the time it is needed.
pub const UPLOAD_LEAD: f32 = 40.0;
/// GiB the desktop holds, for the fallback only (0.63 GiB measured on the 2060).
pub const DESKTOP_GB: f32 = 0.6;
/// GiB the game holds without any streamed scan, measured at the map overview:
/// for the fallback only, as a live reading measures the game itself.
pub const GAME_VRAM_GB: f32 = 2.4;
/// Seconds the respawn may wait for `StreamRules::relocation_free_gb` to show free.
pub const RESPAWN_WAIT_SECONDS: f32 = 5.0;

#[cfg(test)]
pub(crate) mod tests {
    use bevy::prelude::{Handle, default};

    use crate::launch::LaunchOptions;

    use super::*;

    /// The scan budget the plugin falls back on when the driver cannot report
    /// VRAM, from the plugin's own values for a card of `vram_gb` (`--vram`).
    fn scan_budget(vram_gb: Option<f32>) -> u64 {
        let plugin = streaming::stream_plugin(&LaunchOptions {
            vram_gb,
            ..default()
        });
        gt_stream::fallback_budget(
            plugin.assumed_card_gb,
            plugin.fallback_rest_gb,
            plugin.rules.margin_gb,
        )
    }

    /// Wants the scan, plans it in with room to spare, reports its size, and
    /// confirms it on the GPU.
    pub(crate) fn fake_loaded(scans: &mut GpuScans, path: &'static str, bytes: u64, shown: f32) {
        scans.want(path, 0.0);
        assert_eq!(scans.plan(shown).load, [path], "{path} needs room");
        scans.measured(path, Some(bytes));
        scans.insert_resident(path, Handle::default());
    }

    #[test]
    fn the_fallback_budget_is_vram_minus_the_game_the_desktop_and_a_margin() {
        // GiB as bytes, independent of the production conversion.
        let gib = |gb: f32| (gb * (1u64 << 30) as f32) as u64;
        let margin = StreamRules::default().margin_gb;
        assert_eq!(
            scan_budget(Some(GAME_VRAM_GB + DESKTOP_GB + margin + 2.0)),
            gib(2.0)
        );
        assert_eq!(scan_budget(Some(1.0)), 0);
    }

    #[test]
    fn the_default_card_leaves_room_for_scans() {
        assert!(scan_budget(None) > 0);
    }

    #[test]
    fn roadside_streaming_keeps_its_numbers() {
        // Roadside rides on the crate's defaults: a template change to them must be
        // a decision made here.
        assert_eq!(
            StreamRules::default(),
            StreamRules {
                keep_seconds: 120.0,
                margin_gb: 0.5,
                headroom_gb: 0.5,
                bytes_per_file_byte: 1.65,
                prefill_lead: 500.0,
                free_wait_seconds: 30.0,
                oom_squeeze_gb: 0.5,
                relocation_free_gb: 0.6,
                settle_seconds: 3.0,
                orphaned_relocation_seconds: 600.0,
                upload_bytes_per_frame: 12 << 20,
            }
        );
    }
}
