//! One capability policy for the stalker's footing, water and carried load.

use crate::world::{Collider, Footing, Terrain, Underfoot};
use crate::zone::inventory::{Inventory, SMALL_SLOTS, Weight};
use bevy::prelude::*;

/// Native carried-load fixture, independent of the history of collected items.
#[derive(Component, Clone, Copy, Debug, Default)]
pub(crate) struct CarryLoad(pub f32);

#[derive(Clone, Copy, Debug)]
pub(crate) struct EffortContext {
    pub footing: Footing,
    pub water_depth: f32,
    pub bog: bool,
    pub load: f32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct MovementCaps {
    pub speed_scale: f32,
    pub jump_scale: f32,
    pub roll_scale: f32,
    pub can_run: bool,
}

/// A malformed provider is treated as empty; otherwise the input is bounded.
pub(super) fn normalized_load(load: Option<&CarryLoad>) -> f32 {
    load.map_or(0.0, |load| unit(load.0))
}

/// The native fixture overrides the actual carried capacity for matched
/// measurements. Without a provider, a controller-only app is empty.
pub(super) fn carried_load(fixture: Option<&CarryLoad>, inventory: Option<&Inventory>) -> f32 {
    if fixture.is_some() {
        return normalized_load(fixture);
    }
    inventory.map_or(0.0, |inventory| {
        if inventory.count(Weight::Big) > 0 {
            1.0
        } else {
            unit(inventory.count(Weight::Small) as f32 / SMALL_SLOTS as f32)
        }
    })
}

fn unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

pub(super) fn context_at<'a>(
    terrain: &Terrain,
    feet: Vec3,
    solids: impl IntoIterator<Item = (&'a Collider, &'a GlobalTransform, Option<&'a Underfoot>)>,
    bog: bool,
    load: f32,
) -> EffortContext {
    let (footing, raised) = crate::world::contact_under(terrain, feet, solids);
    EffortContext {
        footing,
        water_depth: if raised {
            0.0
        } else {
            terrain.water_depth_at(feet.x, feet.z)
        },
        bog: !raised && bog,
        load,
    }
}

/// Surface impediments are alternative descriptions of the same resistance,
/// not independent multipliers. Load, unlike mud and water, is independent.
pub(crate) fn capabilities(context: EffortContext) -> MovementCaps {
    let load = unit(context.load);
    let water = unit(context.water_depth);
    let surface = surface_scale(context);
    MovementCaps {
        speed_scale: surface * (1.0 - 0.35 * load),
        jump_scale: surface * (1.0 - 0.55 * load),
        roll_scale: surface * (1.0 - 0.65 * load),
        can_run: !context.bog && water < 0.5,
    }
}

fn surface_scale(context: EffortContext) -> f32 {
    let mud = context.footing == Footing::Mud;
    let surface = if context.bog {
        0.5f32
    } else if mud {
        0.72
    } else {
        1.0
    };
    surface.min(1.0 - 0.46 * unit(context.water_depth))
}

/// A bog is the reference maximum for the extra mud extraction pose.
/// Burden lowers capability without pretending dry ground is sticky.
pub(super) fn mud_effort(context: EffortContext) -> f32 {
    unit(2.0 * (1.0 - surface_scale(context)))
}

/// A modest shorter-stride target is shared by both clip and step clock.
/// The foot correction can absorb the small difference from the dry clip.
pub(crate) fn stride_scale(effort: f32) -> f32 {
    1.0 - 0.1 * unit(effort)
}

/// Heavier steps are a little lower in pitch, never delayed by key timing.
pub(crate) fn step_pitch(effort: f32) -> f32 {
    1.0 - 0.12 * unit(effort)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dry(load: f32) -> EffortContext {
        EffortContext {
            footing: Footing::Asphalt,
            water_depth: 0.0,
            bog: false,
            load,
        }
    }

    #[test]
    fn avatar_effort_matrix() {
        let empty = capabilities(dry(0.0));
        let partial = capabilities(dry(0.5));
        let full = capabilities(dry(1.0));
        assert_eq!(empty.speed_scale, 1.0);
        assert_eq!(empty.jump_scale, 1.0);
        assert_eq!(empty.roll_scale, 1.0);
        assert!(empty.can_run && partial.can_run && full.can_run);
        assert_eq!(mud_effort(dry(1.0)), 0.0);
        for (a, b, c) in [
            (empty.speed_scale, partial.speed_scale, full.speed_scale),
            (empty.jump_scale, partial.jump_scale, full.jump_scale),
            (empty.roll_scale, partial.roll_scale, full.roll_scale),
        ] {
            assert!(a > b && b > c && c > 0.0);
        }
        assert_eq!(normalized_load(None), 0.0);
        assert_eq!(normalized_load(Some(&CarryLoad(f32::NAN))), 0.0);
        assert_eq!(normalized_load(Some(&CarryLoad(-1.0))), 0.0);
        assert_eq!(normalized_load(Some(&CarryLoad(2.0))), 1.0);
    }

    #[test]
    fn avatar_roll_inventory_load_provider() {
        use crate::zone::collect::{Collectible, Hoard};
        let mut inventory = Inventory::default();
        assert_eq!(carried_load(None, None), 0.0);
        assert_eq!(carried_load(None, Some(&inventory)), 0.0);
        for index in 0..SMALL_SLOTS {
            inventory
                .take(
                    Collectible {
                        hoard: Hoard::Stash,
                        id: index as u16,
                    },
                    false,
                )
                .expect("small slot");
            assert_eq!(
                carried_load(None, Some(&inventory)),
                (index + 1) as f32 / SMALL_SLOTS as f32
            );
        }
        assert_eq!(carried_load(Some(&CarryLoad(0.0)), Some(&inventory)), 0.0);
        inventory.drop_all();
        assert_eq!(carried_load(None, Some(&inventory)), 0.0);
        let lamp = crate::zone::artifacts::ARTIFACTS
            .iter()
            .position(|row| row.kind.weight() == Weight::Big)
            .expect("a big artifact");
        inventory
            .take(
                Collectible {
                    hoard: Hoard::Artifact,
                    id: lamp as u16,
                },
                true,
            )
            .expect("big slot");
        assert_eq!(carried_load(None, Some(&inventory)), 1.0);
    }

    #[test]
    fn avatar_effort_bog_single_penalty() {
        let mud = EffortContext {
            footing: Footing::Mud,
            ..dry(0.0)
        };
        let bog = capabilities(EffortContext { bog: true, ..mud });
        let watery = capabilities(EffortContext {
            bog: true,
            water_depth: 0.7,
            ..mud
        });
        assert_eq!(bog.speed_scale, 0.5);
        assert_eq!(mud_effort(EffortContext { bog: true, ..mud }), 1.0);
        assert_eq!(watery.speed_scale, bog.speed_scale);
        assert!(!bog.can_run && !watery.can_run);
        let dry_load = capabilities(dry(1.0));
        let full = capabilities(EffortContext {
            bog: true,
            load: 1.0,
            ..mud
        });
        assert_eq!(full.speed_scale, bog.speed_scale * dry_load.speed_scale);
        assert!(full.jump_scale < bog.jump_scale && full.roll_scale < bog.roll_scale);
        let wet = capabilities(EffortContext {
            water_depth: 0.9,
            ..mud
        });
        assert!(wet.speed_scale < capabilities(mud).speed_scale);
        assert!(!wet.can_run);
    }

    #[test]
    fn avatar_effort_platform_over_mud() {
        use crate::world::Pillar;
        let terrain = Terrain::new();
        // A dry bog's centre from the baked table (a fixed spot goes stale when
        // the dressing is re-baked), so only the mire makes it mud.
        let at = crate::world::BOGS
            .iter()
            .map(|bog| bog.at)
            .find(|at| terrain.water_depth_at(at.x, at.y) <= 0.0)
            .expect("the baked table holds a dry bog");
        assert_eq!(terrain.footing_at(at), Footing::Mud);
        let ground = terrain.mesh_height_at(at);
        let feet = at.extend(ground + 1.0).xzy();
        let pose = GlobalTransform::from_xyz(at.x, ground, at.y);
        let solid = Collider(&[Pillar {
            x: 0.0,
            z: 0.0,
            radius: 1.0,
            bottom: 0.0,
            top: 1.0,
        }]);
        let metal = Underfoot(Footing::Metal);
        let actual = context_at(&terrain, feet, [(&solid, &pose, Some(&metal))], true, 0.0);
        assert_eq!(actual.footing, Footing::Metal);
        assert_eq!(actual.water_depth, 0.0);
        assert!(!actual.bog);
        assert_eq!(capabilities(actual).speed_scale, 1.0);
        let on_ground = context_at(&terrain, feet.with_y(ground), [], true, 0.0);
        assert_eq!(on_ground.footing, Footing::Mud);
        assert_eq!(capabilities(on_ground).speed_scale, 0.5);
    }
}
