//! How finely the ground and the hangar's surfaces are drawn: `SurfaceDetail`,
//! chosen from the GPU tier and the graphics preset, or forced by `--surfaces`.

use bevy::prelude::*;
use bevy::render::render_resource::RenderPipelineDescriptor;
use bevy::shader::ShaderDefVal;

use crate::assets::gpu_scans::{GpuTier, TierLevel, settle_gpu_tier};
use crate::launch::LaunchOptions;

/// The graphics preset Low: 0 is Auto, then `ui::text::GRAPHICS_PRESETS`.
const LOW_PRESET: usize = 1;

/// Which surfaces the materials draw.
#[derive(Resource, Reflect, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SurfaceDetail {
    /// The tiled scan swatches and the shaders as they were before.
    #[default]
    Classic,
    /// Baked generator maps, live macro layers and the wet model.
    Procedural,
    /// Procedural without the fade by pixel footprint: the control the
    /// shimmer measurement compares against.
    Unfiltered,
}

impl SurfaceDetail {
    /// `--surfaces`'s value.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "classic" => Some(Self::Classic),
            "procedural" => Some(Self::Procedural),
            "unfiltered" => Some(Self::Unfiltered),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Procedural => "procedural",
            Self::Unfiltered => "unfiltered",
        }
    }
}

/// The part of a surface material's pipeline key that its `SurfaceDetail` sets
/// (`#[bind_group_data]`), so a change of detail specializes it again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SurfaceKey {
    procedural: bool,
    unfiltered: bool,
}

impl From<SurfaceDetail> for SurfaceKey {
    fn from(detail: SurfaceDetail) -> Self {
        Self {
            procedural: detail != SurfaceDetail::Classic,
            unfiltered: detail == SurfaceDetail::Unfiltered,
        }
    }
}

impl SurfaceKey {
    /// The shaders' `SURFACE_PROCEDURAL` and `SURFACE_UNFILTERED`.
    fn shader_defs(self) -> [ShaderDefVal; 2] {
        [
            ShaderDefVal::Bool("SURFACE_PROCEDURAL".into(), self.procedural),
            ShaderDefVal::Bool("SURFACE_UNFILTERED".into(), self.unfiltered),
        ]
    }

    /// Sets the defs for every stage of a material's pipeline.
    pub fn define(self, descriptor: &mut RenderPipelineDescriptor) {
        // A depth-only pipeline has no fragment stage.
        if let Some(fragment) = &mut descriptor.fragment {
            fragment.shader_defs.extend(self.shader_defs());
        }
        descriptor.vertex.shader_defs.extend(self.shader_defs());
    }
}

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

    #[test]
    fn every_name_parses_back() {
        for detail in [Classic, Procedural, Unfiltered] {
            assert_eq!(SurfaceDetail::parse(detail.name()), Some(detail));
        }
        assert_eq!(SurfaceDetail::parse("Procedural"), None);
        assert_eq!(SurfaceDetail::parse(""), None);
    }

    #[test]
    fn the_key_sets_the_shader_defs() {
        let defs = |detail| SurfaceKey::from(detail).shader_defs();
        let expected = |procedural, unfiltered| {
            [
                ShaderDefVal::Bool("SURFACE_PROCEDURAL".into(), procedural),
                ShaderDefVal::Bool("SURFACE_UNFILTERED".into(), unfiltered),
            ]
        };
        assert_eq!(defs(Classic), expected(false, false));
        assert_eq!(defs(Procedural), expected(true, false));
        assert_eq!(defs(Unfiltered), expected(true, true));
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
