//! The aim cross: while a throw is possible, a small cross lies on the ground
//! where a nut (or any carried small thing, thrown with J or R) would come down, the pointer's ground point held to `RANGE`.
//! A plain reticle: it marks nothing of the world and shows no arc.

use bevy::gizmos::config::{GizmoConfig, GizmoConfigGroup, GizmoLineConfig};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::{Aim, NutPouch, RANGE, Thrower};
use crate::player::{Driving, Galosh, cast_to_ground};
use crate::states::{CutScene, InGamePhase};
use crate::ui::map_is_open;
use crate::world::Terrain;
use crate::zone::inventory::{Inventory, Weight};

/// Half a metre each way: a cross a metre across.
const ARM: f32 = 0.5;
/// How far over the ground the cross lies; the pale strokes ride a little higher.
const LIFT: f32 = 0.05;
const PALE_LIFT: f32 = 0.02;
const DARK: Color = Color::srgb(0.04, 0.04, 0.05);
const PALE: Color = Color::srgb(0.9, 0.88, 0.8);

/// The gizmo groups the cross is drawn with, at the near plane like K's
/// outlines so the ground never hides it: a wide dark stroke under a thin pale one.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct AimDark;
#[derive(Default, Reflect, GizmoConfigGroup)]
struct AimPale;

pub(in crate::zone) struct AimPlugin;

impl Plugin for AimPlugin {
    fn build(&self, app: &mut App) {
        let strokes = |width| GizmoConfig {
            line: GizmoLineConfig { width, ..default() },
            depth_bias: -1.0,
            ..default()
        };
        app.insert_gizmo_config(AimDark, strokes(5.0))
            .insert_gizmo_config(AimPale, strokes(2.0))
            .add_systems(
                Update,
                draw_aim_cross
                    .run_if(in_state(InGamePhase::Running))
                    .run_if(in_state(CutScene::Off))
                    .run_if(not(map_is_open)),
            );
    }
}

/// The horizontal way a throw from `from` toward `to` covers: no farther than `RANGE`.
pub(super) fn across(from: Vec3, to: Vec3) -> Vec2 {
    (to - from).xz().clamp_length_max(RANGE)
}

/// The stalker throws on foot or from the galosh's deck, not from inside a car's armor.
pub(in crate::zone) fn may_throw(
    driving: Option<&Driving>,
    galoshes: &Query<(), With<Galosh>>,
) -> bool {
    driving.is_none_or(|driving| galoshes.contains(driving.0))
}

/// Where the pointer meets the ground, if it does.
pub(in crate::zone) fn pointer_ground(
    terrain: &Terrain,
    window: &Window,
    cameras: &Aim,
) -> Option<Vec3> {
    let cursor = window.cursor_position()?;
    let (camera, eye) = cameras.single().ok()?;
    let ray = camera.viewport_to_world(eye, cursor).ok()?;
    cast_to_ground(terrain, ray)
}

/// Where a throw from `from` toward `target` comes down: held to `RANGE`, on
/// the rendered ground the flying nut lands on. Throwing aims at this point,
/// so a target beyond the range, at another height, lands where the cross lies.
pub(in crate::zone) fn landing_point(terrain: &Terrain, from: Vec3, target: Vec3) -> Vec3 {
    let at = from.xz() + across(from, target);
    at.extend(terrain.mesh_height_at(at)).xzy()
}

/// Whether something can be thrown: a nut in the pouch or any small thing carried
/// (a big thing cannot be thrown, so it counts for nothing).
fn has_ammo(nuts_left: usize, small_carried: usize) -> bool {
    nuts_left > 0 || small_carried > 0
}

/// Where the cross lies for a throw from `stalker` toward `target`; nothing
/// when no throw is possible.
fn cross_at(
    terrain: &Terrain,
    stalker: Vec3,
    throws: bool,
    ammo: bool,
    target: Option<Vec3>,
) -> Option<Vec3> {
    if !throws || !ammo {
        return None;
    }
    Some(landing_point(terrain, stalker, target?))
}

fn draw_aim_cross(
    (mut dark, mut pale): (Gizmos<AimDark>, Gizmos<AimPale>),
    (terrain, pouch, inventory): (Res<Terrain>, Res<NutPouch>, Res<Inventory>),
    (window, cameras): (Single<&Window, With<PrimaryWindow>>, Aim),
    (stalkers, galoshes): (Thrower, Query<(), With<Galosh>>),
) {
    let Ok((stalker, driving)) = stalkers.single() else {
        return;
    };
    let target = pointer_ground(&terrain, &window, &cameras);
    let throws = may_throw(driving, &galoshes);
    let ammo = has_ammo(
        usize::from(pouch.remaining()),
        inventory.count(Weight::Small),
    );
    let Some(centre) = cross_at(&terrain, stalker.translation, throws, ammo, target) else {
        return;
    };
    stroke(&mut dark, centre + Vec3::Y * LIFT, DARK);
    stroke(&mut pale, centre + Vec3::Y * (LIFT + PALE_LIFT), PALE);
}

fn stroke<G: GizmoConfigGroup>(gizmos: &mut Gizmos<G>, centre: Vec3, color: Color) {
    gizmos.line(centre - Vec3::X * ARM, centre + Vec3::X * ARM, color);
    gizmos.line(centre - Vec3::Z * ARM, centre + Vec3::Z * ARM, color);
}

#[cfg(test)]
mod tests {
    use super::super::{GRAVITY, lob};
    use super::*;

    /// Where a nut thrown with `velocity` from `from` comes down to `floor`.
    fn lands(from: Vec3, mut velocity: Vec3, floor: f32) -> Vec3 {
        let mut at = from;
        let dt = 1.0 / 240.0;
        while at.y > floor || velocity.y > 0.0 {
            velocity.y -= GRAVITY * dt;
            at += velocity * dt;
        }
        at
    }

    fn cross(stalker: Vec3, pouch: u8, throws: bool, target: Option<Vec3>) -> Option<Vec3> {
        let terrain = Terrain::new();
        cross_at(&terrain, stalker, throws, pouch > 0, target)
    }

    #[test]
    fn the_cross_lies_where_the_nut_lands_inside_and_beyond_range() {
        let terrain = Terrain::new();
        let stalker = Vec3::new(40.0, terrain.mesh_height_at(Vec2::new(40.0, -20.0)), -20.0);
        let hand = stalker + Vec3::Y * 1.5;
        for metres in [4.0, 12.0, 30.0] {
            let at = stalker.xz() + Vec2::new(0.6, 0.8) * metres;
            let target = at.extend(terrain.mesh_height_at(at)).xzy();
            let found = cross(stalker, 5, true, Some(target)).expect("a cross");
            // The throw aims at the landing point, as `throw_nut` does.
            let aimed = landing_point(&terrain, stalker, target);
            let landed = lands(hand, lob(hand, aimed), found.y);
            assert!(
                found.xz().distance(landed.xz()) < 0.2,
                "{metres} m: {found}"
            );
            let along = found.xz().distance(stalker.xz());
            assert!(
                (along - metres.min(RANGE)).abs() < 1e-3,
                "{metres} m: {along}"
            );
        }
    }

    #[test]
    fn any_nut_or_small_thing_is_ammo_and_a_big_one_alone_is_not() {
        assert!(has_ammo(3, 0), "nuts only");
        assert!(has_ammo(0, 1), "a small thing only");
        assert!(has_ammo(3, 2), "both");
        assert!(!has_ammo(0, 0), "neither, a big thing alone included");
    }

    #[test]
    fn no_cross_when_no_throw_is_possible() {
        let stalker = Vec3::new(40.0, 0.0, -20.0);
        let target = Some(Vec3::new(44.0, 0.0, -20.0));
        assert!(cross(stalker, 5, true, target).is_some());
        assert!(cross(stalker, 0, true, target).is_none(), "pouch empty");
        assert!(cross(stalker, 5, false, target).is_none(), "in a car");
        assert!(
            cross(stalker, 5, true, None).is_none(),
            "pointer off the ground"
        );
    }
}
