//! Vehicle wrecks, part two: what an anomaly leaves of a hull it takes.
//! A wrecked vehicle becomes a disabled placeholder (no seat, no collider,
//! hidden) and a separate wreck entity shows its deformed mesh where it fell.
//! The [`WreckLog`] keeps every wreck's encounter, never its vertices: the
//! deformation is deterministic, so a load bends the same mesh again.
//!
//! Each mesh is bent once into its final shape (`WreckShapes` shares it
//! between identical wrecks). A fresh wreck crumples into it through morph
//! targets: squash and sag move every vertex along one line, so one target
//! (the final shape) blended by progress is the whole animation; a twist
//! turns vertices on an arc, so it gets a few keyframe targets blended
//! pairwise. Scorch takes its final vertex colors as soon as the mesh is
//! ready. Once the crumple ends the entity swaps to the shared final mesh
//! and drops its targets; a loaded wreck starts there.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::ops::Range;

use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::math::Affine3A;
use bevy::mesh::morph::{MeshMorphWeights, MorphAttributes};
use bevy::prelude::*;
use bevy::world_serialization::{WorldAssetRoot, WorldInstanceReady};
use gt_settings::Actions;

use super::footprint::FOOTPRINTS;
use super::hulls::{HullEffect, HullKind, HullStruck, strands_crew};
use super::wreck::{Deformation, Encounter, Hull, VertexData, choose, mix};
use super::{AnomalyKind, Condition, Fleet, ZoneRoot};
use crate::player::controls::GameAction;
use crate::player::vehicle::{
    Carrier, HullModel, Seat, Solids, Vehicle, clear_exit, grounded_idle,
};
use crate::player::{Driving, Galosh, Locomotion, Player, Respawn};
use crate::save::SavedProgress;
use crate::world::{
    Collider, Recoverable, Terrain, WreckLook, WreckLookKind, parked_car, wreck_lane,
};

/// The most wrecks the Zone keeps; a new one past it clears the oldest.
pub(crate) const WRECK_CAP: usize = 16;
/// How far past an anomaly's radius a survivor is set down, in meters.
const BAIL_MARGIN: f32 = 1.0;
/// Keyframes a twisting hull crumples through, at most and at least: each
/// pair is blended linearly, and a blend across more than a sixth of the
/// twist's 1-1.5 turns visibly shrinks the hull towards its axis. A hull
/// whose largest mesh can't hold the least (the carrier's 168k-vertex body)
/// lands already wrung.
const TWIST_KEYFRAMES: (usize, usize) = (6, 8);
/// Bevy's limit on one mesh's morph data: vertices x targets x 9 floats.
const MORPH_COMPONENTS: usize = 2048 * 2048;
/// Vertices the wrecks bend per frame, a pass at a time (the final shape,
/// then each keyframe), so the carrier's 209k vertices spread over frames:
/// about 5 ms a frame (a playtest measured 40k at 6 to 22 ms, median 11).
const BEND_BUDGET: usize = 20_000;
/// Mixed into a wreck's seed for its own number in the metal's lane, so that is not the bend's
/// severity (`choose` draws that from the seed alone).
const LOOK_SALT: u64 = 0x5eed_1007;

/// A vehicle the anomalies have wrecked: a hidden placeholder without its
/// seat until a hangar respawn replaces it (the car) or the chapter berths
/// it again (the galosh).
#[derive(Component)]
pub(crate) struct Wrecked;

/// A wreck that kept its crew aboard (`strands_crew`), until they get out
/// (`escape_wrecks`): the anomaly that took it.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stranded(pub AnomalyKind);

/// What a wrecked placeholder gave up, given back when it is whole again.
#[derive(Component)]
pub(super) struct Stowed {
    seat: Seat,
    collider: Option<Collider>,
    recoverable: bool,
}

/// A wreck lying in the Zone, built from its record.
#[derive(Component)]
pub(crate) struct Wreck(pub WreckRecord);

/// Wrecks made in this session and not yet spawned, with the pose their
/// vehicle had when it was taken: they fall and crumple from it. A wreck
/// read from a save starts in its final shape.
#[derive(Resource, Default)]
pub(crate) struct FreshWrecks(HashMap<u64, Transform>);

/// Every final (fully bent) mesh built, by its source mesh and the bend:
/// identical wrecks share one, and one dropped by every wreck is rebuilt.
#[derive(Resource, Default)]
pub(crate) struct WreckShapes(HashMap<(AssetId<Mesh>, String), AssetId<Mesh>>);

/// A wreck whose meshes are still being bent, a slice per frame.
#[derive(Component)]
pub(super) struct Bending {
    deformation: Option<Deformation>,
    /// Meshes not started yet, each with its placement in the hull.
    pending: Vec<(Entity, Affine3A)>,
    /// The mesh being bent.
    current: Option<MeshBend>,
    /// Keyframe targets each mesh crumples through: 0 for a loaded wreck,
    /// or one too large to crumple.
    keyframes: usize,
    fresh: bool,
    bent: Vec<Bent>,
    /// The top of the hull's middle (`middle_top`), which an overturned
    /// hull lies on.
    top: f32,
}

/// One mesh of a wreck, bent: its shared final shape and, for a fresh
/// wreck, its crumpling copy with the number of keyframe targets in it.
struct Bent {
    entity: Entity,
    shape: Handle<Mesh>,
    crumpling: Option<(Handle<Mesh>, usize)>,
}

/// A wreck made in this session: it falls and crumples before it rests.
#[derive(Component)]
struct Fresh;

/// A fresh wreck falling and crumpling into its final shape.
#[derive(Component)]
pub(super) struct Crumpling {
    from: Transform,
    to: Transform,
    elapsed: f32,
    secs: f32,
    bent: Vec<Bent>,
}

/// One wreck: which hull, which anomaly took it and how (the encounter's
/// seed), where it lies (x, z; its height is the ground's) and which way it
/// faces, and the anomaly's center (x, z) it was bent around.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WreckRecord {
    pub id: u64,
    pub hull: HullKind,
    pub kind: AnomalyKind,
    pub anomaly: u16,
    pub seed: u64,
    pub at: Vec2,
    pub yaw: f32,
    pub center: Vec2,
}

impl WreckRecord {
    /// A whirl overturns the car and galosh; the carrier bends on its tracks.
    fn overturned(&self) -> bool {
        self.kind == AnomalyKind::MerryGhost && self.hull != HullKind::Carrier
    }

    /// Where it lies, before an overturned hull is lifted onto its top.
    fn rest(&self, terrain: &Terrain, scale: f32) -> Transform {
        let ground = terrain.mesh_height_at(self.at);
        let mut rotation = Quat::from_rotation_y(self.yaw);
        if self.overturned() {
            rotation *= Quat::from_rotation_z(PI);
        }
        Transform::from_xyz(self.at.x, ground, self.at.y)
            .with_rotation(rotation)
            .with_scale(Vec3::splat(scale))
    }

    /// The anomaly's center in the hull's space (meters, along the hull).
    fn local_center(&self) -> Vec2 {
        let offset = self.center - self.at;
        (Quat::from_rotation_y(-self.yaw) * Vec3::new(offset.x, 0.0, offset.y)).xz()
    }
}

/// The wrecks the Zone keeps, oldest first, at most [`WRECK_CAP`].
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub(crate) struct WreckLog {
    records: Vec<WreckRecord>,
}

impl WreckLog {
    pub(crate) fn records(&self) -> &[WreckRecord] {
        &self.records
    }

    /// The id a new wreck takes: one past the youngest.
    pub(crate) fn next_id(&self) -> u64 {
        self.records.last().map_or(0, |record| record.id + 1)
    }

    /// Keeps `record` unless its id is already kept or it is older than all
    /// of a full log; returns whether it was kept.
    pub(crate) fn insert(&mut self, record: WreckRecord) -> bool {
        if self.records.iter().any(|kept| kept.id == record.id) {
            return false;
        }
        let id = record.id;
        self.records.push(record);
        self.records.sort_by_key(|record| record.id);
        let excess = self.records.len().saturating_sub(WRECK_CAP);
        self.records.drain(..excess);
        self.records.iter().any(|kept| kept.id == id)
    }
}

/// The stalker at the wheel, set down by `wreck_hulls` or `escape_wrecks`.
type Drivers<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Driving,
        &'static mut Transform,
        &'static mut Locomotion,
        &'static mut Visibility,
    ),
    With<Player>,
>;

/// Wrecks the hulls `judge_hulls` found taken: logs each wreck, marks its
/// vehicle wrecked and sets whoever drove it down beside it, clear of the
/// anomaly (alive or not: the occupant rule already decided that); or, in a
/// wreck that strands its crew, leaves them aboard to get out themselves.
pub(super) fn wreck_hulls(
    mut commands: Commands,
    mut struck: MessageReader<HullStruck>,
    terrain: Res<Terrain>,
    (mut fleet, mut log, mut fresh): (ResMut<Fleet>, ResMut<WreckLog>, ResMut<FreshWrecks>),
    (vehicles, colliders): (Query<(&GlobalTransform, &Seat)>, Solids),
    mut cars: Query<&mut Vehicle>,
    mut drivers: Drivers,
) {
    for hit in struck.read() {
        if !matches!(hit.effect, HullEffect::Wreck | HullEffect::Flip) {
            continue;
        }
        let Ok((pose, seat)) = vehicles.get(hit.vehicle) else {
            continue;
        };
        let pose = pose.compute_transform();
        let forward = pose.rotation * Vec3::Z;
        let record = WreckRecord {
            id: log.next_id(),
            hull: hit.hull,
            kind: hit.kind,
            anomaly: hit.index,
            seed: hit.seed,
            at: pose.translation.xz(),
            yaw: forward.x.atan2(forward.z),
            center: hit.center.xz(),
        };
        fresh.0.insert(record.id, pose);
        log.insert(record);
        fleet.of_mut(hit.hull).wrecked = true;
        if let Ok(mut car) = cars.get_mut(hit.vehicle) {
            *car = Vehicle::default();
        }
        let reach = hit.kind.radius() + BAIL_MARGIN;
        let clear_of_it = |point: Vec3| point.xz().distance(hit.center.xz()) >= reach;
        for (stalker, driving, feet, locomotion, visibility) in &mut drivers {
            if driving.0 != hit.vehicle {
                continue;
            }
            if strands_crew(hit.kind) {
                commands.entity(hit.vehicle).insert(Stranded(hit.kind));
                continue;
            }
            let at = (&pose, seat, terrain.as_ref());
            let exit = clear_exit(at, &colliders, hit.vehicle, clear_of_it)
                .unwrap_or_else(|| beyond(hit.center, &pose, reach, &terrain));
            step_out(&mut commands, stalker, exit, (feet, locomotion, visibility));
        }
    }
}

/// Wrecks whose crew is still aboard: where they stand and the seat stowed.
type StrandedWrecks<'w, 's> =
    Query<'w, 's, (&'static Transform, &'static Stowed), (With<Stranded>, Without<Player>)>;

/// Gets the crew out of a wreck that stranded them, on F: they step down
/// beside it, into whatever the anomaly does to someone standing there.
pub(super) fn escape_wrecks(
    mut commands: Commands,
    (mut actions, terrain): (ResMut<Actions<GameAction>>, Res<Terrain>),
    colliders: Solids,
    wrecks: StrandedWrecks,
    mut drivers: Drivers,
) {
    if !actions.just_pressed(GameAction::Interact) {
        return;
    }
    for (stalker, driving, feet, locomotion, visibility) in &mut drivers {
        let Ok((pose, stowed)) = wrecks.get(driving.0) else {
            continue;
        };
        // The wreck has no Seat, so it cannot be boarded again. Take the
        // press so other Interact readers do not act on it.
        actions.consume(GameAction::Interact);
        let at = (pose, &stowed.seat, terrain.as_ref());
        // With every door blocked, out where the hull stands: the wreck's
        // collider then pushes them clear.
        let exit = clear_exit(at, &colliders, driving.0, |_| true).unwrap_or(pose.translation);
        step_out(&mut commands, stalker, exit, (feet, locomotion, visibility));
        commands.entity(driving.0).remove::<Stranded>();
    }
}

/// Sets the stalker down on foot at `exit`, out of the vehicle they rode.
fn step_out(
    commands: &mut Commands,
    stalker: Entity,
    exit: Vec3,
    (mut feet, mut locomotion, mut visibility): (Mut<Transform>, Mut<Locomotion>, Mut<Visibility>),
) {
    feet.translation = exit;
    *locomotion = grounded_idle();
    *visibility = Visibility::Inherited;
    commands.entity(stalker).remove::<Driving>();
}

/// Where a survivor no door lets out clear of the anomaly lands: thrown
/// out the far side, just past its reach, on the ground.
fn beyond(center: Vec3, pose: &Transform, reach: f32, terrain: &Terrain) -> Vec3 {
    let away = (pose.translation.xz() - center.xz()).normalize_or(Vec2::X);
    let spot = center.xz() + away * reach;
    spot.extend(terrain.mesh_height_at(spot)).xzy()
}

/// The stalker's vehicles, as the fleet keeps them.
type Hulks<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        AnyOf<(&'static Vehicle, &'static Galosh, &'static Carrier)>,
        (
            Option<&'static Seat>,
            Option<&'static Collider>,
            Has<Recoverable>,
        ),
        Option<&'static Stowed>,
    ),
>;

/// Turns each vehicle the fleet has wrecked into its placeholder (hidden,
/// without seat, collider or rescue), and back once it is whole again.
pub(super) fn sync_fleet(mut commands: Commands, fleet: Res<Fleet>, hulks: Hulks) {
    for (entity, kinds, (seat, collider, recoverable), stowed) in &hulks {
        let hull = match kinds {
            (Some(_), _, _) => HullKind::Car,
            (_, Some(_), _) => HullKind::Galosh,
            _ => HullKind::Carrier,
        };
        let wrecked = fleet.of(hull).wrecked;
        match (wrecked, stowed, seat) {
            (true, None, Some(&seat)) => {
                commands
                    .entity(entity)
                    .insert((
                        Wrecked,
                        Stowed {
                            seat,
                            collider: collider.copied(),
                            recoverable,
                        },
                        Visibility::Hidden,
                    ))
                    .remove::<(Seat, Collider, Recoverable)>();
            }
            (false, Some(stowed), _) => {
                let mut whole = commands.entity(entity);
                whole
                    .insert((stowed.seat, Visibility::Inherited))
                    .remove::<(Wrecked, Stowed, Stranded)>();
                if let Some(collider) = stowed.collider {
                    whole.insert(collider);
                }
                if stowed.recoverable {
                    whole.insert(Recoverable);
                }
            }
            _ => {}
        }
    }
}

/// The hangar replaces a wrecked car on a respawn after a death: the
/// placeholder stands parked in the yard again, whole. A load's respawn
/// (a save standing by) leaves the car as the save has it.
pub(super) fn replace_wrecked_car(
    mut respawns: MessageReader<Respawn>,
    loading: Option<Res<SavedProgress>>,
    terrain: Res<Terrain>,
    mut fleet: ResMut<Fleet>,
    mut cars: Query<(&mut Vehicle, &mut Transform)>,
) {
    if respawns.read().count() == 0 || loading.is_some() || !fleet.car.wrecked {
        return;
    }
    let yard = parked_car(&terrain);
    for (mut car, mut pose) in &mut cars {
        *car = Vehicle::default();
        // The model's scale stays: it sizes the hull and its colliders.
        pose.translation = yard.translation;
        pose.rotation = yard.rotation;
    }
    fleet.car = Condition::default();
}

/// Keeps one wreck entity per logged wreck: spawns those missing (after a
/// wreck, a load or entering the Zone) and removes those the log no longer
/// holds as they are.
pub(super) fn sync_wrecks(
    mut commands: Commands,
    (log, mut fresh): (Res<WreckLog>, ResMut<FreshWrecks>),
    (server, terrain): (Res<AssetServer>, Res<Terrain>),
    wrecks: Query<(Entity, &Wreck)>,
    zones: Query<Entity, With<ZoneRoot>>,
) {
    for (entity, wreck) in &wrecks {
        if !log.records().contains(&wreck.0) {
            commands.entity(entity).despawn();
        }
    }
    let Ok(zone) = zones.single() else {
        return;
    };
    for record in log.records() {
        if wrecks.iter().any(|(_, wreck)| wreck.0 == *record) {
            continue;
        }
        let model = HullModel::of(record.hull, &server);
        let from = fresh.0.remove(&record.id);
        let collider = if record.overturned() {
            model.overturned
        } else {
            model.collider
        };
        let mut wreck = commands.spawn((
            Wreck(record.clone()),
            Name::new("wreck"),
            collider,
            ChildOf(zone),
        ));
        // A fresh wreck shows at once, whole; a loaded one once bent.
        match from {
            Some(from) => wreck.insert((Fresh, from, Visibility::Inherited)),
            None => wreck.insert((record.rest(&terrain, model.scale), Visibility::Hidden)),
        };
        wreck.with_children(|wreck| {
            wreck
                .spawn((model.model, WorldAssetRoot(model.scene)))
                .observe(bend_wreck);
        });
    }
    fresh
        .0
        .retain(|id, _| log.records().iter().any(|record| record.id == *id));
}

/// A wreck's scene nodes: their local transforms and meshes.
type Nodes<'w, 's> = Query<'w, 's, (&'static Transform, Option<&'static Mesh3d>)>;

/// Once a wreck's model is in, lists its meshes with their placement in the
/// hull and decides the bend from the hull's bounds.
fn bend_wreck(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    (parents, children): (Query<&ChildOf>, Query<&Children>),
    nodes: Nodes,
    wrecks: Query<(&Wreck, Has<Fresh>)>,
    (meshes, terrain): (Res<Assets<Mesh>>, Res<Terrain>),
) {
    let model = ready.entity;
    let Ok(&ChildOf(root)) = parents.get(model) else {
        return;
    };
    let (Ok((wreck, fresh)), Ok((root_pose, _))) = (wrecks.get(root), nodes.get(root)) else {
        return;
    };
    let scale = Affine3A::from_scale(root_pose.scale);
    let mut pending = Vec::new();
    for entity in std::iter::once(model).chain(children.iter_descendants(model)) {
        if let Ok((_, Some(_))) = nodes.get(entity) {
            pending.push((entity, scale * placement(entity, root, &parents, &nodes)));
        }
    }
    let (hull, largest) = bounds(&pending, &nodes, &meshes);
    let record = &wreck.0;
    let center = record.local_center();
    // The row's baked footprint: wrecks are keyed by row like the save.
    let radius = FOOTPRINTS
        .get(usize::from(record.anomaly))
        .map_or(record.kind.radius(), |footprint| footprint.radius);
    let encounter = Encounter {
        hull,
        center,
        radius,
        wheel: nearest_wheel(hull, center),
        seed: record.seed,
    };
    let deformation = choose(record.kind, &encounter).filter(|_| !record.overturned());
    // A burnt or sunk wreck's metal shows it in a procedural detail (`world::weathering`).
    let ground = terrain.mesh_height_at(record.at);
    if let Some(lane) = wreck_look(record, deformation.as_ref(), ground) {
        commands.entity(model).insert(WreckLook(lane));
    }
    let top = if record.overturned() {
        middle_top(&placed_points(&pending, &nodes, &meshes), hull)
    } else {
        hull.max.y
    };
    if deformation.is_none() {
        pending.clear();
    }
    let keyframes = match deformation {
        Some(deformation) if fresh => keyframes(&deformation, largest),
        _ => 0,
    };
    commands.entity(root).insert(Bending {
        deformation,
        pending,
        current: None,
        keyframes,
        fresh,
        bent: Vec::new(),
        top,
    });
}

/// The lane the wreck's metal is drawn with (`HullMetal::wreck`): lightning and heat scorch it, the
/// jelly etches it below the line it settled to, and the other anomalies leave the paint as it
/// was (`None`). `ground` is the ground's height under the hull; the amount is the bend's own
/// (`choose`), and the wreck's own number comes from its seed.
fn wreck_look(
    record: &WreckRecord,
    deformation: Option<&Deformation>,
    ground: f32,
) -> Option<Vec4> {
    let (look, amount) = match deformation? {
        Deformation::Scorch { amount, .. } => (WreckLookKind::Scorch, *amount),
        Deformation::Sag { depth, .. } => (WreckLookKind::Jelly, *depth),
        _ => return None,
    };
    let own = gt_vfx::unit(mix(record.seed ^ LOOK_SALT));
    Some(wreck_lane(look, amount, own, ground))
}

/// `entity`'s placement under `root`: its own and its parents' transforms
/// down from the root's child.
fn placement(entity: Entity, root: Entity, parents: &Query<&ChildOf>, nodes: &Nodes) -> Affine3A {
    let mut placed = Affine3A::IDENTITY;
    let mut node = entity;
    while node != root {
        let Ok((local, _)) = nodes.get(node) else {
            break;
        };
        placed = local.compute_affine() * placed;
        let Ok(&ChildOf(parent)) = parents.get(node) else {
            break;
        };
        node = parent;
    }
    placed
}

/// The hull's bounds (every vertex of every mesh, placed in the hull) and
/// its largest mesh's vertex count.
fn bounds(pending: &[(Entity, Affine3A)], nodes: &Nodes, meshes: &Assets<Mesh>) -> (Hull, usize) {
    let mut hull = Hull {
        min: Vec3::INFINITY,
        max: Vec3::NEG_INFINITY,
    };
    let mut largest = 0;
    for (entity, to_hull) in pending {
        let Some(data) = nodes
            .get(*entity)
            .ok()
            .and_then(|(_, mesh)| meshes.get(&mesh?.0))
            .and_then(VertexData::from_mesh)
        else {
            continue;
        };
        largest = largest.max(data.positions.len());
        for p in data.positions {
            let p = to_hull.transform_point3(p);
            hull.min = hull.min.min(p);
            hull.max = hull.max.max(p);
        }
    }
    if hull.min.x > hull.max.x {
        hull = Hull {
            min: Vec3::ZERO,
            max: Vec3::ZERO,
        };
    }
    (hull, largest)
}

/// The top of the hull's middle half along its length: what an overturned
/// hull lies on, so a fin or mast at either end sinks into the ground
/// instead of holding the hull up.
fn middle_top(points: &[Vec3], hull: Hull) -> f32 {
    let size = hull.max - hull.min;
    let along = |p: Vec3| if size.z >= size.x { p.z } else { p.x };
    let (start, end) = (along(hull.min), along(hull.max));
    let quarter = (end - start) / 4.0;
    let middle = start + quarter..=end - quarter;
    points
        .iter()
        .filter(|&&p| middle.contains(&along(p)))
        .map(|p| p.y)
        .fold(hull.min.y, f32::max)
}

/// Every vertex of the pending meshes, placed in the hull.
fn placed_points(
    pending: &[(Entity, Affine3A)],
    nodes: &Nodes,
    meshes: &Assets<Mesh>,
) -> Vec<Vec3> {
    pending
        .iter()
        .filter_map(|(entity, to_hull)| {
            let mesh = meshes.get(&nodes.get(*entity).ok()?.1?.0)?;
            Some((VertexData::from_mesh(mesh)?, to_hull))
        })
        .flat_map(|(data, to_hull)| {
            data.positions
                .into_iter()
                .map(|p| to_hull.transform_point3(p))
        })
        .collect()
}

/// How many keyframe targets a fresh wreck crumples through: one for a bend
/// whose vertices move in straight lines (squash, sag), several for the
/// twist, as many as Bevy's morph limit allows its largest mesh; none if
/// that is too few to look right. Morph targets cannot tint vertices, so a
/// scorched wreck takes its final paint as soon as the mesh is ready.
fn keyframes(deformation: &Deformation, largest: usize) -> usize {
    let (least, most) = match deformation {
        Deformation::Scorch { .. } => return 0,
        Deformation::Twist { .. } => TWIST_KEYFRAMES,
        _ => (1, 1),
    };
    let fits = MORPH_COMPONENTS / (largest * MorphAttributes::COMPONENT_COUNT).max(1);
    if fits < least { 0 } else { fits.min(most) }
}

/// The bottom corner of the hull nearest the anomaly: the wheel that went in.
fn nearest_wheel(hull: Hull, center: Vec2) -> Vec3 {
    let middle = (hull.min + hull.max) * 0.5;
    Vec3::new(
        if center.x < middle.x {
            hull.min.x
        } else {
            hull.max.x
        },
        hull.min.y,
        if center.y < middle.z {
            hull.min.z
        } else {
            hull.max.z
        },
    )
}

/// Bends the wrecks' meshes, [`BEND_BUDGET`] vertices a frame. A wreck
/// whose meshes are all bent crumples (fresh) or takes its final shape.
pub(super) fn build_wrecks(
    mut commands: Commands,
    mut wrecks: Query<(Entity, &mut Bending, &Wreck, &Transform)>,
    sources: Query<&Mesh3d>,
    (mut meshes, mut shapes): (ResMut<Assets<Mesh>>, ResMut<WreckShapes>),
    terrain: Res<Terrain>,
) {
    let mut budget = BEND_BUDGET;
    for (root, mut bending, wreck, pose) in &mut wrecks {
        while budget > 0 {
            let bending = &mut *bending;
            if bending.current.is_none() {
                let Some((entity, to_hull)) = bending.pending.pop() else {
                    break;
                };
                let (Ok(Mesh3d(source)), Some(deformation)) =
                    (sources.get(entity), bending.deformation)
                else {
                    continue;
                };
                let bend = Bend {
                    source: source.id(),
                    deformation,
                    to_hull,
                };
                bending.current =
                    MeshBend::start(entity, bend, bending.keyframes, &meshes, &mut shapes);
                continue;
            }
            let Some(current) = bending.current.as_mut() else {
                break;
            };
            budget = budget.saturating_sub(current.step(budget));
            if current.finished()
                && let Some(bent) = bending
                    .current
                    .take()
                    .and_then(|done| done.finish(&mut meshes, &mut shapes))
            {
                bending.bent.push(bent);
            }
        }
        if bending.current.is_some() {
            continue;
        }
        if !bending.pending.is_empty() {
            continue;
        }
        let record = &wreck.0;
        let mut to = record.rest(&terrain, pose.scale.x);
        if record.overturned() {
            to.translation.y += bending.top;
        }
        let bent = std::mem::take(&mut bending.bent);
        commands.entity(root).remove::<Bending>();
        if !bending.fresh {
            commands.entity(root).insert((to, Visibility::Inherited));
            freeze(&mut commands, &bent);
            continue;
        }
        for bent in &bent {
            // A mesh too big for morph targets falls already bent.
            let Some((crumpling, keyframes)) = &bent.crumpling else {
                commands
                    .entity(bent.entity)
                    .insert(Mesh3d(bent.shape.clone()));
                continue;
            };
            commands.entity(bent.entity).insert((
                Mesh3d(crumpling.clone()),
                MeshMorphWeights::Value {
                    weights: vec![0.0; *keyframes],
                },
                NoFrustumCulling,
            ));
        }
        commands.entity(root).insert(Crumpling {
            from: *pose,
            to,
            elapsed: 0.0,
            secs: crumple_secs(record.kind),
            bent,
        });
    }
}

/// How long a fresh wreck takes to fall and crumple, in seconds: the bald
/// presses at once, the grinder wrings, the jelly sinks slowly.
fn crumple_secs(kind: AnomalyKind) -> f32 {
    match kind {
        AnomalyKind::MosquitoBald => 0.6,
        AnomalyKind::MeatGrinder => 1.5,
        AnomalyKind::WitchsJelly => 4.0,
        _ => 1.0,
    }
}

/// Runs the fresh wrecks' crumple: the root falls from where the vehicle
/// was to where the wreck rests, and each mesh's keyframe weights follow
/// the same progress. At the end each mesh takes its shared final shape.
pub(super) fn crumple_wrecks(
    mut commands: Commands,
    time: Res<Time>,
    mut wrecks: Query<(Entity, &mut Crumpling, &mut Transform)>,
    mut weights: Query<&mut MeshMorphWeights>,
) {
    for (root, mut crumpling, mut pose) in &mut wrecks {
        crumpling.elapsed += time.delta_secs();
        let progress = (crumpling.elapsed / crumpling.secs).min(1.0);
        let fall = progress * progress;
        *pose = Transform {
            translation: crumpling
                .from
                .translation
                .lerp(crumpling.to.translation, fall),
            rotation: crumpling
                .from
                .rotation
                .slerp(crumpling.to.rotation, progress),
            scale: crumpling.to.scale,
        };
        for bent in &crumpling.bent {
            let (Some((_, keyframes)), Ok(mut morph)) =
                (&bent.crumpling, weights.get_mut(bent.entity))
            else {
                continue;
            };
            if let MeshMorphWeights::Value { weights } = &mut *morph {
                *weights = keyframe_weights(progress, *keyframes);
            }
        }
        if progress >= 1.0 {
            freeze(&mut commands, &crumpling.bent);
            commands.entity(root).remove::<Crumpling>();
        }
    }
}

/// Each keyframe target's weight at `progress`: the two keyframes around it
/// share it linearly, so the mesh moves from one to the next (the whole
/// mesh, at no weight, is keyframe 0).
fn keyframe_weights(progress: f32, keyframes: usize) -> Vec<f32> {
    let at = progress.clamp(0.0, 1.0) * keyframes as f32;
    (1..=keyframes)
        .map(|k| (1.0 - (at - k as f32).abs()).max(0.0))
        .collect()
}

/// Puts each bent mesh in its final shape, without targets, its bounds
/// recomputed for the new shape.
fn freeze(commands: &mut Commands, bent: &[Bent]) {
    for bent in bent {
        commands
            .entity(bent.entity)
            .insert(Mesh3d(bent.shape.clone()))
            .remove::<(MeshMorphWeights, NoFrustumCulling, Aabb)>();
    }
}

/// One mesh's bend: the source mesh (shared with the live vehicles, only
/// read), the deformation, and the mesh's placement in the hull.
struct Bend {
    source: AssetId<Mesh>,
    deformation: Deformation,
    to_hull: Affine3A,
}

impl Bend {
    /// The key its final shape is shared under: identical bends of one
    /// source mesh (the `Debug` text holds every number of both).
    fn key(&self) -> (AssetId<Mesh>, String) {
        (
            self.source,
            format!("{:?} {:?}", self.deformation, self.to_hull),
        )
    }
}

/// One mesh being bent pass by pass: its final shape (unless shared
/// already), then each keyframe, a slice of vertices at a time.
struct MeshBend {
    entity: Entity,
    bend: Bend,
    whole: VertexData,
    /// The final shape already shared by an identical bend, if any, or the
    /// one this bend's first pass made.
    shared: Option<AssetId<Mesh>>,
    last: Option<VertexData>,
    keyframes: usize,
    /// The pass under way: 0 the final shape, k keyframe k.
    pass: usize,
    /// This pass's vertices so far.
    done: VertexData,
    targets: Vec<MorphAttributes>,
}

impl MeshBend {
    /// Starts on `entity`'s mesh, or `None` if its CPU data is missing.
    fn start(
        entity: Entity,
        bend: Bend,
        keyframes: usize,
        meshes: &Assets<Mesh>,
        shapes: &mut WreckShapes,
    ) -> Option<Self> {
        let whole = VertexData::from_mesh(meshes.get(bend.source)?)?;
        let shared = shapes
            .0
            .get(&bend.key())
            .copied()
            .filter(|&id| meshes.contains(id));
        Some(Self {
            entity,
            bend,
            done: slice(&whole, 0..0),
            whole,
            // A shared shape skips the first pass.
            pass: usize::from(shared.is_some()),
            shared,
            last: None,
            keyframes,
            targets: Vec::new(),
        })
    }

    fn finished(&self) -> bool {
        self.pass > self.keyframes
    }

    /// Bends up to `budget` more vertices of the pass under way, finishing
    /// a pass when its last vertex is in; returns the vertices bent (none
    /// once finished, as a shape already shared starts).
    fn step(&mut self, budget: usize) -> usize {
        if self.finished() {
            return 0;
        }
        let vertices = self.whole.positions.len();
        let from = self.done.positions.len();
        let to = (from + budget).min(vertices);
        let progress = if self.pass == 0 {
            1.0
        } else {
            self.pass as f32 / self.keyframes as f32
        };
        let part = slice(&self.whole, from..to).deformed(
            &self.bend.deformation,
            progress,
            self.bend.to_hull,
        );
        append(&mut self.done, part);
        if to == vertices {
            self.end_pass();
        }
        (to - from).max(1)
    }

    fn end_pass(&mut self) {
        let done = std::mem::replace(&mut self.done, slice(&self.whole, 0..0));
        if self.pass > 0 {
            let whole = &self.whole;
            self.targets.extend((0..whole.positions.len()).map(|i| {
                let tangent = match (&done.tangents, &whole.tangents) {
                    (Some(bent), Some(source)) => (bent[i] - source[i]).truncate(),
                    _ => Vec3::ZERO,
                };
                MorphAttributes::new(
                    done.positions[i] - whole.positions[i],
                    done.normals[i] - whole.normals[i],
                    tangent,
                )
            }));
        } else {
            self.last = Some(done);
        }
        self.pass += 1;
    }

    /// The bent mesh: its final shape, shared through `shapes`, and its
    /// crumpling copy if it has keyframes.
    fn finish(self, meshes: &mut Assets<Mesh>, shapes: &mut WreckShapes) -> Option<Bent> {
        let shape = match (
            self.shared.and_then(|id| meshes.get_strong_handle(id)),
            self.last,
        ) {
            (Some(shape), _) => shape,
            (None, Some(last)) => {
                let mut mesh = meshes.get(self.bend.source)?.clone();
                last.write_to(&mut mesh).ok()?;
                let shape = meshes.add(mesh);
                shapes.0.retain(|_, id| meshes.contains(*id));
                shapes.0.insert(self.bend.key(), shape.id());
                shape
            }
            (None, None) => return None,
        };
        let crumpling = if self.keyframes > 0 {
            let mut mesh = meshes.get(self.bend.source)?.clone();
            mesh.try_set_morph_targets(self.targets).ok()?;
            Some((meshes.add(mesh), self.keyframes))
        } else {
            None
        };
        Some(Bent {
            entity: self.entity,
            shape,
            crumpling,
        })
    }
}

/// The vertices in `range` of `data`.
fn slice(data: &VertexData, range: Range<usize>) -> VertexData {
    VertexData {
        positions: data.positions[range.clone()].to_vec(),
        normals: data.normals[range.clone()].to_vec(),
        tangents: data.tangents.as_ref().map(|t| t[range.clone()].to_vec()),
        colors: data.colors.as_ref().map(|c| c[range].to_vec()),
    }
}

/// `more` after the vertices already in `data`.
fn append(data: &mut VertexData, more: VertexData) {
    data.positions.extend(more.positions);
    data.normals.extend(more.normals);
    if let (Some(tangents), Some(more)) = (&mut data.tangents, more.tangents) {
        tangents.extend(more);
    }
    if let Some(colors) = more.colors {
        data.colors.get_or_insert_default().extend(colors);
    }
}
/// The save's word for each anomaly kind.
pub(crate) fn kind_word(kind: AnomalyKind) -> &'static str {
    match kind {
        AnomalyKind::MosquitoBald => "bald",
        AnomalyKind::MeatGrinder => "grinder",
        AnomalyKind::WitchsJelly => "jelly",
        AnomalyKind::BurningFluff => "fluff",
        AnomalyKind::SilverCobweb => "cobweb",
        AnomalyKind::MerryGhost => "ghost",
        AnomalyKind::Shadow => "shadow",
        AnomalyKind::Lightning => "lightning",
        AnomalyKind::HeatPatch => "heat",
        AnomalyKind::CrawlingShimmer => "shimmer",
    }
}

pub(crate) fn kind_from_word(word: &str) -> Option<AnomalyKind> {
    use AnomalyKind::*;
    [
        MosquitoBald,
        MeatGrinder,
        WitchsJelly,
        BurningFluff,
        SilverCobweb,
        MerryGhost,
        Shadow,
        Lightning,
        HeatPatch,
        CrawlingShimmer,
    ]
    .into_iter()
    .find(|&kind| kind_word(kind) == word)
}

#[cfg(test)]
/// A car pressed by the bald at row 7.
pub(crate) fn sample_wreck(id: u64) -> WreckRecord {
    WreckRecord {
        id,
        hull: HullKind::Car,
        kind: AnomalyKind::MosquitoBald,
        anomaly: 7,
        seed: 12_345,
        at: Vec2::new(-80.5, 40.25),
        yaw: 0.75,
        center: Vec2::new(-81.0, 42.0),
    }
}

#[cfg(test)]
mod tests {
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
    use bevy::world_serialization::{WorldAsset, WorldInstanceSpawner};

    use super::super::wreck::deformed_mesh;
    use super::*;
    use crate::save::progress_sample;

    /// An app running the wreck lifecycle over a Zone root, with nothing in it.
    fn wreck_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<WorldAsset>()
            .init_asset::<Mesh>()
            .insert_resource(Terrain::new())
            .init_resource::<Fleet>()
            .init_resource::<WreckLog>()
            .init_resource::<FreshWrecks>()
            .init_resource::<WreckShapes>()
            .add_message::<HullStruck>()
            .add_message::<Respawn>()
            .add_systems(
                Update,
                (wreck_hulls, replace_wrecked_car, sync_fleet, sync_wrecks).chain(),
            );
        app.world_mut().spawn((ZoneRoot, Transform::default()));
        app
    }

    /// The car standing at `at` facing `yaw`, with the stalker at its wheel.
    fn crewed_car(app: &mut App, at: Vec2, yaw: f32) -> (Entity, Entity) {
        let ground = app.world().resource::<Terrain>().mesh_height_at(at);
        let pose =
            Transform::from_xyz(at.x, ground, at.y).with_rotation(Quat::from_rotation_y(yaw));
        let car = app
            .world_mut()
            .spawn((
                Vehicle::default(),
                pose,
                GlobalTransform::from(pose),
                Collider(&[]),
                Recoverable,
            ))
            .id();
        let stalker = app
            .world_mut()
            .spawn((
                Player::default(),
                Driving(car),
                pose,
                Locomotion::default(),
                Visibility::Hidden,
            ))
            .id();
        (car, stalker)
    }

    fn strike(app: &mut App, car: Entity, kind: AnomalyKind, center: Vec3) {
        app.world_mut().write_message(HullStruck {
            vehicle: car,
            hull: HullKind::Car,
            effect: HullEffect::Wreck,
            kind,
            index: 3,
            center,
            seed: 7,
        });
        app.update();
    }

    fn count<T: Component>(app: &mut App) -> usize {
        app.world_mut()
            .query_filtered::<(), With<T>>()
            .iter(app.world())
            .count()
    }

    /// The steepest dry spot on a coarse sweep of the Zone's west.
    fn slope(terrain: &Terrain) -> Vec2 {
        let grade = |p: Vec2| {
            let dx = terrain.mesh_height_at(p + Vec2::X) - terrain.mesh_height_at(p - Vec2::X);
            let dz = terrain.mesh_height_at(p + Vec2::Y) - terrain.mesh_height_at(p - Vec2::Y);
            Vec2::new(dx, dz).length() / 2.0
        };
        (-30..-5)
            .flat_map(|x| (-15..15).map(move |z| Vec2::new(x as f32, z as f32) * 20.0))
            .filter(|p| terrain.water_depth_at(p.x, p.y) <= 0.0)
            .max_by(|a, b| grade(*a).total_cmp(&grade(*b)))
            .expect("the sweep has dry ground")
    }

    #[test]
    fn a_wrecked_car_sets_its_driver_down_on_the_slope_clear_of_the_anomaly() {
        for (kind, offset) in [
            // The bald reaches past every door: thrown out the far side.
            (AnomalyKind::MosquitoBald, Vec3::new(1.5, 0.0, 0.0)),
            // A whirl behind the car: out the front, clear of it.
            (AnomalyKind::MerryGhost, Vec3::new(0.0, 0.0, -3.0)),
        ] {
            let mut app = wreck_app();
            let at = slope(app.world().resource::<Terrain>());
            let (car, stalker) = crewed_car(&mut app, at, 0.6);
            let center = app
                .world()
                .get::<Transform>(car)
                .map_or(Vec3::ZERO, |pose| pose.transform_point(offset));
            strike(&mut app, car, kind, center);
            let world = app.world();
            assert!(world.get::<Driving>(stalker).is_none(), "{kind:?}");
            assert_eq!(
                world.get::<Visibility>(stalker),
                Some(&Visibility::Inherited)
            );
            assert!(world.get::<Locomotion>(stalker).is_some_and(|l| l.grounded));
            let feet = world
                .get::<Transform>(stalker)
                .map_or(Vec3::ZERO, |t| t.translation);
            let terrain = world.resource::<Terrain>();
            assert!(
                (feet.y - terrain.mesh_height_at(feet.xz())).abs() < 1e-4,
                "{kind:?} on the ground"
            );
            assert!(
                feet.xz().distance(center.xz()) >= kind.radius(),
                "{kind:?} set down {} m from it",
                feet.xz().distance(center.xz())
            );
            assert!(world.resource::<Fleet>().car.wrecked);
            let records = world.resource::<WreckLog>().records().to_vec();
            assert_eq!(records.len(), 1);
            assert!(records[0].at.distance(at) < 1e-3 && (records[0].yaw - 0.6).abs() < 1e-4);
        }
    }

    /// The stalker at the wheel of a car the witches' jelly (row 3) has just
    /// sunk, a tenth of a second a frame, with the anomalies judging them
    /// and F to press: the jelly lies under its back wheels, so the doors
    /// open onto dry ground.
    fn sunk_in_jelly() -> (App, Entity, Entity) {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;

        let mut app = wreck_app();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )))
        .add_plugins(crate::player::controls::test_actions())
        .init_resource::<super::super::ZoneRun>()
        .add_message::<crate::player::Died>()
        .add_message::<super::super::AnomalyDischarged>()
        .add_message::<crate::save::LoadSave>()
        .add_systems(
            Update,
            (super::super::anomalies::trigger_anomalies, escape_wrecks)
                .chain()
                .after(sync_wrecks),
        );
        let (car, stalker) = crewed_car(&mut app, Vec2::new(-300.0, 0.0), 0.0);
        let jelly = app
            .world()
            .get::<Transform>(car)
            .map_or(Vec3::ZERO, |pose| pose.transform_point(Vec3::NEG_Z))
            .with_y(
                app.world()
                    .resource::<Terrain>()
                    .mesh_height_at(Vec2::new(-300.0, 0.0)),
            );
        app.world_mut().spawn((
            super::super::Anomaly::new(AnomalyKind::WitchsJelly, 3),
            super::super::Cycle::default(),
            GlobalTransform::from_translation(jelly),
        ));
        strike(&mut app, car, AnomalyKind::WitchsJelly, jelly);
        (app, car, stalker)
    }

    /// Runs `seconds` of frames and returns the deaths in them.
    fn deaths_over(app: &mut App, seconds: f32) -> Vec<crate::player::Died> {
        let frames = (seconds * 10.0).round() as usize;
        let mut died = Vec::new();
        for _ in 0..frames {
            app.update();
            let mut messages = app
                .world_mut()
                .resource_mut::<Messages<crate::player::Died>>();
            died.extend(messages.drain());
        }
        died
    }

    #[test]
    // The jelly sinks the car with its driver aboard, to get out in time:
    // they are judged as someone standing in it, and staying past the
    // jelly's three seconds drowns them.
    fn a_driver_staying_in_a_sunk_car_dies_at_three_seconds() {
        use crate::player::{Cause, Who};
        let (mut app, car, stalker) = sunk_in_jelly();
        assert!(
            app.world().get::<Driving>(stalker).is_some(),
            "still aboard"
        );
        assert_eq!(
            app.world().get::<Stranded>(car),
            Some(&Stranded(AnomalyKind::WitchsJelly))
        );
        assert!(deaths_over(&mut app, 2.6).is_empty(), "alive at 2.6 s");
        let died = deaths_over(&mut app, 0.8);
        assert_eq!(died.len(), 1, "dead by 3.4 s");
        let jelly = Cause::Anomaly {
            kind: AnomalyKind::WitchsJelly,
            index: 3,
        };
        assert_eq!((died[0].who, died[0].cause), (Who::Stalker, jelly));
    }

    #[test]
    // Out with F after a second: on foot beside the sunk car, maimed by the
    // colloid they waded out of, and alive.
    fn a_driver_getting_out_of_a_sunk_car_in_time_lives() {
        let (mut app, car, stalker) = sunk_in_jelly();
        assert!(deaths_over(&mut app, 1.0).is_empty());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyF);
        let died = deaths_over(&mut app, 0.1);
        let world = app.world();
        assert!(died.is_empty());
        assert!(world.get::<Driving>(stalker).is_none(), "out");
        assert!(world.get::<Stranded>(car).is_none());
        assert_eq!(
            world.get::<Visibility>(stalker),
            Some(&Visibility::Inherited)
        );
        assert!(
            world.get::<crate::player::Maimed>(stalker).is_some(),
            "maimed"
        );
        let feet = world
            .get::<Transform>(stalker)
            .map_or(Vec3::ZERO, |t| t.translation);
        let car_at = world
            .get::<Transform>(car)
            .map_or(Vec3::ZERO, |t| t.translation);
        assert!(feet.xz().distance(car_at.xz()) > 1.0, "beside the car");
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::KeyF);
        assert!(deaths_over(&mut app, 4.0).is_empty(), "alive on foot");
        assert!(
            app.world().get::<Driving>(stalker).is_none(),
            "not seated again"
        );
    }

    #[test]
    fn a_wrecked_car_is_a_hidden_placeholder_without_seat_or_collider() {
        let mut app = wreck_app();
        let (car, _) = crewed_car(&mut app, Vec2::new(-300.0, 0.0), 0.0);
        strike(
            &mut app,
            car,
            AnomalyKind::MosquitoBald,
            Vec3::new(-300.0, 0.0, 1.0),
        );
        app.update();
        let world = app.world();
        assert!(world.get::<Wrecked>(car).is_some());
        assert_eq!(world.get::<Visibility>(car), Some(&Visibility::Hidden));
        assert!(world.get::<Seat>(car).is_none() && world.get::<Collider>(car).is_none());
        assert!(
            world.get::<Recoverable>(car).is_none(),
            "no rescue lifts a wreck"
        );
        assert_eq!(count::<Wreck>(&mut app), 1);
        assert_eq!(count::<Vehicle>(&mut app), 1);
    }

    #[test]
    fn one_car_and_one_wreck_through_saves_deaths_and_loads() {
        let mut app = wreck_app();
        let (car, _) = crewed_car(&mut app, Vec2::new(-300.0, 0.0), 0.0);
        // The yard car's root carries the model scale, as `spawn_vehicle` gives it.
        if let Some(mut pose) = app.world_mut().get_mut::<Transform>(car) {
            pose.scale = Vec3::splat(5.2);
        }
        let snapshot = |app: &App| {
            let world = app.world();
            (
                *world.resource::<Fleet>(),
                world.resource::<WreckLog>().clone(),
            )
        };
        let load = |app: &mut App, (fleet, log): (Fleet, WreckLog)| {
            // As `apply_load` and then `restore_progress` do it.
            app.insert_resource(SavedProgress(progress_sample()));
            app.world_mut().write_message(Respawn);
            app.insert_resource(fleet).insert_resource(log);
            app.update();
            app.world_mut().remove_resource::<SavedProgress>();
            app.update();
        };
        let die = |app: &mut App| {
            app.world_mut().write_message(Respawn);
            app.update();
            app.update();
        };
        let check = |app: &mut App, wrecked: bool, step: &str| {
            assert_eq!(count::<Vehicle>(app), 1, "{step}: one car");
            assert_eq!(count::<Wreck>(app), 1, "{step}: one wreck");
            let world = app.world();
            assert_eq!(world.get::<Wrecked>(car).is_some(), wrecked, "{step}");
            assert_eq!(world.get::<Seat>(car).is_none(), wrecked, "{step}");
        };
        strike(
            &mut app,
            car,
            AnomalyKind::MosquitoBald,
            Vec3::new(-300.0, 0.0, 1.0),
        );
        app.update();
        check(&mut app, true, "wrecked");
        let wrecked = snapshot(&app);
        let taken_at = app.world().get::<Transform>(car).copied();

        load(&mut app, wrecked.clone());
        check(&mut app, true, "a load is no hangar respawn");
        assert_eq!(app.world().get::<Transform>(car).copied(), taken_at);

        die(&mut app);
        check(&mut app, false, "the hangar replaced it");
        let yard = parked_car(app.world().resource::<Terrain>());
        let replaced_pose = app.world().get::<Transform>(car).copied();
        assert_eq!(
            replaced_pose.map(|p| (p.translation, p.rotation)),
            Some((yard.translation, yard.rotation))
        );
        assert_eq!(
            replaced_pose.map(|p| p.scale),
            Some(Vec3::splat(5.2)),
            "the car keeps its model scale"
        );
        let replaced = snapshot(&app);

        load(&mut app, wrecked);
        check(&mut app, true, "a save from before the replacement");
        load(&mut app, replaced);
        check(&mut app, false, "a save from after it");
        die(&mut app);
        check(&mut app, false, "a whole car is not replaced");
    }

    #[test]
    fn a_save_without_the_wreck_takes_it_away_and_one_with_another_swaps_it() {
        let mut app = wreck_app();
        app.insert_resource(WreckLog::default());
        let mut log = WreckLog::default();
        log.insert(sample_wreck(4));
        app.insert_resource(log.clone());
        app.update();
        app.update();
        assert_eq!(count::<Wreck>(&mut app), 1);
        let mut other = WreckLog::default();
        other.insert(WreckRecord {
            seed: 99,
            ..sample_wreck(4)
        });
        app.insert_resource(other);
        app.update();
        app.update();
        let seeds: Vec<u64> = app
            .world_mut()
            .query::<&Wreck>()
            .iter(app.world())
            .map(|wreck| wreck.0.seed)
            .collect();
        assert_eq!(
            seeds,
            vec![99],
            "the same id from another save is another wreck"
        );
        app.insert_resource(WreckLog::default());
        app.update();
        assert_eq!(count::<Wreck>(&mut app), 0);
    }

    /// A strip of quads along z, one meter wide, `length` long.
    fn strip(length: usize) -> Mesh {
        let mut positions = Vec::new();
        let mut indices = Vec::new();
        for i in 0..=length {
            let z = i as f32 - length as f32 / 2.0;
            positions.push([-0.5, 1.0, z]);
            positions.push([0.5, 1.0, z]);
        }
        for i in 0..length as u32 {
            let k = i * 2;
            indices.extend([k, k + 2, k + 1, k + 1, k + 2, k + 3]);
        }
        let normals = vec![[0.0, 1.0, 0.0]; positions.len()];
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_indices(Indices::U32(indices))
    }

    fn positions(app: &App, mesh: &Handle<Mesh>) -> Vec<Vec3> {
        app.world()
            .resource::<Assets<Mesh>>()
            .get(mesh)
            .and_then(VertexData::from_mesh)
            .map(|data| data.positions)
            .unwrap_or_default()
    }

    /// Run the same systems that turn a spawned wreck scene into its mesh.
    fn visual_app() -> App {
        let mut app = wreck_app();
        app.add_systems(
            Update,
            (build_wrecks, crumple_wrecks).chain().after(sync_wrecks),
        );
        app
    }

    fn load_wreck(app: &mut App, line: &str) {
        let save = format!(
            "roadside-picnic progress 1\nhours 12\nstalker 0 0 0\ncar 0 0 0 0\n{line}\nsurveyed 0\n"
        );
        let progress = crate::save::Progress::from_text(&save).expect("a valid save");
        assert_eq!(progress.wrecks.records().len(), 1);
        app.insert_resource(progress.wrecks);
        app.update();
    }

    /// Give the spawned model a small hull and deliver Bevy's scene-ready event.
    fn ready_visual_mesh(app: &mut App) -> (Entity, Entity, Handle<Mesh>) {
        let root = app
            .world_mut()
            .query_filtered::<Entity, With<Wreck>>()
            .single(app.world())
            .expect("one wreck");
        let model = app.world().get::<Children>(root).expect("the model")[0];
        let source = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .add(Mesh::from(Cuboid::new(0.5, 0.5, 1.0)));
        let mesh = app
            .world_mut()
            .spawn((
                Mesh3d(source.clone()),
                Transform::from_xyz(0.0, 0.25, 0.0),
                ChildOf(model),
            ))
            .id();
        let instance_id = WorldInstanceSpawner::default().spawn(Handle::<WorldAsset>::default());
        app.world_mut().trigger(WorldInstanceReady {
            entity: model,
            instance_id,
        });
        app.update();
        (root, mesh, source)
    }

    fn rendered_colors(app: &App, entity: Entity) -> Vec<[f32; 4]> {
        let handle = &app.world().get::<Mesh3d>(entity).expect("mesh").0;
        let mesh = app
            .world()
            .resource::<Assets<Mesh>>()
            .get(handle)
            .expect("rendered mesh");
        match mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
            Some(VertexAttributeValues::Float32x4(colors)) => colors.clone(),
            _ => panic!("the rendered wreck must have scorch colors"),
        }
    }

    #[test]
    fn wreck_kind_visuals_saved_heat_and_lightning_scorch_the_visible_mesh() {
        for hull in ["car", "carrier"] {
            let mut shades = Vec::new();
            for kind in ["heat", "lightning"] {
                let mut app = visual_app();
                load_wreck(&mut app, &format!("wreck 1 {hull} {kind} 999 7 0 0 0 1 0"));
                let (_, mesh, source) = ready_visual_mesh(&mut app);
                let colors = rendered_colors(&app, mesh);
                let source_mesh = app
                    .world()
                    .resource::<Assets<Mesh>>()
                    .get(&source)
                    .expect("source");
                assert_eq!(colors.len(), source_mesh.count_vertices());
                assert!(!source_mesh.contains_attribute(Mesh::ATTRIBUTE_COLOR));
                assert!(colors.iter().all(|color| color[0] < 1.0 && color[3] == 1.0));
                assert!(colors.iter().any(|color| color[0] < 0.75), "{kind} is dark");
                shades.push(colors);
            }
            assert!(
                shades[1]
                    .iter()
                    .zip(&shades[0])
                    .all(|(lightning, heat)| lightning[0] < heat[0]),
                "the saved kind selects the stronger lightning scorch for the {hull}"
            );
        }
    }

    /// The look lane the wreck's model got when its scene was ready, if any.
    fn look_of(app: &mut App) -> Option<WreckLook> {
        let (root, ..) = ready_visual_mesh(app);
        let model = app.world().get::<Children>(root).expect("the model")[0];
        app.world().get::<WreckLook>(model).copied()
    }

    #[test]
    fn a_scorched_wreck_carries_its_burn_look() {
        for (kind, least, span) in [("lightning", 0.7, 0.3), ("heat", 0.4, 0.4)] {
            let mut app = visual_app();
            load_wreck(&mut app, &format!("wreck 1 car {kind} 999 7 5 -3 0 6 -3"));
            let ground = app
                .world()
                .resource::<Terrain>()
                .mesh_height_at(Vec2::new(5.0, -3.0));
            let lane = look_of(&mut app).expect("a scorched wreck has a look").0;
            let severity = gt_vfx::unit(mix(7));
            assert_eq!(lane.x, 1.0, "{kind} scorches");
            assert!(
                (lane.y - (least + span * severity)).abs() < 1e-6,
                "{kind}: the bend's own amount"
            );
            assert!(
                (0.0..1.0).contains(&lane.z),
                "{kind}: the wreck's own number"
            );
            assert_ne!(lane.z, severity, "{kind}: not the bend's severity");
            assert_eq!(lane.w, ground, "{kind}: the ground under the hull");
        }
    }

    #[test]
    fn a_wreck_in_the_jelly_carries_its_etch_look() {
        let mut app = visual_app();
        load_wreck(&mut app, "wreck 1 car jelly 999 7 0 0 0 1 0");
        let lane = look_of(&mut app).expect("the jelly etches").0;
        assert_eq!(lane.x, 2.0);
        assert_eq!(lane.y, 0.5, "the sag the jelly settles a hull by");
    }

    #[test]
    fn a_wreck_the_other_anomalies_took_shows_no_look() {
        for kind in ["bald", "grinder", "ghost"] {
            let mut app = visual_app();
            load_wreck(&mut app, &format!("wreck 1 car {kind} 999 7 0 0 0 1 0"));
            assert_eq!(look_of(&mut app), None, "{kind} leaves the paint as it was");
        }
    }

    #[test]
    fn wreck_kind_visuals_fresh_heat_and_lightning_scorch_when_the_mesh_is_ready() {
        for kind in [AnomalyKind::HeatPatch, AnomalyKind::Lightning] {
            let mut app = visual_app();
            let (car, _) = crewed_car(&mut app, Vec2::ZERO, 0.0);
            strike(&mut app, car, kind, Vec3::X);
            let (_, mesh, source) = ready_visual_mesh(&mut app);
            let colors = rendered_colors(&app, mesh);
            assert!(colors.iter().any(|color| color[0] < 0.9), "{kind:?}");
            assert!(
                !app.world()
                    .resource::<Assets<Mesh>>()
                    .get(&source)
                    .expect("source")
                    .contains_attribute(Mesh::ATTRIBUTE_COLOR)
            );
        }
    }

    #[test]
    fn wreck_kind_visuals_a_saved_ghost_bends_the_carrier_without_overturning_it() {
        let mut app = visual_app();
        load_wreck(&mut app, "wreck 1 carrier ghost 999 7 0 0 0 3 0");
        let (root, mesh, source) = ready_visual_mesh(&mut app);
        let rendered = app.world().get::<Mesh3d>(mesh).expect("mesh").0.clone();
        let original = positions(&app, &source);
        let bent = positions(&app, &rendered);
        let pose = app.world().get::<Transform>(root).expect("wreck pose");
        assert!((pose.rotation * Vec3::Y).dot(Vec3::Y) > 0.999);
        assert!(
            bent.iter()
                .zip(&original)
                .any(|(bent, original)| bent.distance(*original) * pose.scale.x > 0.2),
            "the carrier must be visibly bent, not an intact upright model"
        );
        assert!(
            original
                .iter()
                .zip(&bent)
                .filter(|(original, _)| original.y < 0.0)
                .all(|(original, bent)| original.distance(*bent) < 1e-5),
            "the bottom of the hull stays on its tracks"
        );
        assert_eq!(
            positions(&app, &source),
            original,
            "the live carrier's shared source stays intact"
        );
    }

    #[test]
    fn wreck_kind_visuals_a_fresh_ghost_carrier_settles_bent() {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;

        let mut app = visual_app();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            250,
        )));
        let pose = Transform::from_scale(Vec3::splat(7.0));
        let carrier = app
            .world_mut()
            .spawn((pose, GlobalTransform::from(pose), Seat::new(Vec2::ONE, 2.0)))
            .id();
        app.world_mut().write_message(HullStruck {
            vehicle: carrier,
            hull: HullKind::Carrier,
            effect: HullEffect::Wreck,
            kind: AnomalyKind::MerryGhost,
            index: 999,
            center: Vec3::X * 3.0,
            seed: 7,
        });
        app.update();
        let (root, mesh, source) = ready_visual_mesh(&mut app);
        for _ in 0..8 {
            app.update();
        }
        assert!(app.world().get::<Crumpling>(root).is_none());
        let rendered = app.world().get::<Mesh3d>(mesh).expect("mesh").0.clone();
        let original = positions(&app, &source);
        let bent = positions(&app, &rendered);
        assert!(
            bent.iter()
                .zip(&original)
                .any(|(bent, original)| bent.distance(*original) * 7.0 > 0.2),
            "the fresh carrier remains bent once the wreck settles"
        );
    }

    #[test]
    fn wreck_kind_visuals_the_ghost_still_flips_the_car_and_galosh() {
        for hull in ["car", "galosh"] {
            let mut app = visual_app();
            load_wreck(&mut app, &format!("wreck 1 {hull} ghost 999 7 0 0 0 3 0"));
            let (root, mesh, source) = ready_visual_mesh(&mut app);
            let pose = app.world().get::<Transform>(root).expect("wreck pose");
            assert!((pose.rotation * Vec3::Y).dot(Vec3::NEG_Y) > 0.999);
            assert_eq!(
                app.world().get::<Mesh3d>(mesh).map(|mesh| &mesh.0),
                Some(&source),
                "{hull} flips rigidly rather than bending"
            );
        }
    }

    #[test]
    fn wreck_kind_visuals_sliced_scorch_keeps_colors_for_every_vertex() {
        let mut meshes = Assets::<Mesh>::default();
        let source = meshes.add(strip(40));
        let deformation = Deformation::Scorch {
            amount: 0.8,
            seed: 7,
        };
        let to_hull = Affine3A::from_translation(Vec3::new(0.2, 0.0, 0.1));
        let mut shapes = WreckShapes::default();
        let mut bending = MeshBend::start(
            Entity::PLACEHOLDER,
            Bend {
                source: source.id(),
                deformation,
                to_hull,
            },
            0,
            &meshes,
            &mut shapes,
        )
        .expect("the strip has CPU data");
        while !bending.finished() {
            bending.step(7);
        }
        let bent = bending
            .finish(&mut meshes, &mut shapes)
            .expect("the strip bends");
        let original = meshes.get(&source).expect("source");
        let reference = deformed_mesh(original, &deformation, 1.0, to_hull).expect("scorched");
        let result = meshes.get(&bent.shape).expect("sliced shape");
        assert!(
            result.contains_attribute(Mesh::ATTRIBUTE_COLOR),
            "slicing must retain the generated scorch colors"
        );
        assert_eq!(
            result.attribute(Mesh::ATTRIBUTE_COLOR),
            reference.attribute(Mesh::ATTRIBUTE_COLOR)
        );
        assert!(!original.contains_attribute(Mesh::ATTRIBUTE_COLOR));
    }

    /// Two wrecks bent the same way, each with a mesh entity sharing `source`.
    fn bending_pair(app: &mut App, source: &Handle<Mesh>, fresh: bool) -> [Entity; 2] {
        let deformation = Deformation::Squash {
            footprint: super::super::wreck::Footprint {
                center: Vec2::ZERO,
                radius: 4.5,
            },
            top: 1.5,
            ground: 0.0,
        };
        [0, 1].map(|_| {
            let mesh = app.world_mut().spawn(Mesh3d(source.clone())).id();
            app.world_mut().spawn((
                Wreck(sample_wreck(1)),
                Transform::default(),
                Bending {
                    deformation: Some(deformation),
                    pending: vec![(mesh, Affine3A::IDENTITY)],
                    current: None,
                    keyframes: usize::from(fresh),
                    fresh,
                    bent: Vec::new(),
                    top: 1.0,
                },
            ));
            mesh
        })
    }

    #[test]
    fn identical_wrecks_share_one_bent_mesh_and_leave_the_source_alone() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .insert_resource(Terrain::new())
            .init_resource::<WreckShapes>()
            .add_systems(Update, build_wrecks);
        let source = app.world_mut().resource_mut::<Assets<Mesh>>().add(strip(8));
        let whole = positions(&app, &source);
        let meshes = bending_pair(&mut app, &source, false);
        app.update();
        let shapes: Vec<Handle<Mesh>> = meshes
            .iter()
            .filter_map(|&mesh| app.world().get::<Mesh3d>(mesh).map(|m| m.0.clone()))
            .collect();
        assert_eq!(shapes.len(), 2);
        assert_eq!(shapes[0], shapes[1], "one bent mesh for both");
        assert_ne!(shapes[0], source);
        assert_eq!(positions(&app, &source), whole, "the source is only read");
        let bent = positions(&app, &shapes[0]);
        assert!(
            bent.iter().zip(&whole).any(|(b, w)| b.y < w.y - 0.5),
            "pressed flat"
        );
        assert_eq!(app.world().resource::<WreckShapes>().0.len(), 1);
    }

    #[test]
    fn a_fresh_wreck_crumples_through_morph_targets_then_takes_the_shared_shape() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .insert_resource(Terrain::new())
            .init_resource::<WreckShapes>()
            .add_systems(Update, (build_wrecks, crumple_wrecks).chain());
        let source = app.world_mut().resource_mut::<Assets<Mesh>>().add(strip(8));
        let [mesh, _] = bending_pair(&mut app, &source, true);
        app.update();
        let crumpling = app.world().get::<Mesh3d>(mesh).map(|m| m.0.clone());
        let targets = crumpling
            .as_ref()
            .and_then(|handle| app.world().resource::<Assets<Mesh>>().get(handle))
            .and_then(|mesh| mesh.morph_targets().map(Vec::len));
        assert_eq!(targets, Some(18), "one target (the squash) of 18 vertices");
        assert!(app.world().get::<MeshMorphWeights>(mesh).is_some());
        // The bald presses in 0.6 s; MinimalPlugins' clock runs on real time.
        let start = std::time::Instant::now();
        while app.world().get::<MeshMorphWeights>(mesh).is_some() {
            assert!(start.elapsed().as_secs_f32() < 5.0, "the crumple ends");
            app.update();
        }
        let shape = app.world().get::<Mesh3d>(mesh).map(|m| m.0.clone());
        assert_ne!(shape, crumpling);
        assert_eq!(app.world().resource::<WreckShapes>().0.len(), 1);
    }

    #[test]
    fn a_fresh_wreck_too_big_for_morph_targets_falls_already_bent() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .insert_resource(Terrain::new())
            .init_resource::<WreckShapes>()
            .add_systems(Update, build_wrecks);
        let source = app.world_mut().resource_mut::<Assets<Mesh>>().add(strip(8));
        let [mesh, _] = bending_pair(&mut app, &source, true);
        for mut bending in app
            .world_mut()
            .query::<&mut Bending>()
            .iter_mut(app.world_mut())
        {
            bending.keyframes = 0;
        }
        app.update();
        let mut falling = app.world_mut().query_filtered::<(), With<Crumpling>>();
        assert!(falling.iter(app.world()).next().is_some(), "it still falls");
        let shape = app.world().get::<Mesh3d>(mesh).map(|m| m.0.clone());
        assert_ne!(shape, Some(source), "the bent shape from the first frame");
        assert!(app.world().get::<MeshMorphWeights>(mesh).is_none());
    }

    #[test]
    fn an_overturned_hull_rests_on_its_middle_not_on_a_fin_at_its_end() {
        // A 6 m hull, 1 m deep, with a 2.5 m fin at its stern.
        let points = [
            Vec3::new(0.0, 0.0, -3.0),
            Vec3::new(0.0, 1.0, -1.0),
            Vec3::new(0.0, 1.0, 1.0),
            Vec3::new(0.0, 0.0, 3.0),
            Vec3::new(0.0, 2.5, 2.9),
        ];
        let hull = Hull {
            min: Vec3::new(0.0, 0.0, -3.0),
            max: Vec3::new(0.0, 2.5, 3.0),
        };
        assert_eq!(middle_top(&points, hull), 1.0);
    }

    #[test]
    fn keyframe_weights_hand_the_mesh_from_one_keyframe_to_the_next() {
        assert_eq!(keyframe_weights(0.0, 1), vec![0.0]);
        assert_eq!(keyframe_weights(0.25, 1), vec![0.25]);
        assert_eq!(keyframe_weights(1.0, 4), vec![0.0, 0.0, 0.0, 1.0]);
        assert_eq!(keyframe_weights(0.375, 4), vec![0.5, 0.5, 0.0, 0.0]);
        for step in 0..=40 {
            let weights = keyframe_weights(step as f32 / 40.0, 8);
            let total: f32 = weights.iter().sum();
            assert!(total <= 1.0 + 1e-5 && weights.iter().filter(|&&w| w > 0.0).count() <= 2);
        }
    }

    #[test]
    fn a_twist_gets_keyframes_within_the_morph_limit_or_none() {
        let twist = Deformation::Twist {
            origin: Vec3::ZERO,
            axis: Vec3::Z,
            len: 4.0,
            turns: 1.2,
        };
        // The car's largest mesh; the carrier's body.
        assert_eq!(keyframes(&twist, 6_893), TWIST_KEYFRAMES.1);
        assert_eq!(keyframes(&twist, 167_997), 0, "the carrier lands wrung");
        let biggest = MORPH_COMPONENTS / MorphAttributes::COMPONENT_COUNT;
        assert_eq!(keyframes(&twist, biggest / 7), 7);
        let sag = Deformation::Sag {
            center: Vec3::ZERO,
            depth: 0.5,
        };
        assert_eq!(keyframes(&sag, 167_997), 1);
        assert_eq!(keyframes(&sag, biggest + 1), 0);
    }

    #[test]
    fn a_shape_already_bent_costs_a_loaded_wreck_no_bending() {
        let mut meshes = Assets::<Mesh>::default();
        let source = meshes.add(strip(8));
        let bend = || Bend {
            source: source.id(),
            deformation: Deformation::Sag {
                center: Vec3::ZERO,
                depth: 0.5,
            },
            to_hull: Affine3A::IDENTITY,
        };
        let mut shapes = WreckShapes::default();
        let mut first = MeshBend::start(Entity::PLACEHOLDER, bend(), 0, &meshes, &mut shapes)
            .expect("the strip has CPU data");
        first.step(BEND_BUDGET);
        let shape = first
            .finish(&mut meshes, &mut shapes)
            .map(|bent| bent.shape);
        let mut second = MeshBend::start(Entity::PLACEHOLDER, bend(), 0, &meshes, &mut shapes)
            .expect("the strip has CPU data");
        assert!(second.finished());
        assert_eq!(second.step(BEND_BUDGET), 0, "nothing left to bend");
        let again = second
            .finish(&mut meshes, &mut shapes)
            .map(|bent| bent.shape);
        assert_eq!(again, shape);
    }

    #[test]
    fn bending_a_slice_at_a_time_gives_the_one_pass_shape() {
        let mut meshes = Assets::<Mesh>::default();
        let source = meshes.add(strip(40));
        let deformation = Deformation::Twist {
            origin: Vec3::new(0.0, 1.0, -20.0),
            axis: Vec3::Z,
            len: 40.0,
            turns: 1.3,
        };
        let to_hull = Affine3A::from_translation(Vec3::new(0.2, 0.0, 0.1));
        let bend = Bend {
            source: source.id(),
            deformation,
            to_hull,
        };
        let mut shapes = WreckShapes::default();
        let mut bending = MeshBend::start(Entity::PLACEHOLDER, bend, 6, &meshes, &mut shapes)
            .expect("the strip has CPU data");
        let mut steps = 0;
        while !bending.finished() {
            bending.step(7);
            steps += 1;
        }
        assert_eq!(steps, 7 * 12, "82 vertices, 7 a step, 7 passes");
        let bent = bending
            .finish(&mut meshes, &mut shapes)
            .expect("the strip bends");
        let whole = meshes.get(&source).expect("the source");
        let one_pass = deformed_mesh(whole, &deformation, 1.0, to_hull).expect("it bends");
        let read = |mesh: &Mesh| VertexData::from_mesh(mesh).expect("CPU data");
        let sliced = read(meshes.get(&bent.shape).expect("the shape"));
        assert_eq!(sliced.positions, read(&one_pass).positions);
        assert_eq!(sliced.normals, read(&one_pass).normals);
        let crumpling = bent.crumpling.as_ref().expect("a fresh twist crumples");
        let targets = meshes
            .get(&crumpling.0)
            .and_then(|mesh| mesh.morph_targets().cloned())
            .unwrap_or_default();
        assert_eq!((targets.len(), crumpling.1), (82 * 6, 6));
        let last = &targets[82 * 5..];
        let whole = read(whole);
        for (i, target) in last.iter().enumerate() {
            let rebuilt = whole.positions[i] + target.position;
            assert!(rebuilt.distance(sliced.positions[i]) < 1e-5, "vertex {i}");
        }
    }

    #[test]
    fn the_log_keeps_the_youngest_wrecks_whatever_the_order() {
        let mut forward = WreckLog::default();
        let mut backward = WreckLog::default();
        for id in 0..20 {
            forward.insert(sample_wreck(id));
            backward.insert(sample_wreck(19 - id));
        }
        assert_eq!(forward, backward);
        let ids: Vec<u64> = forward.records().iter().map(|r| r.id).collect();
        assert_eq!(ids, (4..20).collect::<Vec<_>>());
        assert_eq!(forward.next_id(), 20);
        assert!(
            !forward.insert(sample_wreck(2)),
            "an evicted wreck stays gone"
        );
        assert!(
            !forward.insert(sample_wreck(9)),
            "a kept wreck is not doubled"
        );
        assert_eq!(WreckLog::default().next_id(), 0);
    }

    #[test]
    // A whirl throws the car and the galosh over; the carrier, too heavy,
    // stays on its tracks, disabled.
    fn a_whirl_lays_the_car_and_galosh_on_their_roofs_and_not_the_carrier() {
        for (hull, overturned) in [
            (HullKind::Car, true),
            (HullKind::Galosh, true),
            (HullKind::Carrier, false),
        ] {
            let record = WreckRecord {
                hull,
                kind: AnomalyKind::MerryGhost,
                ..sample_wreck(1)
            };
            assert_eq!(record.overturned(), overturned, "{hull:?}");
            let bald = WreckRecord {
                kind: AnomalyKind::MosquitoBald,
                ..record
            };
            assert!(!bald.overturned(), "{hull:?} pressed, not overturned");
        }
    }

    #[test]
    fn every_kind_word_reads_back() {
        for kind in AnomalyKind::ALL {
            assert_eq!(kind_from_word(kind_word(kind)), Some(kind));
        }
        assert_eq!(kind_from_word("puddle"), None);
    }
}
