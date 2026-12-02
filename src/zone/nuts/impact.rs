use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::world::{Collider, Terrain};

use super::ZoneRoot;

const PER_BALD: usize = 24;
const TOTAL: usize = 60;
const RADIUS: f32 = 0.62;
const BURST_SECONDS: f32 = 0.55;

#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct Impact {
    pub id: u64,
    pub bald: u16,
    pub at: Vec2,
}

#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub(crate) struct BaldImpacts(Vec<Impact>);

impl BaldImpacts {
    pub(crate) fn records(&self) -> &[Impact] {
        &self.0
    }

    pub(crate) fn insert(&mut self, mark: Impact) {
        if !mark.at.is_finite() || mark.id == u64::MAX || self.0.iter().any(|m| m.id == mark.id) {
            return;
        }
        self.0.push(mark);
        self.0.sort_by_key(|m| m.id);
        let same = |m: &Impact| m.bald == mark.bald;
        if self.0.iter().filter(|m| same(m)).count() > PER_BALD
            && let Some(oldest) = self.0.iter().position(same)
        {
            self.0.remove(oldest);
        }
        if self.0.len() > TOTAL {
            self.0.remove(0);
        }
    }

    fn record(&mut self, bald: u16, at: Vec2) -> u64 {
        let id = self.0.last().map_or(0, |mark| mark.id + 1);
        self.insert(Impact { id, bald, at });
        id
    }
}

#[derive(Message, Clone, Copy)]
pub(in crate::zone) struct BaldHit {
    pub bald: u16,
    pub at: Vec2,
}

#[derive(Resource)]
pub(in crate::zone) struct ImpactLook {
    rim: Handle<Mesh>,
    clod: Handle<Mesh>,
    mud: Handle<StandardMaterial>,
}

impl ImpactLook {
    pub(super) fn new(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) -> Self {
        Self {
            rim: meshes.add(rim()),
            clod: meshes.add(
                Sphere::new(1.0)
                    .mesh()
                    .ico(0)
                    .expect("an icosahedral mud clod"),
            ),
            mud: materials.add(StandardMaterial {
                base_color: Color::srgb(0.39, 0.31, 0.23),
                perceptual_roughness: 0.69,
                ..default()
            }),
        }
    }
}

/// Uneven, raised mud around a darker basin; the last ring feathers down
/// to the ground. All impacts reuse this mesh and rotate it independently.
fn rim() -> Mesh {
    const SIDES: u32 = 16;
    let mut positions = vec![[0.0, 0.012, 0.0]];
    let mut colors = vec![[0.32, 0.28, 0.24, 1.0]];
    let mut indices = Vec::new();
    for (ring, (radius, lift, tone)) in [
        (0.25, 0.016, 0.38),
        (0.37, 0.14, 0.95),
        (RADIUS, 0.004, 0.68),
    ]
    .into_iter()
    .enumerate()
    {
        for i in 0..SIDES {
            let angle = TAU * i as f32 / SIDES as f32;
            let wobble = 1.0 + 0.15 * (angle * 5.0 + 0.7).sin();
            let spoke = Vec2::from_angle(angle) * radius * wobble;
            let ridge = 0.76 + 0.24 * (angle * 3.0).cos();
            positions.push([spoke.x, lift * ridge, spoke.y]);
            colors.push([tone * ridge, tone * 0.94, tone * 0.85, 1.0]);
            let u = 1 + ring as u32 * SIDES + i;
            let v = 1 + ring as u32 * SIDES + (i + 1) % SIDES;
            if ring == 0 {
                indices.extend([0, v, u]);
            } else {
                indices.extend([u - SIDES, v - SIDES, u, v - SIDES, v, u]);
            }
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh.compute_smooth_normals();
    mesh
}

type Solids<'w, 's> = Query<'w, 's, (&'static Collider, &'static GlobalTransform)>;

fn clear_ground(terrain: &Terrain, at: Vec2, solids: &Solids) -> Option<Vec2> {
    std::iter::once(at)
        .chain((0..8).map(|i| at + Vec2::from_angle(TAU * i as f32 / 8.0) * 0.85))
        .find(|&point| {
            let ground = terrain.mesh_height_at(point);
            solids.iter().all(|(collider, pose)| {
                collider.posed(pose).all(|p| {
                    p.bottom > ground + 0.18
                        || p.top < ground
                        || point.distance_squared(p.xz()) >= (p.radius + RADIUS * 1.15).powi(2)
                })
            })
        })
}

fn on_ground(terrain: &Terrain, at: Vec2) -> Vec3 {
    at.extend(terrain.mesh_height_at(at)).xzy()
}

fn mud_pose(terrain: &Terrain, mark: Impact) -> Transform {
    let height = |side| terrain.mesh_height_at(mark.at + side);
    let x = height(Vec2::X * 0.5) - height(Vec2::NEG_X * 0.5);
    let z = height(Vec2::Y * 0.5) - height(Vec2::NEG_Y * 0.5);
    let normal = Vec3::new(-x, 1.0, -z).normalize();
    Transform::from_translation(on_ground(terrain, mark.at) + Vec3::Y * 0.018).with_rotation(
        Quat::from_rotation_arc(Vec3::Y, normal)
            * Quat::from_rotation_y((mark.id % 37) as f32 * 0.71),
    )
}

#[derive(Component)]
pub(in crate::zone) struct MudClod {
    born: f32,
    origin: Vec3,
    velocity: Vec3,
}

pub(in crate::zone) fn show_impacts(
    mut commands: Commands,
    (time, terrain, look): (Res<Time>, Res<Terrain>, Res<ImpactLook>),
    mut hits: MessageReader<BaldHit>,
    mut log: ResMut<BaldImpacts>,
    roots: Query<Entity, With<ZoneRoot>>,
    marks: Query<(Entity, &Impact)>,
    solids: Solids,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    for &BaldHit { bald, at } in hits.read() {
        let Some(at) = clear_ground(&terrain, at, &solids) else {
            continue;
        };
        let id = log.record(bald, at);
        let origin = on_ground(&terrain, at) + Vec3::Y * 0.075;
        for i in 0..5 {
            let angle = (i as f32 + id as f32 * 0.37) * TAU / 5.0;
            let speed = 0.9 + (i % 3) as f32 * 0.32;
            commands.spawn((
                MudClod {
                    born: time.elapsed_secs(),
                    origin,
                    velocity: (Vec2::from_angle(angle) * speed)
                        .extend(1.6 + 0.24 * i as f32)
                        .xzy(),
                },
                Mesh3d(look.clod.clone()),
                MeshMaterial3d(look.mud.clone()),
                Transform::from_translation(origin)
                    .with_scale(Vec3::new(0.070, 0.045, 0.053) * (1.0 - 0.09 * i as f32)),
                NotShadowCaster,
                ChildOf(root),
            ));
        }
    }
    if !log.is_changed() {
        return;
    }
    for (entity, mark) in &marks {
        if !log.records().contains(mark) {
            commands.entity(entity).despawn();
        }
    }
    for &mark in log.records() {
        if !marks.iter().any(|(_, shown)| *shown == mark) {
            commands.spawn((
                mark,
                Mesh3d(look.rim.clone()),
                MeshMaterial3d(look.mud.clone()),
                mud_pose(&terrain, mark),
                ChildOf(root),
            ));
        }
    }
}

pub(in crate::zone) fn fly_mud(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut clods: Query<(Entity, &MudClod, &mut Transform)>,
) {
    for (entity, clod, mut pose) in &mut clods {
        let age = time.elapsed_secs() - clod.born;
        let at = clod.origin + clod.velocity * age - Vec3::Y * (4.905 * age * age);
        if age >= BURST_SECONDS || at.y < terrain.mesh_height_at(at.xz()) {
            commands.entity(entity).despawn();
        } else {
            pose.translation = at;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bald_impacts_keep_the_newest_at_both_caps() {
        let mut log = BaldImpacts::default();
        for i in 0..30 {
            log.record(0, Vec2::splat(i as f32));
        }
        assert_eq!(log.records().len(), 24);
        assert_eq!(log.records()[0].id, 6);
        for i in 1..=4 {
            for n in 0..14 {
                log.record(i, Vec2::splat(n as f32));
            }
        }
        assert_eq!(log.records().len(), 60);
        assert_eq!(log.records()[0].id, 26);
        assert_eq!(log.records().last().unwrap().id, 85);
    }
}
