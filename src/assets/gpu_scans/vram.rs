//! The GPU effects tier, settled once at startup from the driver's VRAM
//! reading (`gt_stream::read_vram`), and the log line that names it.

use bevy::prelude::*;
use bevy::render::render_resource::WgpuFeatures;
use bevy::render::renderer::{RenderAdapter, RenderAdapterInfo, RenderDevice};
use gt_stream::read_vram;

use crate::launch::LaunchOptions;

use super::tier::gib;
use super::{GpuScans, GpuTier, TierLevel};

/// Decides the session's GPU tier at startup, before the Zone spawns the
/// effects that scale with it: from the card's size, or the fallback where the
/// driver reports none.
pub fn settle_gpu_tier(
    mut tier: ResMut<GpuTier>,
    device: Option<Res<RenderDevice>>,
    adapter: Option<Res<RenderAdapterInfo>>,
    features: Option<Res<RenderAdapter>>,
    launch: Res<LaunchOptions>,
) {
    let reading = device.and_then(|device| read_vram(&device));
    let integrated = adapter.is_some_and(|adapter| shares_system_memory(&adapter));
    let ray_tracing = features.is_some_and(|adapter| {
        adapter
            .features()
            .contains(WgpuFeatures::EXPERIMENTAL_RAY_QUERY)
    });
    tier.settle_with(
        reading,
        launch.vram_gb.map(gib),
        launch.gpu_tier,
        integrated,
        ray_tracing,
    );
    let level = tier.level();
    if launch.gpu_tier == Some(TierLevel::Ultra)
        && reading.is_some_and(|reading| reading.card < gib(15.0))
    {
        warn!(
            "GPU: Ultra forced on a card below 15 GiB; fixture only, live VRAM budget still applies"
        );
    }
    if ray_tracing && level >= TierLevel::Exceptional && launch.gpu_tier.is_none() {
        info!(
            "GPU: effects at the {level:?} tier for a ray-tracing card; `--gpu-tier strong` if the Golden Sphere runs slow"
        );
    } else {
        info!("GPU: effects at the {level:?} tier");
    }
}

/// Logs the card's size and the effects tier once, beside `gt_stream`'s first
/// "VRAM: driver budget" line, as Roadside's tools expect.
pub fn log_gpu_card(scans: Res<GpuScans>, tier: Res<GpuTier>, mut logged: Local<bool>) {
    if *logged {
        return;
    }
    let Some(reading) = scans.first_reading() else {
        return;
    };
    *logged = true;
    let (card, level) = (reading.card as f64 / (1u64 << 30) as f64, tier.level());
    info!("GPU: a {card:.1} GB card, effects at the {level:?} tier");
}

/// Whether the GPU is integrated (or a CPU renderer): the device-local heap
/// `read_vram` reports is then the system's RAM, not a card's.
#[cfg(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd"
))]
fn shares_system_memory(adapter: &RenderAdapterInfo) -> bool {
    use wgpu::DeviceType;
    matches!(
        adapter.device_type,
        DeviceType::IntegratedGpu | DeviceType::Cpu
    )
}

/// Without `read_vram` there is no heap reading to mistake for a card's.
#[cfg(not(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_os = "freebsd"
)))]
fn shares_system_memory(_adapter: &RenderAdapterInfo) -> bool {
    false
}
