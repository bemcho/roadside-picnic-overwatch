//! The stalkers' stashes: hollow stumps in the Zone's woods (drawn with the
//! dressing, `world::dressing`) with a heap of nuts and a flask inside. The
//! loot is a `Collectible` of `Hoard::Stash`, taken on foot like an
//! artifact and kept in the save as `claimed stash N`, where N is its row
//! in the append-only table `stash/rows.rs` (baked with the dressing).

#[rustfmt::skip]
mod rows;

use bevy::gltf::GltfMaterial;
use bevy::pbr::gltf::standard_material_from_gltf_material;
use bevy::prelude::*;

use crate::assets::{self, zone::ZoneProp};
use crate::world::{Terrain, detail_range};

use super::ZoneRoot;
use super::collect::{Collectible, Hoard};
use super::nuts::NutLook;
pub(crate) use rows::STASHES;

/// One stash: DressingLab's anchor key, where its stump stands, its turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stash {
    pub key: &'static str,
    pub at: Vec2,
    pub yaw: f32,
}

impl Stash {
    pub(crate) const fn new(key: &'static str, x: f32, z: f32, yaw: f32) -> Self {
        Self {
            key,
            at: Vec2::new(x, z),
            yaw,
        }
    }

    /// Where its loot lies: at the stump's foot, in front of its hollow,
    /// within reach of a stalker standing by the stump.
    pub(crate) fn loot_at(self) -> Vec2 {
        self.at + Vec2::from_angle(-self.yaw).rotate(Vec2::Y) * LOOT_OFFSET
    }
}

/// The loot's distance from the stump's middle, in meters.
const LOOT_OFFSET: f32 = 0.7;
/// Nuts in a stash's heap.
pub(super) const NUTS: u8 = 5;
/// Its loot shows within this many meters past the tactical reach.
const LOOT_RANGE: (f32, f32) = (25.0, 8.0);

/// Lays every stash's loot; `hide_claimed` hides what a save says was taken.
pub(super) fn spawn_stashes(
    mut commands: Commands,
    roots: Query<Entity, With<ZoneRoot>>,
    terrain: Res<Terrain>,
    server: Res<AssetServer>,
    nut: Res<NutLook>,
    sources: Res<Assets<GltfMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    // The flask: the lead canister, until a flask is modelled.
    let model = ZoneProp::LeadCanister.model();
    let (flask, paint) = assets::load_single_primitive(&server, model.near);
    let Some(paint) = sources.get(&paint) else {
        error!("stash loot: {} failed to load", model.near);
        return;
    };
    let paint = materials.add(standard_material_from_gltf_material(paint));
    let range = detail_range(LOOT_RANGE.0, LOOT_RANGE.1);
    for (id, stash) in STASHES.iter().enumerate() {
        let id = u16::try_from(id).expect("the table holds under 65 536 rows");
        let at = stash.loot_at();
        let ground = terrain.mesh_height_at(at);
        commands
            .spawn((
                Name::new("stash loot"),
                Collectible {
                    hoard: Hoard::Stash,
                    id,
                },
                Transform::from_xyz(at.x, ground, at.y)
                    .with_rotation(Quat::from_rotation_y(stash.yaw)),
                Visibility::default(),
                ChildOf(root),
            ))
            .with_children(|loot| {
                loot.spawn((
                    Mesh3d(flask.clone()),
                    MeshMaterial3d(paint.clone()),
                    Transform::from_xyz(0.12, 0.0, 0.0).with_scale(Vec3::splat(model.scale)),
                    range.clone(),
                ));
                for index in 0..NUTS {
                    let turn = index as f32 * 2.4;
                    let (mesh, steel) = nut.heap();
                    loot.spawn((
                        Mesh3d(mesh),
                        MeshMaterial3d(steel),
                        Transform::from_translation(
                            Vec3::new(-0.1, 0.02, 0.0)
                                + Quat::from_rotation_y(turn) * Vec3::X * 0.05,
                        )
                        .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                        range.clone(),
                    ));
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loot_lies_at_the_stumps_foot() {
        let stash = Stash::new("stash:0:0", 10.0, -4.0, 1.2);
        let offset = stash.loot_at() - stash.at;
        assert!((offset.length() - LOOT_OFFSET).abs() < 1e-5);
        assert!(STASHES.iter().all(|stash| crate::world::in_zone(stash.at)));
        let mut keys: Vec<&str> = STASHES.iter().map(|stash| stash.key).collect();
        keys.dedup();
        assert_eq!(keys.len(), STASHES.len(), "one row per anchor");
    }
}
