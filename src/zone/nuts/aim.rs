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
use crate::zone::collect::{Collectible, Hoard};
use crate::zone::inventory::{Inventory, Weight};

/// Half a metre each way: a cross a metre across.
const RING_LIFT: f32 = 0.05;
const RING_PX: f32 = 24.0;
const RING_MIN: f32 = 0.3;
const RING_MAX: f32 = 8.0;
const SEGMENTS: usize = 40;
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
pub(super) fn pointer_ground(terrain: &Terrain, window: &Window, cameras: &Aim) -> Option<Vec3> {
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


/// Ring points on the rendered ground: STUB.
fn ring_points(_terrain: &Terrain, _centre: Vec2, _radius: f32) -> [Vec3; SEGMENTS] {
    [Vec3::ZERO; SEGMENTS]
}

fn ring_radius(_pixels_per_metre: f32, _held: bool) -> f32 {
    0.0
}

fn is_held(_from: Vec3, _target: Vec3) -> bool {
    false
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Style {
    pale: Color,
    dashed: bool,
}

fn reticle_style(_held: bool) -> Style {
    Style { pale: PALE, dashed: false }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Preview {
    Nut,
    Thing(Hoard),
}

fn preview_for(_nuts: usize, _thing: Option<Collectible>) -> Option<Preview> {
    None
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

    fn flat(terrain: &Terrain, at: Vec2) -> Vec3 {
        at.extend(terrain.mesh_height_at(at)).xzy()
    }

    #[test]
    fn the_ring_hugs_the_rendered_ground_on_a_slope() {
        let terrain = Terrain::new();
        // Find a steep spot: the steepest of a coarse sweep.
        let (mut steepest, mut at) = (0.0, Vec2::ZERO);
        for i in 0..200 {
            let p = Vec2::new(-900.0 + i as f32 * 9.0, 300.0);
            let drop = (terrain.mesh_height_at(p) - terrain.mesh_height_at(p + Vec2::X * 2.0)).abs();
            if drop > steepest {
                (steepest, at) = (drop, p);
            }
        }
        assert!(steepest > 0.3, "no slope found: {steepest}");
        let ring = ring_points(&terrain, at, 1.0);
        for point in ring {
            let ground = terrain.mesh_height_at(point.xz());
            assert!(
                (point.y - ground - RING_LIFT).abs() < 1e-4,
                "{point} over {ground}"
            );
            assert!((point.xz().distance(at) - 1.0).abs() < 1e-4);
        }
        let lo = ring.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        let hi = ring.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        assert!(hi - lo > 0.05, "a flat ring on a slope: {}", hi - lo);
    }

    #[test]
    fn the_ring_keeps_its_screen_size_within_its_clamp() {
        // Pixels per metre from over the shoulder (large) out to the whole map (tiny).
        for ppm in [400.0, 100.0, 30.0, 8.0, 2.0, 0.5, 0.05] {
            let r = ring_radius(ppm, false);
            assert!((RING_MIN..=RING_MAX).contains(&r), "{ppm}: {r}");
            let px = r * ppm;
            if (RING_PX / ppm) > RING_MIN && (RING_PX / ppm) < RING_MAX {
                assert!((px - RING_PX).abs() < 1e-3, "{ppm}: {px} px");
            }
        }
        assert!(ring_radius(1e-6, false) <= RING_MAX, "far zoom clamps");
        assert!(ring_radius(1e6, false) >= RING_MIN, "near zoom clamps");
    }

    #[test]
    fn past_the_range_the_landing_is_held_and_the_ring_tightens_and_dashes() {
        let from = Vec3::new(10.0, 0.0, 10.0);
        assert!(!is_held(from, from + Vec3::X * (RANGE - 0.5)));
        assert!(is_held(from, from + Vec3::X * (RANGE + 0.5)));
        assert!(is_held(from, from + Vec3::new(30.0, 5.0, 40.0)));
        assert!(ring_radius(50.0, true) < ring_radius(50.0, false));
        let (held, free) = (reticle_style(true), reticle_style(false));
        assert!(held.dashed && !free.dashed);
        assert_ne!(held.pale, free.pale, "dimmer when held");
    }

    #[test]
    fn the_reticle_looks_the_same_over_a_hidden_anomaly_water_or_dry() {
        // The style is a function of the range limit alone: no anomaly, water
        // or jelly is an input, so none can be given away.
        let terrain = Terrain::new();
        let water = Vec2::new(-300.0, 100.0);
        let from = flat(&terrain, water - Vec2::X * 4.0);
        let over_water = flat(&terrain, water);
        let over_land = flat(&terrain, Vec2::new(44.0, -20.0));
        let near = |target: Vec3| is_held(from, from + (target - from).normalize() * 4.0);
        assert_eq!(
            reticle_style(near(over_water)),
            reticle_style(near(over_land))
        );
    }

    #[test]
    fn the_miniature_is_the_nut_first_else_the_thing_to_throw() {
        let item = |hoard| Collectible { hoard, id: 3 };
        assert_eq!(preview_for(0, None), None);
        assert_eq!(preview_for(4, None), Some(Preview::Nut));
        assert_eq!(
            preview_for(0, Some(item(Hoard::Artifact))),
            Some(Preview::Thing(Hoard::Artifact))
        );
        assert_eq!(
            preview_for(2, Some(item(Hoard::Prop))),
            Some(Preview::Nut),
            "G's nut shows while the pouch has one"
        );
    }
}
