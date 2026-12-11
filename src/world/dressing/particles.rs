//! Small ambient effects, with no collider or persistent item id.
use bevy::asset::RenderAssetUsages;
use bevy::camera::{primitives::Aabb, visibility::NoAutoAabb};
use bevy::light::NotShadowCaster;
use bevy::mesh::PrimitiveTopology;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use crate::world::{Swarm, Wind};

use super::{Reach, kit, tile_of};

#[rustfmt::skip]
mod rows;
#[cfg(test)]
pub(super) use rows::DIGEST;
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

/// Static parameters in standard attributes: position = (scatter x, phase,
/// scatter z), UV = signed corner offsets in metres. The vertex shader
/// reconstructs the lit quad from these; no mesh writes after creation.
fn leaf_mesh() -> Mesh {
    let mut positions = Vec::with_capacity(VERTICES);
    let mut corners = Vec::with_capacity(VERTICES);
    for i in 0..LEAVES {
        let n = i as f32;
        let scatter = Vec2::from_angle(n * 2.4) * (0.35 + (i % 4) as f32 * 0.4);
        let width = 0.065;
        let height = 0.1 + (i % 3) as f32 * 0.02;
        for corner in [
            [-width, -height],
            [width, -height],
            [width, height],
            [-width, -height],
            [width, height],
            [-width, height],
        ] {
            positions.push([scatter.x, n / LEAVES as f32, scatter.y]);
            corners.push(corner);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; VERTICES])
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, corners)
}

pub(super) type LeafMaterial = ExtendedMaterial<StandardMaterial, LeafWind>;

#[derive(Asset, AsBindGroup, Reflect, Clone, Debug)]
pub(super) struct LeafWind {
    // Current and previous running time and velocity, as in PlantWind.
    #[storage(100, read_only)]
    wind: Handle<ShaderBuffer>,
}

impl MaterialExtension for LeafWind {
    fn vertex_shader() -> ShaderRef {
        crate::assets::LEAF_FALL_SHADER.into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        crate::assets::LEAF_FALL_SHADER.into()
    }

    fn enable_shadows() -> bool {
        false
    }
}

#[derive(Resource)]
#[cfg_attr(test, derive(Default))]
pub(super) struct LeafKit {
    mesh: Handle<Mesh>,
    material: Handle<LeafMaterial>,
    wind: Handle<ShaderBuffer>,
}

pub(super) fn prepare_leaves(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<LeafMaterial>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let wind = buffers.add(ShaderBuffer::from(vec![Vec4::ZERO; 2]));
    commands.insert_resource(LeafKit {
        mesh: meshes.add(leaf_mesh()),
        material: materials.add(LeafMaterial {
            base: StandardMaterial {
                base_color: Color::srgb(0.65, 0.39, 0.13),
                perceptual_roughness: 0.9,
                double_sided: true,
                cull_mode: None,
                ..default()
            },
            extension: LeafWind { wind: wind.clone() },
        }),
        wind,
    });
}

/// Like gt_atmos's bend_wind, runs even while paused to settle motion vectors.
/// Wind itself advances only while Running. The fixed-size buffer is
/// overwritten in place; neither the mesh nor material is mutated.
pub(super) fn flutter_leaves(
    leaves: Res<LeafKit>,
    wind: Res<Wind>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let velocity = wind.velocity.clamp_length_max(3.0);
    let now = Vec4::new(velocity.x, velocity.y, wind.seconds, 0.0);
    if let Some(mut buffer) = buffers.get_mut(&leaves.wind)
        && let Some(values) = buffer.cast_slice_mut::<Vec4>()
    {
        let before = if leaves.is_added() { now } else { values[0] };
        values.copy_from_slice(&[now, before]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaf_mesh_contains_fixed_parameters_and_conservative_bounds() {
        use bevy::mesh::VertexAttributeValues;
        let mesh = leaf_mesh();
        assert_eq!(mesh.asset_usage, RenderAssetUsages::RENDER_WORLD);
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("scatter and phase");
        };
        let Some(VertexAttributeValues::Float32x2(corners)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("corner offsets");
        };
        assert_eq!(positions.len(), VERTICES);
        assert_eq!(corners.len(), VERTICES);
        for (i, (position, corner)) in positions
            .chunks_exact(6)
            .zip(corners.chunks_exact(6))
            .enumerate()
        {
            assert!(position.iter().all(|p| *p == position[0]));
            let [x, phase, z] = position[0];
            assert_eq!(phase, i as f32 / LEAVES as f32);
            // Worst case: 3 m/s clamped wind at 0.35 s drift and
            // arbitrary orientation of the largest corner.
            let radius = Vec2::from_array(corner[0]).length();
            assert!(Vec2::new(x, z).length() + 1.05 + radius < 3.0);
            assert!(0.3 - radius >= 0.0 && 3.1 + radius < 3.5);
        }
    }

    #[test]
    fn wind_updates_only_the_shared_buffer_and_settles_when_paused() {
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<LeafMaterial>>()
            .init_resource::<Assets<ShaderBuffer>>()
            .insert_resource(Wind::default())
            .add_systems(Startup, prepare_leaves)
            .add_systems(Update, flutter_leaves);
        app.update();
        let kit = app.world().resource::<LeafKit>();
        let mesh = kit.mesh.clone();
        let material = kit.material.clone();
        let buffer = kit.wind.clone();
        let read = |app: &App| {
            let buffers = app.world().resource::<Assets<ShaderBuffer>>();
            let values = buffers
                .get(&buffer)
                .expect("buffer")
                .cast_slice::<Vec4>()
                .expect("wind");
            [values[0], values[1]]
        };
        let first = read(&app);
        assert_eq!(first[0], first[1]);
        *app.world_mut().resource_mut::<Wind>() = Wind {
            velocity: Vec2::X * 9.0,
            seconds: 1.5,
            ..default()
        };
        app.update();
        assert_eq!(read(&app), [Vec4::new(3.0, 0.0, 1.5, 0.0), first[0]]);
        // During pause blow_wind does not run: the source Wind is unchanged.
        app.update();
        let frozen = read(&app);
        assert_eq!(frozen[0], frozen[1]);
        app.update();
        assert_eq!(read(&app), frozen);
        assert_eq!(app.world().resource::<LeafKit>().mesh, mesh);
        assert_eq!(app.world().resource::<LeafKit>().material, material);
    }
}
