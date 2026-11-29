//! The Garage as Chapter 1 finds it: the canisters at the mouth of its open
//! bay with the silver cobweb strung from them up to the eaves, the full empty
//! three steps from them, the pit of witch's jelly and the tyre by the gate
//! whose shadow falls toward the sun. Spots are in the scan's model units
//! (x toward the open bay, z along it), placed by the site's pose.

use bevy::prelude::*;

use crate::world::garage_pose;

/// The scan's floor slab, in model units above its origin.
const FLOOR: f32 = -0.24;
/// The canisters against the bay's corner post, under the eave's edge.
const CANISTERS: Vec2 = Vec2::new(0.135, 0.06);
/// Three steps out from the canisters, toward the open apron.
const FULL_EMPTY: Vec2 = Vec2::new(0.2, 0.035);
/// The pit on the apron, a little jelly still in it.
const JELLY_PIT: Vec2 = Vec2::new(0.19, -0.17);
/// The tyre stack at the bay's far end, by the road.
const GATE_TYRE: Vec2 = Vec2::new(0.175, -0.35);
/// Where the galosh settles: the old road past the apron.
const LANDING: Vec2 = Vec2::new(0.34, -0.06);
/// Where the cobweb's threads meet the eave above the canisters, meters up.
const EAVE: f32 = 3.4;

/// A spot on the Garage's floor in world space.
fn floor_spot(spot: Vec2) -> Vec3 {
    garage_pose().transform_point(Vec3::new(spot.x, FLOOR, spot.y))
}

pub(crate) fn canisters() -> Vec3 {
    floor_spot(CANISTERS)
}

pub(crate) fn full_empty() -> Vec3 {
    floor_spot(FULL_EMPTY)
}

pub(crate) fn jelly_pit() -> Vec3 {
    floor_spot(JELLY_PIT)
}

pub(crate) fn gate_tyre() -> Vec3 {
    floor_spot(GATE_TYRE)
}

/// Where the galosh lands for the stalker and Kirill to climb down.
pub(crate) fn landing() -> Vec2 {
    floor_spot(LANDING).xz()
}

/// The garage's yaw in the world.
pub(crate) fn yaw() -> f32 {
    garage_pose().rotation.to_euler(EulerRot::YXZ).0
}

/// The cobweb's threads: from the canister pile's top front edge (1 m up,
/// 0.75 m out toward the full empty) fanning up and out to the eave, so they
/// hang over the spot in front of the pile, where whoever steps back from
/// the empty walks into them.
pub(crate) fn cobweb_threads() -> Vec<(Vec3, Vec3)> {
    let foot = canisters();
    let out = (full_empty() - foot).xz().normalize_or(Vec2::X);
    let (out, side) = (out.extend(0.0).xzy(), out.perp().extend(0.0).xzy());
    [
        (-0.35, 0.0),
        (-0.1, 0.15),
        (0.2, -0.1),
        (0.4, 0.2),
        (0.05, 0.3),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (along, lean))| {
        let low = foot + out * 0.75 + side * along + Vec3::Y;
        let high = foot + out * (1.2 + lean) + side * along * 1.6;
        (low, high + Vec3::Y * (EAVE - 0.2 * i as f32))
    })
    .collect()
}
