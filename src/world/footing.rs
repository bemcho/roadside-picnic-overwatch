//! What the stalker's feet land on, for their footsteps: the ground the
//! terrain shader paints under them (`Terrain::footing_at`), or the solid
//! they stand on, by its [`Underfoot`] tag.

use bevy::prelude::*;

use super::Terrain;
use super::collision::{Collider, PILLARS};

/// A kind of ground with its own footstep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Footing {
    /// Grass and weeds.
    Weeds,
    /// Bare earth, dirt tracks, ash.
    Earth,
    /// Wet ground, marsh and shallow water.
    Mud,
    /// Crushed stone: the railway's ballast, the quarry's floor.
    Gravel,
    /// Asphalt, paving and concrete, and any solid without its own tag.
    Asphalt,
    /// Rock: steep banks and pit walls, boulders.
    Rock,
    /// The marsh's loose stones, from one to the next.
    SteppingStones,
    /// Vehicles, wagons and wrecks.
    Metal,
}

impl Footing {
    pub const ALL: [Self; 8] = [
        Self::Weeds,
        Self::Earth,
        Self::Mud,
        Self::Gravel,
        Self::Asphalt,
        Self::Rock,
        Self::SteppingStones,
        Self::Metal,
    ];
}

/// What a solid is underfoot; one without this sounds like concrete.
#[derive(Component, Clone, Copy, Debug)]
pub struct Underfoot(pub Footing);

/// How far above the rendered ground feet must be to stand on a solid.
const RAISED: f32 = 0.08;
/// The footprint searched for that solid.
const FOOT_RADIUS: f32 = 0.35;

/// What feet at `feet` land on: the solid they stand on, else the ground.
pub fn footing_under<'a>(
    terrain: &Terrain,
    feet: Vec3,
    solids: impl IntoIterator<Item = (&'a Collider, &'a GlobalTransform, Option<&'a Underfoot>)>,
) -> Footing {
    contact_under(terrain, feet, solids).0
}

/// The shared footing query also distinguishes a raised support from the
/// terrain, so underlying water or bog does not slow someone on a wagon.
pub(crate) fn contact_under<'a>(
    terrain: &Terrain,
    feet: Vec3,
    solids: impl IntoIterator<Item = (&'a Collider, &'a GlobalTransform, Option<&'a Underfoot>)>,
) -> (Footing, bool) {
    let ground = terrain.mesh_height_at(feet.xz());
    let tagged = solids
        .into_iter()
        .flat_map(|(collider, pose, tag)| collider.posed(pose).map(move |pillar| (pillar, tag)));
    if feet.y > ground + RAISED
        && let Some((top, tag)) = PILLARS.support(feet.xz(), feet.y, FOOT_RADIUS, tagged)
        && top > ground + RAISED
        && feet.y - top <= super::collision::STEP_HEIGHT
    {
        return (tag.map_or(Footing::Asphalt, |tag| tag.0), true);
    }
    (terrain.footing_at(feet.xz()), false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::collision::Pillar;

    const BLOCK: [Pillar; 1] = [Pillar {
        x: 0.0,
        z: 0.0,
        radius: 1.0,
        bottom: 0.0,
        top: 1.0,
    }];

    #[test]
    fn the_ground_has_every_kind_of_footing_the_terrain_paints() {
        let terrain = Terrain::new();
        let mut kinds = Vec::new();
        for z in (-1700..1700).step_by(9) {
            for x in (-1700..1700).step_by(9) {
                let footing = terrain.footing_at(Vec2::new(x as f32, z as f32));
                if !kinds.contains(&footing) {
                    kinds.push(footing);
                }
            }
        }
        for wanted in [
            Footing::Weeds,
            Footing::Earth,
            Footing::Mud,
            Footing::Gravel,
            Footing::Asphalt,
            Footing::Rock,
        ] {
            assert!(kinds.contains(&wanted), "no {wanted:?} in {kinds:?}");
        }
    }

    #[test]
    fn feet_on_a_solid_hear_its_tag_and_on_the_ground_the_terrain() {
        let terrain = Terrain::new();
        let at = Vec2::new(-600.0, 300.0);
        let ground = terrain.mesh_height_at(at);
        let pose = GlobalTransform::from_xyz(at.x, ground, at.y);
        let collider = Collider(&BLOCK);
        let metal = Underfoot(Footing::Metal);
        let on_top = at.extend(ground + 1.0).xzy();
        let solids = [(&collider, &pose, Some(&metal))];
        assert_eq!(footing_under(&terrain, on_top, solids), Footing::Metal);
        let untagged = [(&collider, &pose, None)];
        assert_eq!(footing_under(&terrain, on_top, untagged), Footing::Asphalt);
        let beside = at + Vec2::X * 3.0;
        let feet = beside.extend(terrain.mesh_height_at(beside)).xzy();
        assert_eq!(
            footing_under(&terrain, feet, solids),
            terrain.footing_at(beside)
        );
    }
}
