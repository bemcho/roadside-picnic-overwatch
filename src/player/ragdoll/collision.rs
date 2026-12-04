//! Mirror only the terrain and solid pillars reachable by the player and
//! physical avatar segments. Gameplay entities retain collision ownership.
use std::collections::{HashMap, HashSet};

use avian3d::prelude::{
    Collider as PhysicsCollider, CollisionLayers, LinearVelocity, MaxLinearSpeed, Physics,
    PhysicsPlugins, PhysicsSystems, PhysicsTime, Position, RigidBody, SubstepCount,
};
use bevy::prelude::*;
use bevy::transform::{TransformSystems, helper::TransformHelper};

use crate::{
    launch::LaunchOptions,
    player::{
        Player,
        vehicle::{Patrol, Seat, Traffic},
    },
    states::{AppState, InGamePhase},
    world::{
        Collider as GameCollider, Helicopter, Pedestrian, Pillar, Recoverable, StreamAnchor,
        Terrain,
    },
};

// The source streamer keeps at least a 128 m tile on each side of an anchor.
// Even at the physical segment speed limit, the quarter-second lookahead
// and the 2.5 m limb/solver margin fit comfortably inside those tiles.
const SPEED_LIMIT: f32 = 60.;
const LOOKAHEAD: f32 = 0.25;
const SOLID_PAD: f32 = 2.5;

/// Attach to a physical ragdoll segment. The ordinary player already has a
/// stream anchor, but a displaced limb needs its own source collision tiles.
/// A9 should remove this component (or despawn the segment) on recovery.
#[derive(Component)]
#[require(
    StreamAnchor,
    MaxLinearSpeed = MaxLinearSpeed(SPEED_LIMIT),
    CollisionLayers = CollisionLayers::from_bits(2, 1)
)]
pub(crate) struct RagdollCollisionRegion;

/// The gameplay entity that owns a mirrored cylinder.
#[derive(Component)]
pub(crate) struct PhysicsProxySource(pub Entity);

#[derive(Resource, Default)]
struct LocalCollision {
    floors: HashMap<IVec2, Entity>,
    solids: HashMap<(Entity, usize), Mirror>,
    // One precomputed enclosing radius per immutable pillar slice, before
    // posing any of its potentially thousands of cylinders.
    extents: HashMap<(usize, usize), f32>,
}

struct Mirror {
    entity: Entity,
    pillar: Pillar,
    moving: bool,
    velocity: Vec3,
    sampled_at: f32,
}

#[derive(Resource, Default)]
struct CollisionTrace {
    enabled: bool,
    last: Option<f32>,
    moved: usize,
    removed: usize,
}

pub(super) fn install(app: &mut App) {
    let trace = app.world().resource::<LaunchOptions>().trace_avatar_proxies;
    app.add_plugins(PhysicsPlugins::new(FixedPostUpdate));
    app.world_mut().resource_mut::<Time<Physics>>().pause();
    app.insert_resource(Time::<Fixed>::from_hz(120.))
        .insert_resource(SubstepCount(6))
        .init_resource::<LocalCollision>()
        .insert_resource(CollisionTrace {
            enabled: trace,
            ..default()
        })
        .add_observer(remove_region_anchor)
        // Avian's Prepare propagates the whole scene's transforms by default.
        // Keep those systems asleep too while only warm proxy shapes exist.
        .configure_sets(
            FixedPostUpdate,
            (
                PhysicsSystems::First,
                PhysicsSystems::Prepare,
                PhysicsSystems::StepSimulation,
                PhysicsSystems::Writeback,
                PhysicsSystems::Last,
            )
                .run_if(any_with_component::<RagdollCollisionRegion>),
        )
        // Stock movement happens in Update, and some sources are children of
        // streamed tiles. Read their current pose after propagation.
        .add_systems(
            PostUpdate,
            sync_local_collision
                .after(TransformSystems::Propagate)
                .run_if(not(any_with_component::<RagdollCollisionRegion>))
                .run_if(in_state(AppState::InGame)),
        )
        // During physics, expand ahead of the parts before Prepare and before
        // any solver substep can cross the previously mirrored region.
        .add_systems(
            FixedPostUpdate,
            (
                sync_local_collision.run_if(any_with_component::<RagdollCollisionRegion>),
                update_physics_clock,
            )
                .chain()
                .before(PhysicsSystems::Prepare)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(OnExit(AppState::InGame), clear_local_collision);
}

fn remove_region_anchor(region: On<Remove<RagdollCollisionRegion>>, mut commands: Commands) {
    commands.entity(region.entity).try_remove::<StreamAnchor>();
}

fn update_physics_clock(
    mut clock: ResMut<Time<Physics>>,
    phase: Res<State<InGamePhase>>,
    parts: Query<(), (With<RagdollCollisionRegion>, With<RigidBody>)>,
) {
    if *phase.get() == InGamePhase::Running && !parts.is_empty() {
        clock.unpause();
    } else {
        clock.pause();
        clock.advance_by(std::time::Duration::ZERO);
    }
    // Warm collision geometry alone requires no solver ticks.
}

fn tile_at(point: Vec2) -> IVec2 {
    (point / Terrain::COLLISION_TILE_SIZE).floor().as_ivec2()
}

fn gather_tiles(tiles: &mut HashSet<IVec2>, from: Vec2, to: Vec2) {
    let low = tile_at(from.min(to)) - IVec2::ONE;
    let high = tile_at(from.max(to)) + IVec2::ONE;
    for z in low.y..=high.y {
        for x in low.x..=high.x {
            tiles.insert(IVec2::new(x, z));
        }
    }
}

fn floor_triangles(terrain: &Terrain, tile: IVec2) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let mesh = terrain.collision_ground_mesh(tile);
    let points = mesh
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .and_then(|v| v.as_float3())
        .expect("terrain builds float3 positions")
        .iter()
        .copied()
        .map(Vec3::from_array)
        .collect();
    let indices: Vec<_> = mesh
        .indices()
        .expect("terrain has triangles")
        .iter()
        .collect();
    let faces = indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| [t[0] as u32, t[1] as u32, t[2] as u32])
        .collect();
    (points, faces)
}

fn environment_layers() -> CollisionLayers {
    // Pillars can overlap each other and the floor. Only the future physical
    // avatar segments should collide against this layer.
    CollisionLayers::from_bits(1, !1)
}

type Sweep = (Vec2, Vec2);

fn near_sweep(sweeps: &[Sweep], at: Vec2, reach: f32) -> bool {
    sweeps.iter().any(|&(from, to)| {
        at.distance_squared(at.clamp(from.min(to), from.max(to))) <= reach * reach
    })
}

fn sync_floor(
    commands: &mut Commands,
    terrain: &Terrain,
    floors: &mut HashMap<IVec2, Entity>,
    sweeps: &[Sweep],
) {
    let mut needed = HashSet::new();
    for &(from, to) in sweeps {
        gather_tiles(&mut needed, from, to);
    }
    floors.retain(|tile, entity| {
        if needed.contains(tile) {
            return true;
        }
        commands.entity(*entity).despawn();
        false
    });
    for tile in needed {
        floors.entry(tile).or_insert_with(|| {
            let (points, faces) = floor_triangles(terrain, tile);
            commands
                .spawn((
                    RigidBody::Static,
                    environment_layers(),
                    PhysicsCollider::trimesh(points, faces),
                    Transform::IDENTITY,
                ))
                .id()
        });
    }
}

fn center(pillar: Pillar) -> Vec3 {
    Vec3::new(pillar.x, (pillar.bottom + pillar.top) * 0.5, pillar.z)
}

fn source_extent(collider: &GameCollider, extents: &mut HashMap<(usize, usize), f32>) -> f32 {
    *extents
        .entry((collider.0.as_ptr() as usize, collider.0.len()))
        .or_insert_with(|| {
            collider
                .0
                .iter()
                .map(|p| p.xz().length() + p.radius)
                .fold(0., f32::max)
        })
}

/// The same broad source bounds used by the mirror, read at live gameplay
/// transforms once per recovery update. Reuse cached immutable hull extents.
pub(super) fn nearby_game_solids(
    world: &mut World,
    at: Vec2,
) -> Vec<(GameCollider, GlobalTransform)> {
    nearby_game_sources(world, at, SOLID_PAD)
        .into_iter()
        .map(|(_, collider, pose)| (collider, pose))
        .collect()
}

/// Live source identities and geometry, including parented game objects.
pub(super) fn nearby_game_sources(
    world: &mut World,
    at: Vec2,
    pad: f32,
) -> Vec<(Entity, GameCollider, GlobalTransform)> {
    world.resource_scope(|world, mut local: Mut<LocalCollision>| {
        let mut solids = world.query::<(
            Entity,
            &GameCollider,
            &Transform,
            &GlobalTransform,
            Option<&ChildOf>,
        )>();
        solids
            .iter(world)
            .filter_map(|(entity, collider, transform, global, parent)| {
                let pose = if parent.is_none() {
                    GlobalTransform::from(*transform)
                } else {
                    live_game_pose(world, entity).unwrap_or(*global)
                };
                let scale = pose.to_scale_rotation_translation().0.abs().max_element();
                let extent = source_extent(collider, &mut local.extents) * scale;
                (at.distance_squared(pose.translation().xz()) <= (extent + pad).powi(2))
                    .then_some((entity, *collider, pose))
            })
            .collect()
    })
}

fn live_game_pose(world: &World, mut entity: Entity) -> Option<GlobalTransform> {
    let mut pose = GlobalTransform::from(*world.get::<Transform>(entity)?);
    while let Some(parent) = world.get::<ChildOf>(entity) {
        entity = parent.parent();
        pose = *world.get::<Transform>(entity)? * pose;
    }
    Some(pose)
}

type Sources<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static GameCollider,
        &'static Transform,
        &'static GlobalTransform,
        Option<&'static ChildOf>,
        Has<Seat>,
        Has<Patrol>,
        Has<Traffic>,
        Has<Recoverable>,
        Has<Helicopter>,
        Has<Pedestrian>,
    ),
>;

type Parts<'w, 's> = Query<
    'w,
    's,
    (
        &'static Transform,
        Option<Ref<'static, Position>>,
        Option<&'static LinearVelocity>,
    ),
    With<RagdollCollisionRegion>,
>;

#[allow(clippy::too_many_arguments)] // Systems read independently owned ECS resources.
fn sync_local_collision(
    mut commands: Commands,
    terrain: Res<Terrain>,
    time: Res<Time<Virtual>>,
    fixed: Res<Time<Fixed>>,
    players: Query<&Transform, With<Player>>,
    parts: Parts,
    sources: Sources,
    transforms: TransformHelper,
    mut local: ResMut<LocalCollision>,
    mut trace: ResMut<CollisionTrace>,
    proxy_sources: Query<&PhysicsProxySource>,
) {
    let sweeps: Vec<_> = players
        .iter()
        .map(|pose| (pose.translation.xz(), pose.translation.xz()))
        .chain(parts.iter().map(|(transform, position, velocity)| {
            let at = position
                .filter(|position| !position.is_added())
                .map_or(transform.translation, |p| p.0)
                .xz();
            let velocity = velocity
                .map_or(Vec2::ZERO, |v| v.0.xz())
                .clamp_length_max(SPEED_LIMIT);
            (at, at + velocity * LOOKAHEAD)
        }))
        .filter(|(from, to)| from.is_finite() && to.is_finite())
        .collect();
    sync_floor(&mut commands, &terrain, &mut local.floors, &sweeps);

    let mut live = HashSet::new();
    let timing = SourceTiming {
        now: time.elapsed_secs(),
        solver_dt: if parts.is_empty() {
            0.
        } else {
            fixed.timestep().as_secs_f32()
        },
    };
    for (
        source,
        collider,
        transform,
        global,
        parent,
        seat,
        patrol,
        traffic,
        recoverable,
        helicopter,
        pedestrian,
    ) in &sources
    {
        // A streamed source may be spawned in PreUpdate before its first
        // TransformSystems::Propagate. Read the live parent chain when needed.
        let pose = if parent.is_none() {
            GlobalTransform::from(*transform)
        } else if *global == GlobalTransform::IDENTITY {
            transforms
                .compute_global_transform(source)
                .unwrap_or(*global)
        } else {
            *global
        };
        let scale = pose.to_scale_rotation_translation().0.abs().max_element();
        let extent = source_extent(collider, &mut local.extents) * scale;
        if !near_sweep(&sweeps, pose.translation().xz(), extent + SOLID_PAD) {
            continue;
        }
        let moving = seat || patrol || traffic || recoverable || helicopter || pedestrian;
        for (index, pillar) in collider.posed(&pose).enumerate() {
            if pillar.radius <= 0.
                || pillar.top <= pillar.bottom
                || !near_sweep(&sweeps, pillar.xz(), pillar.radius + SOLID_PAD)
            {
                continue;
            }
            let key = (source, index);
            live.insert(key);
            sync_pillar(
                &mut commands,
                &mut local.solids,
                key,
                pillar,
                moving,
                timing,
                &mut trace,
            );
        }
    }
    local.solids.retain(|key, mirror| {
        if live.contains(key) {
            return true;
        }
        commands.entity(mirror.entity).despawn();
        trace.removed += 1;
        false
    });
    report_trace(&time, &players, &parts, &local, &mut trace, &proxy_sources);
}

#[derive(Clone, Copy)]
struct SourceTiming {
    now: f32,
    solver_dt: f32,
}

fn sync_pillar(
    commands: &mut Commands,
    solids: &mut HashMap<(Entity, usize), Mirror>,
    key: (Entity, usize),
    pillar: Pillar,
    moving: bool,
    timing: SourceTiming,
    trace: &mut CollisionTrace,
) {
    let shape = || PhysicsCollider::cylinder(pillar.radius, pillar.top - pillar.bottom);
    let mode = if moving {
        RigidBody::Kinematic
    } else {
        RigidBody::Static
    };
    if let Some(old) = solids.get_mut(&key) {
        let previous = center(old.pillar);
        let current = center(pillar);
        let displacement = current - previous;
        // A discontinuous load/teleport is a new pose, not a collision impulse.
        let velocity = if !moving || displacement.length() > 8. {
            Vec3::ZERO
        } else if displacement != Vec3::ZERO {
            (displacement / (timing.now - old.sampled_at).max(1. / 120.))
                .clamp_length_max(SPEED_LIMIT)
        } else if old.sampled_at == timing.now {
            // Several fixed ticks may consume the same stock-source sample.
            old.velocity
        } else {
            Vec3::ZERO
        };
        let mut proxy = commands.entity(old.entity);
        if previous != current
            || old.velocity != velocity
            || old.moving != moving
            || velocity != Vec3::ZERO
        {
            if moving && previous != current {
                trace.moved += 1;
            }
            // The solver advances kinematic bodies by their velocity. Start
            // one fixed step behind the authoritative stock pose so each
            // tick ends at that pose rather than accumulating drift.
            let start = current - velocity * timing.solver_dt;
            proxy.insert((
                mode,
                Position(start),
                Transform::from_translation(start),
                LinearVelocity(velocity),
            ));
        }
        if old.pillar.radius != pillar.radius
            || (old.pillar.top - old.pillar.bottom - (pillar.top - pillar.bottom)).abs() > 0.0001
        {
            proxy.insert(shape());
        }
        old.pillar = pillar;
        old.velocity = velocity;
        old.moving = moving;
        old.sampled_at = timing.now;
    } else {
        let entity = commands
            .spawn((
                PhysicsProxySource(key.0),
                mode,
                environment_layers(),
                shape(),
                Transform::from_translation(center(pillar)),
                Position(center(pillar)),
            ))
            .id();
        solids.insert(
            key,
            Mirror {
                entity,
                pillar,
                moving,
                velocity: Vec3::ZERO,
                sampled_at: timing.now,
            },
        );
    }
}

fn report_trace(
    time: &Time<Virtual>,
    players: &Query<&Transform, With<Player>>,
    parts: &Parts,
    local: &LocalCollision,
    trace: &mut CollisionTrace,
    proxy_sources: &Query<&PhysicsProxySource>,
) {
    let now = time.elapsed_secs();
    if !trace.enabled || trace.last.is_some_and(|last| now - last < 1.) {
        return;
    }
    trace.last = Some(now);
    let moving = local.solids.values().filter(|p| p.moving).count();
    info!(
        "Avatar A8 collision: player={:?} floors={} static={} kinematic={} parts={} moved={} removed={} sources={}",
        players.iter().next().map(|p| p.translation.xz()),
        local.floors.len(),
        local.solids.len() - moving,
        moving,
        parts.iter().count(),
        trace.moved,
        trace.removed,
        proxy_sources
            .iter()
            .map(|p| p.0)
            .collect::<HashSet<_>>()
            .len(),
    );
}

fn clear_local_collision(
    mut commands: Commands,
    mut local: ResMut<LocalCollision>,
    mut clock: ResMut<Time<Physics>>,
) {
    clock.pause();
    clock.advance_by(std::time::Duration::ZERO);
    for (_, entity) in local.floors.drain() {
        commands.entity(entity).despawn();
    }
    for (_, mirror) in local.solids.drain() {
        commands.entity(mirror.entity).despawn();
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

#[cfg(test)]
pub(crate) fn install_test_bridge(app: &mut App) {
    app.init_resource::<LocalCollision>()
        .init_resource::<CollisionTrace>()
        .add_observer(remove_region_anchor)
        .add_systems(
            PostUpdate,
            sync_local_collision.after(TransformSystems::Propagate),
        );
}
