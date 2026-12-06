//! Small ambient effects, with no collider or persistent item id.
use bevy::asset::RenderAssetUsages;
use bevy::camera::{primitives::Aabb, visibility::NoAutoAabb};
use bevy::light::NotShadowCaster;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;

use crate::world::{Swarm, weather::Wind};

use super::{Reach, kit, tile_of};

#[rustfmt::skip]
mod rows;
pub(super) use rows::{PARTICLES, SOURCE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Leaves,
    Flies,
}

impl Kind {
    pub(super) fn from_item(name: &str) -> Option<Self> {
        match name {
            "suspended_leaves" => Some(Self::Leaves),
            "insect_swarm" => Some(Self::Flies),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ParticleRow {
    pub kind: Kind,
    pub at: Vec2,
}

impl ParticleRow {
    pub const fn new(kind: Kind, x: f32, z: f32) -> Self {
        Self {
            kind,
            at: Vec2::new(x, z),
        }
    }

    pub fn tile(self) -> IVec2 {
        tile_of(self.at)
    }

    pub fn draw(self, item: &mut EntityCommands, leaves: &LeafKit) {
        match self.kind {
            Kind::Flies => {
                item.insert((Name::new("dressing flies"), Swarm::FOREVER));
            }
            Kind::Leaves => {
                item.insert((
                    Name::new("falling leaves"),
                    LeafFall,
                    Mesh3d(leaves.mesh.clone()),
                    MeshMaterial3d(leaves.material.clone()),
                    kit::band(None, Reach::Small.ranges().1),
                    Aabb::from_min_max(Vec3::new(-3.0, 0.0, -3.0), Vec3::new(3.0, 3.5, 3.0)),
                    NoAutoAabb,
                    NotShadowCaster,
                ));
            }
        }
    }
}

const LEAVES: usize = 10;
const VERTICES: usize = LEAVES * 6;

/// Ten lit quads share a single mesh across all patches. Shrink a leaf at
/// either end of its fall so the loop never jumps between ground and sky.
fn leaf_geometry(wind: &Wind) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let mut positions = Vec::with_capacity(VERTICES);
    let mut normals = Vec::with_capacity(VERTICES);
    for i in 0..LEAVES {
        let n = i as f32;
        let phase = (wind.seconds * 0.26 + n / LEAVES as f32).fract();
        let scatter = Vec2::from_angle(n * 2.4) * (0.35 + (i % 4) as f32 * 0.4);
        let drift = wind.velocity.clamp_length_max(3.0) * (phase * 0.35);
        let at = scatter + drift;
        let center = Vec3::new(at.x, 3.1 - 2.8 * phase, at.y);
        let turn = Quat::from_euler(
            EulerRot::YXZ,
            n * 2.4 + wind.seconds * 0.9,
            (wind.seconds * 2.1 + n).sin() * 1.2,
            wind.seconds * 1.3 + n,
        );
        let size = (phase * 10.0).min((1.0 - phase) * 10.0).min(1.0);
        let width = turn * Vec3::X * (0.065 * size);
        let height = turn * Vec3::Y * ((0.1 + (i % 3) as f32 * 0.02) * size);
        for vertex in [
            center - width - height,
            center + width - height,
            center + width + height,
            center - width - height,
            center + width + height,
            center - width + height,
        ] {
            positions.push(vertex.to_array());
            normals.push((turn * Vec3::Z).to_array());
        }
    }
    (positions, normals)
}

#[derive(Component)]
pub(super) struct LeafFall;

#[derive(Resource)]
pub(super) struct LeafKit {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
}

pub(super) fn prepare_leaves(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let (positions, normals) = leaf_geometry(&Wind::default());
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    commands.insert_resource(LeafKit {
        mesh: meshes.add(mesh),
        material: materials.add(StandardMaterial {
            base_color: Color::srgb(0.65, 0.39, 0.13),
            perceptual_roughness: 0.9,
            double_sided: true,
            cull_mode: None,
            ..default()
        }),
    });
}

pub(super) fn flutter_leaves(
    leaves: Res<LeafKit>,
    wind: Res<Wind>,
    mut meshes: ResMut<Assets<Mesh>>,
    patches: Query<(), With<LeafFall>>,
) {
    if patches.is_empty() {
        return;
    }
    if let Some(mut mesh) = meshes.get_mut(&leaves.mesh) {
        let (positions, normals) = leaf_geometry(&wind);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_move_with_wind_inside_their_culling_bounds() {
        let calm = Wind {
            seconds: 1.0,
            ..default()
        };
        let moving = Wind {
            velocity: Vec2::X * 9.0,
            ..calm
        };
        let (still, _) = leaf_geometry(&calm);
        let (blown, normals) = leaf_geometry(&moving);
        assert_eq!(blown.len(), 60);
        assert_eq!(normals.len(), 60);
        assert!(blown[0][0] > still[0][0]);
        assert_ne!(
            blown,
            leaf_geometry(&Wind {
                seconds: 1.5,
                ..moving
            })
            .0
        );
        for [x, y, z] in blown {
            assert!(x.abs() < 3.0 && z.abs() < 3.0 && (0.0..3.5).contains(&y));
        }
    }
}
