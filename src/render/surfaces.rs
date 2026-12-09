//! How finely the ground and the hangar's surfaces are drawn: `SurfaceDetail`,
//! chosen from the GPU tier and the graphics preset, or forced by `--surfaces`.

use bevy::prelude::*;
use gt_surface::SurfaceDetail;

use crate::assets::gpu_scans::{GpuTier, TierLevel, settle_gpu_tier};
use crate::launch::LaunchOptions;

/// The graphics preset Low: 0 is Auto, then `ui::text::GRAPHICS_PRESETS`.
const LOW_PRESET: usize = 1;

/// The detail for a `tier` card on graphics `preset`: Modest cards and the Low
/// preset keep the classic surfaces. `forced` (`--surfaces`) wins over both.
pub fn surface_detail(
    tier: TierLevel,
    preset: usize,
    forced: Option<SurfaceDetail>,
) -> SurfaceDetail {
    forced.unwrap_or(if tier == TierLevel::Modest || preset == LOW_PRESET {
        SurfaceDetail::Classic
    } else {
        SurfaceDetail::Procedural
    })
}

/// Inserts `SurfaceDetail` once the tier is settled and keeps it in step with
/// the player's preset. Add it after the `LaunchOptions` resource.
pub struct SurfaceDetailPlugin;

impl Plugin for SurfaceDetailPlugin {
    fn build(&self, app: &mut App) {
        // Before `Startup`, where the terrain material is built.
        app.add_systems(PreStartup, choose_surfaces.after(settle_gpu_tier))
            .add_systems(
                PreUpdate,
                follow_preset.after(gt_settings::SettingsSystems::Apply),
            );
    }
}

pub(crate) fn choose_surfaces(
    tier: Res<GpuTier>,
    settings: Option<Res<gt_settings::Settings>>,
    launch: Res<LaunchOptions>,
    mut commands: Commands,
) {
    let preset = settings.map_or(0, |settings| settings.preset());
    let detail = surface_detail(tier.level(), preset, launch.surfaces);
    log_surfaces(detail, tier.level());
    commands.insert_resource(detail);
}

/// A preset change picks the detail again; the materials follow the resource.
fn follow_preset(
    mut changes: MessageReader<gt_settings::PresetChanged>,
    tier: Res<GpuTier>,
    launch: Res<LaunchOptions>,
    mut detail: ResMut<SurfaceDetail>,
) {
    for changed in changes.read() {
        let wanted = surface_detail(tier.level(), changed.0, launch.surfaces);
        if detail.set_if_neq(wanted) {
            log_surfaces(wanted, tier.level());
        }
    }
}

fn log_surfaces(detail: SurfaceDetail, tier: TierLevel) {
    info!("Surfaces: {} (tier {tier:?})", detail.name());
}

#[cfg(test)]
mod tests {
    use super::*;
    use SurfaceDetail::{Classic, Procedural, Unfiltered};

    const TIERS: [TierLevel; 4] = [
        TierLevel::Modest,
        TierLevel::Strong,
        TierLevel::Exceptional,
        TierLevel::Ultra,
    ];

    #[test]
    fn only_modest_cards_and_the_low_preset_keep_classic() {
        for tier in TIERS {
            // Auto, Low, Medium, High.
            for preset in 0..=3 {
                let wanted = if tier == TierLevel::Modest || preset == LOW_PRESET {
                    Classic
                } else {
                    Procedural
                };
                assert_eq!(
                    surface_detail(tier, preset, None),
                    wanted,
                    "{tier:?}, preset {preset}"
                );
            }
        }
        assert_eq!(crate::ui::text::GRAPHICS_PRESETS[LOW_PRESET - 1], "Low");
    }

    #[test]
    fn the_flag_wins_over_tier_and_preset() {
        for forced in [Classic, Procedural, Unfiltered] {
            for tier in TIERS {
                for preset in 0..=3 {
                    assert_eq!(surface_detail(tier, preset, Some(forced)), forced);
                }
            }
        }
    }

    /// The plugin in a headless app on a `tier` card.
    fn game_on(tier: TierLevel, forced: Option<SurfaceDetail>) -> App {
        let mut app = App::new();
        app.insert_resource(GpuTier::fallback(6.0, Some(tier)))
            .insert_resource(LaunchOptions {
                surfaces: forced,
                ..default()
            })
            .add_message::<gt_settings::PresetChanged>()
            .add_plugins(SurfaceDetailPlugin);
        app.update();
        app
    }

    fn after_preset(app: &mut App, preset: usize) -> SurfaceDetail {
        app.world_mut()
            .write_message(gt_settings::PresetChanged(preset));
        app.update();
        *app.world().resource::<SurfaceDetail>()
    }

    #[test]
    fn a_preset_change_picks_the_detail_again() {
        let mut app = game_on(TierLevel::Exceptional, None);
        assert_eq!(*app.world().resource::<SurfaceDetail>(), Procedural);
        assert_eq!(after_preset(&mut app, LOW_PRESET), Classic);
        assert_eq!(after_preset(&mut app, 0), Procedural);
    }

    #[test]
    fn a_preset_change_leaves_a_forced_detail() {
        let mut app = game_on(TierLevel::Exceptional, Some(Unfiltered));
        assert_eq!(after_preset(&mut app, LOW_PRESET), Unfiltered);
    }
}
