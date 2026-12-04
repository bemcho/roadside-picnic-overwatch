//! Collision geometry for the isolated experiment. A floor tile uses the very
//! mesh that is drawn. Pillars follow the source entity and pillar index.
use std::collections::{HashMap, HashSet};

use avian3d::prelude::{
    Collider as PhysicsCollider, CollisionLayers, LinearVelocity, PhysicsSystems, Position,
    RigidBody,
};
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;

use crate::player::STANDING;
use crate::world::{
    Collider as GameCollider, Footing, Pillar, TERRAIN_HALF_SIZE, Terrain, support_height,
};

#[derive(Component)]
pub(super) struct GroundAnchor;
#[derive(Component)]
pub(super) struct MovingSolid;

#[derive(Resource)]
struct FloorTiles {
    material: Handle<StandardMaterial>,
    tiles: HashMap<IVec2, Entity>,
}

#[derive(Resource, Default)]
struct SolidMirrors(HashMap<(Entity, usize), Mirror>);

struct Mirror {
    entity: Entity,
    pillar: Pillar,
    velocity: Vec3,
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct MirrorSolids;

pub(super) fn install(app: &mut App) {
    app.init_resource::<SolidMirrors>().add_systems(
        FixedPostUpdate,
        (update_floor, mirror_solids)
            .chain()
            .in_set(MirrorSolids)
            .before(PhysicsSystems::Prepare),
    );
}

pub(super) fn setup_ground(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    terrain: &Terrain,
    center: Vec2,
) {
    let material = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.95,
        ..default()
    });
    let mut floor = FloorTiles {
        material,
        tiles: HashMap::new(),
    };
    let mut needed = HashSet::new();
    gather_tiles(&mut needed, center, center);
    floor.sync(commands, meshes, terrain, &needed);
    commands.insert_resource(floor);
}

fn tile_at(point: Vec2) -> IVec2 {
    (point / Terrain::EXPERIMENT_TILE_SIZE).floor().as_ivec2()
}

fn gather_tiles(needed: &mut HashSet<IVec2>, from: Vec2, to: Vec2) {
    // One pad tile covers the outer limbs and keeps contacts away from the boundary.
    let low = tile_at(from.min(to)) - IVec2::ONE;
    let high = tile_at(from.max(to)) + IVec2::ONE;
    for z in low.y..=high.y {
        for x in low.x..=high.x {
            needed.insert(IVec2::new(x, z));
        }
    }
}

fn vertices_for_color(mesh: &Mesh) -> impl Iterator<Item = Vec2> + '_ {
    mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        .and_then(|v| v.as_float3())
        .expect("terrain builds float3 positions")
        .iter()
        .map(|pos| Vec2::new(pos[0], pos[2]))
}

fn footing_color(footing: Footing) -> [f32; 4] {
    let color = match footing {
        Footing::Mud => Color::srgb(0.25, 0.17, 0.10),
        Footing::Weeds => Color::srgb(0.39, 0.41, 0.27),
        Footing::Earth => Color::srgb(0.50, 0.38, 0.23),
        Footing::Rock | Footing::Gravel | Footing::SteppingStones => Color::srgb(0.40, 0.40, 0.36),
        Footing::Asphalt | Footing::Metal => Color::srgb(0.28, 0.29, 0.29),
    }
    .to_linear();
    [color.red, color.green, color.blue, color.alpha]
}

impl FloorTiles {
    fn sync(
        &mut self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        terrain: &Terrain,
        needed: &HashSet<IVec2>,
    ) {
        self.tiles.retain(|tile, entity| {
            if needed.contains(tile) {
                return true;
            }
            commands.entity(*entity).despawn();
            false
        });
        for &tile in needed {
            self.tiles.entry(tile).or_insert_with(|| {
                let mut mesh = terrain.experiment_ground_mesh(tile);
                let vertices = mesh
                    .attribute(Mesh::ATTRIBUTE_POSITION)
                    .and_then(|v| v.as_float3())
                    .expect("terrain builds a float3 position attribute")
                    .iter()
                    .copied()
                    .map(Vec3::from_array)
                    .collect();
                let ids: Vec<_> = mesh
                    .indices()
                    .expect("terrain builds indexed triangles")
                    .iter()
                    .collect();
                let faces = ids
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|t| [t[0] as u32, t[1] as u32, t[2] as u32])
                    .collect();
                // The game's custom shader interprets its vertex colors as
                // blend weights. The sandbox uses StandardMaterial, so replace
                // them with a readable local footing preview (visual only).
                let colors: Vec<[f32; 4]> = vertices_for_color(&mesh)
                    .map(|at| footing_color(terrain.footing_at(at)))
                    .collect();
                mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
                commands
                    .spawn((
                        RigidBody::Static,
                        environment_layers(),
                        PhysicsCollider::trimesh(vertices, faces),
                        Mesh3d(meshes.add(mesh)),
                        MeshMaterial3d(self.material.clone()),
                    ))
                    .id()
            });
        }
    }
}

fn update_floor(
    mut commands: Commands,
    terrain: Res<Terrain>,
    mut floor: ResMut<FloorTiles>,
    mut meshes: ResMut<Assets<Mesh>>,
    time: Res<Time<Fixed>>,
    roots: Query<&Transform, With<GroundAnchor>>,
    dynamics: Query<(&Position, &LinearVelocity, &RigidBody)>,
) {
    let mut needed = HashSet::new();
    for root in &roots {
        gather_tiles(&mut needed, root.translation.xz(), root.translation.xz());
    }
    for (pos, speed, body) in &dynamics {
        if *body == RigidBody::Dynamic {
            gather_tiles(
                &mut needed,
                pos.0.xz(),
                (pos.0 + speed.0 * time.timestep().as_secs_f32()).xz(),
            );
        }
    }
    floor.sync(&mut commands, &mut meshes, &terrain, &needed);
}

// Keep the environment from solving thousands of overlapping pillars against
// each other; only the ragdoll's individual segment layers need these shapes.
fn environment_layers() -> CollisionLayers {
    CollisionLayers::from_bits(1, !1)
}

fn near_swept_actor(pillar: Pillar, from: Vec2, to: Vec2) -> bool {
    // Generous pad covers the full standing silhouette, limbs, solver margin
    // and next-step fixture motion (8 m/s). The predicted dynamic sweep grows
    // with actual speed rather than assuming a fixed maximum body velocity.
    let nearest = pillar.xz().clamp(from.min(to), from.max(to));
    nearest.distance_squared(pillar.xz()) <= (pillar.radius + 2.5).powi(2)
}

fn center(pillar: Pillar) -> Vec3 {
    Vec3::new(pillar.x, (pillar.bottom + pillar.top) * 0.5, pillar.z)
}

type SolidSources<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static GameCollider,
        &'static Transform,
        &'static GlobalTransform,
        Option<&'static ChildOf>,
        Has<MovingSolid>,
    ),
>;

fn mirror_solids(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    roots: Query<&Transform, With<GroundAnchor>>,
    dynamics: Query<(&Position, &LinearVelocity, &RigidBody)>,
    sources: SolidSources,
    mut mirrors: ResMut<SolidMirrors>,
) {
    let dt = time.timestep().as_secs_f32();
    let swept: Vec<_> = roots
        .iter()
        .map(|t| {
            let at = t.translation.xz();
            (at, at)
        })
        .chain(
            dynamics
                .iter()
                .filter(|(_, _, body)| **body == RigidBody::Dynamic)
                .map(|(pos, speed, _)| (pos.0.xz(), (pos.0 + speed.0 * dt).xz())),
        )
        .collect();
    let mut live = HashSet::new();
    for (source, collider, local, global, parent, moving) in &sources {
        // Fixture movers are roots, so use this fixed tick's pose before propagation.
        let pose = if parent.is_none() {
            GlobalTransform::from(*local)
        } else {
            *global
        };
        for (index, pillar) in collider.posed(&pose).enumerate() {
            if pillar.top <= pillar.bottom
                || pillar.radius <= 0.
                || !swept
                    .iter()
                    .any(|&(from, to)| near_swept_actor(pillar, from, to))
            {
                continue;
            }
            let key = (source, index);
            live.insert(key);
            let shape = || PhysicsCollider::cylinder(pillar.radius, pillar.top - pillar.bottom);
            let mode = if moving {
                RigidBody::Kinematic
            } else {
                RigidBody::Static
            };
            if let Some(old) = mirrors.0.get_mut(&key) {
                let mut proxy = commands.entity(old.entity);
                let previous = center(old.pillar);
                let current = center(pillar);
                if moving && (current != previous || old.velocity != Vec3::ZERO) {
                    // Advance from the old pose to the new one during this solver step.
                    old.velocity = (current - previous) / dt;
                    proxy.insert((mode, Position(previous), LinearVelocity(old.velocity)));
                } else if current != previous {
                    proxy.insert((mode, Position(current), LinearVelocity::ZERO));
                }
                if old.pillar.radius != pillar.radius
                    || (old.pillar.top - old.pillar.bottom - (pillar.top - pillar.bottom)).abs()
                        > 0.0001
                {
                    proxy.insert(shape());
                }
                old.pillar = pillar;
            } else {
                let entity = commands
                    .spawn((
                        mode,
                        environment_layers(),
                        shape(),
                        Transform::from_translation(center(pillar)),
                    ))
                    .id();
                mirrors.0.insert(
                    key,
                    Mirror {
                        entity,
                        pillar,
                        velocity: Vec3::ZERO,
                    },
                );
            }
        }
    }
    mirrors.0.retain(|key, old| {
        if live.contains(key) {
            return true;
        }
        commands.entity(old.entity).despawn();
        false
    });
}

/// Discard moving-source history on a teleport; never turn a replay reset
/// into an enormous kinematic velocity on the next fixed tick.
pub(super) fn forget_source(world: &mut World, source: Entity) {
    forget_mirrors(world, |(entity, _)| entity == source);
}

fn forget_mirrors(world: &mut World, remove: impl Fn((Entity, usize)) -> bool) {
    let Some(mut mirrors) = world.get_resource_mut::<SolidMirrors>() else {
        return;
    };
    let gone: Vec<_> = mirrors
        .0
        .extract_if(|key, _| remove(*key))
        .map(|(_, mirror)| mirror.entity)
        .collect();
    for entity in gone {
        world.despawn(entity);
    }
}

/// Keep only the controlled local floor after teardown. Reconcile immediately
/// even when paused, rather than retaining tiles around the last fallen pose.
pub(super) fn reset_region(world: &mut World) {
    forget_mirrors(world, |_| true);
    if world.contains_resource::<FloorTiles>()
        && let Err(error) = world.run_system_once(update_floor)
    {
        error!("Experimental floor reset failed: {error}");
    }
}

pub(super) fn teardown(world: &mut World) {
    forget_mirrors(world, |_| true);
    if let Some(mut floor) = world.remove_resource::<FloorTiles>() {
        for (_, entity) in floor.tiles.drain() {
            world.despawn(entity);
        }
    }
}

/// Choose support under the resting pelvis; the whole standing cylinder must
/// fit in place through the rise. A roof above the pelvis is never a floor.
pub(super) fn clear_standing<'a>(
    terrain: &Terrain,
    rest: Vec3,
    solids: impl IntoIterator<Item = (&'a GameCollider, &'a GlobalTransform)>,
) -> Option<Vec3> {
    let at = rest.xz();
    if !rest.is_finite() || at.abs().max_element() > TERRAIN_HALF_SIZE {
        return None;
    }
    let solids: Vec<_> = solids.into_iter().collect();
    let ground = terrain.mesh_height_at(at);
    let floor = support_height(
        at,
        rest.y - crate::world::STEP_HEIGHT,
        STANDING.radius,
        solids.iter().copied(),
    )
    .unwrap_or(ground)
    .max(ground);
    if !(-0.15..=1.1).contains(&(rest.y - floor)) {
        return None;
    }
    if floor <= ground + 0.08
        && (terrain.water_depth_at(at.x, at.y) > 1.05
            || terrain.mesh_patch(at - 0.1, at + 0.1).grade_at(at) > 1.)
    {
        return None;
    }
    let blocked = solids.into_iter().any(|(solid, pose)| {
        solid.posed(pose).any(|p| {
            p.xz().distance_squared(at) < (STANDING.radius + p.radius).powi(2)
                && p.top > floor + 0.015
                && p.bottom < floor + STANDING.height
        })
    });
    (!blocked).then_some(Vec3::new(at.x, floor, at.y))
}

#[cfg(test)]
#[path = "ground_tests.rs"]
mod tests;
