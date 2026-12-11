//! New Harmont's townsfolk: factory and construction workers walking the
//! sidewalks round the town's four blocks, and scientists walking between the
//! plaza and the International Institute, going in at its door and coming back
//! out a while later. They stop now and then, wait for the stalker or a car in
//! their way, and cross the ring street only when no traffic is near. The
//! models are rigged like the guards (`tools/rig_stalker.py`).

use std::time::Duration;

use bevy::camera::visibility::VisibilityRange;
use bevy::ecs::schedule::ScheduleConfigs;
use bevy::ecs::system::ScheduleSystem;
use bevy::gltf::GltfMaterial;
use bevy::pbr::gltf::standard_material_from_gltf_material;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;
use gt_anim::SeenRigs;
use gt_npc::{
    Ends, Npc, NpcMove, NpcState, NpcSystems, PointReached, Route, WalkRoute, WhenBlocked,
};

use crate::assets::{PreloadedAssets, TOWNSFOLK, TOWNSFOLK_FAR};
use crate::player::Player;

use super::collision::{Collider, Pillar, Unclimbable};
use super::places::{Describe, Place};
use super::sites::LANDMARKS;
use super::terrain::{Terrain, lattice_hash, lerp};
use super::town::{AVENUE, PLAZA, STREETS};
use super::{WorldRoot, detail_range, range_scene_meshes, roads};

/// Who a pedestrian is: indexes `TOWNSFOLK` and the tooltip text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Scientist,
    FactoryWorker,
    ConstructionWorker,
}

/// The rigs are 0.977 units tall, like the guards': about 1.8 m.
const MODEL_SCALE: f32 = 1.84;
/// Clip order in the rigs (the exporter sorts them by name), as for the guards.
const IDLE_CLIP: usize = 1;
const WALK_CLIP: usize = 4;
/// Each pedestrian's walking pace lies in this range; the walk clip's own
/// pace is the stalker's 1.8 m/s.
const PACE: (f32, f32) = (1.2, 1.4);
const CLIP_PACE: f32 = 1.8;
const BLEND: Duration = Duration::from_millis(300);
/// The full scan shows within this distance of the camera, the far tier beyond,
/// crossfading over `NEAR_FADE`.
const NEAR: f32 = 35.0;
const NEAR_FADE: f32 = 5.0;
/// How quickly a pedestrian turns to its heading, per second.
const TURN_RATE: f32 = 5.0;
/// From a street's middle line out to its sidewalk: clear of the lanes 2.5 m
/// either side, inside the 8.5 m paving.
const SIDEWALK: f32 = 7.0;
/// The share of corners where a pedestrian stops a while, and for how long.
const PAUSE_ODDS: f32 = 0.35;
const PAUSE: (f32, f32) = (2.0, 8.0);
/// Seconds a scientist spends inside the Institute.
const INSIDE: (f32, f32) = (30.0, 90.0);
/// The door lies this far past the Institute's entrance toward the building.
const DOOR_IN: f32 = 6.0;
/// A pedestrian's body, and the stalker's, for what each waits for.
const BODY_RADIUS: f32 = 0.5;
const STALKER_RADIUS: f32 = 0.4;
/// Something within this far ahead of a pedestrian's edge stops it, as the
/// stop distance always was: 1.2 m from the centre of a described thing, less
/// the pedestrian's own radius (`gt_npc` measures from its edge).
const WAY: f32 = 1.2;
/// The `gt_npc` tag of a pedestrian: they walk through each other.
const PEDESTRIAN: u32 = 1 << 1;
/// How far a pedestrian arrives within a point of its route: a step lands on it.
const ARRIVAL: f32 = 0.005;
/// A thing this much above or below a pedestrian (a helicopter) is not in the
/// way, nor a vehicle near the crossing.
const LEVEL: f32 = 3.0;
/// A described thing wider than this is no body a pedestrian waits for.
const MAX_MIRRORED: f32 = 100.0;
/// A pedestrian crosses a street only with no vehicle this near the crossing:
/// a sedan cruising at 8 m/s covers it while they walk across.
const CROSSING_CLEAR: f32 = 90.0;
/// Described things wider than this, on the ground, count as vehicles.
const VEHICLE_RADIUS: f32 = 1.5;
pub(crate) const BODY: &[Pillar] = &[Pillar {
    x: 0.0,
    z: 0.0,
    radius: 0.17,
    bottom: 0.0,
    top: 0.98,
}];

/// A walk through town as `gt_npc` walks it, with what the town knows of it:
/// which legs cross a carriageway, and whether the last point is a door.
#[derive(Clone, Debug)]
struct Layout {
    route: Route,
    /// The legs that cross a carriageway, by the index of their far end on the
    /// way up (only there-and-back routes cross).
    crossings: Vec<usize>,
    /// The last point is the Institute's door.
    door: bool,
}

impl Layout {
    /// A route through `points`, which a town route always has well apart.
    fn new(points: &[Vec2], ends: Ends, crossings: Vec<usize>, door: bool) -> Self {
        let points = points.iter().map(|point| point.to_array()).collect();
        Self {
            route: Route::new(points, ends).expect("a town route's legs are longer than 10 cm"),
            crossings,
            door,
        }
    }

    fn looped(&self) -> bool {
        self.route.ends() == Ends::Loop
    }

    fn crosses(&self, a: usize, b: usize) -> bool {
        !self.looped() && a.abs_diff(b) == 1 && self.crossings.contains(&a.max(b))
    }
}

/// The sidewalk round a town block between the streets at `x` and `z`,
/// `SIDEWALK` in from each; `reverse` walks it the other way round.
fn block(x: [f32; 2], z: [f32; 2], reverse: bool) -> Layout {
    let (x0, x1) = (x[0] + SIDEWALK, x[1] - SIDEWALK);
    let (z0, z1) = (z[0] + SIDEWALK, z[1] - SIDEWALK);
    let mut points = vec![
        Vec2::new(x0, z0),
        Vec2::new(x1, z0),
        Vec2::new(x1, z1),
        Vec2::new(x0, z1),
    ];
    if reverse {
        points.reverse();
    }
    Layout::new(&points, Ends::Loop, Vec::new(), false)
}

/// The town's four blocks, between the ring street, the avenue and the
/// boulevard.
fn blocks(reverse: bool) -> [Layout; 4] {
    let x = [AVENUE[0].x, PLAZA.x, AVENUE[1].x];
    let z = [STREETS[1][1].y, PLAZA.y, STREETS[0][1].y];
    [(0, 0), (1, 0), (0, 1), (1, 1)]
        .map(|(i, j)| block([x[i], x[i + 1]], [z[j], z[j + 1]], reverse))
}

/// The Institute's door: a little past its entrance, toward the building.
fn institute_door() -> Vec2 {
    let institute = LANDMARKS[0];
    let entrance = institute.entrance();
    entrance + (institute.center - entrance).normalize() * DOOR_IN
}

/// From the plaza west along the avenue's north sidewalk, across the ring
/// street, beside the Institute road (on the town's side, never crossing it)
/// and up the Institute's drive to its door.
fn institute_route() -> Layout {
    let kerb = Vec2::new(AVENUE[0].x + SIDEWALK, PLAZA.y + SIDEWALK);
    let road = roads::INSTITUTE.x + SIDEWALK;
    let points = [
        PLAZA + Vec2::new(-SIDEWALK, SIDEWALK),
        kerb,
        kerb - Vec2::X * 2.0 * SIDEWALK,
        Vec2::new(road, PLAZA.y + SIDEWALK),
        Vec2::new(road, roads::INSTITUTE.y - SIDEWALK),
        LANDMARKS[0].entrance(),
        institute_door(),
    ];
    Layout::new(&points, Ends::BackAndForth, vec![2], true)
}

/// Where a pedestrian walks: one of the blocks (either way round), or to the
/// Institute and back.
#[derive(Clone, Copy)]
enum Walk {
    Block(usize, bool),
    Institute,
}

impl Walk {
    fn layout(self) -> Layout {
        match self {
            Walk::Block(i, reverse) => blocks(reverse)[i % 4].clone(),
            Walk::Institute => institute_route(),
        }
    }
}

/// Every pedestrian: who, where, how far along and which way they start.
/// One scientist starts at the Institute's door and comes out after a while.
const WALKERS: [(Role, Walk, f32, bool); 15] = [
    (Role::Scientist, Walk::Institute, 0.1, true),
    (Role::Scientist, Walk::Institute, 0.55, true),
    (Role::Scientist, Walk::Institute, 0.35, false),
    (Role::Scientist, Walk::Institute, 1.0, true),
    (Role::Scientist, Walk::Block(2, true), 0.3, true),
    (Role::FactoryWorker, Walk::Block(0, false), 0.1, true),
    (Role::FactoryWorker, Walk::Block(1, true), 0.6, true),
    (Role::FactoryWorker, Walk::Block(2, false), 0.8, true),
    (Role::FactoryWorker, Walk::Block(3, true), 0.2, true),
    (Role::FactoryWorker, Walk::Block(3, false), 0.5, true),
    (Role::ConstructionWorker, Walk::Block(0, true), 0.6, true),
    (Role::ConstructionWorker, Walk::Block(1, false), 0.15, true),
    (Role::ConstructionWorker, Walk::Block(2, true), 0.75, true),
    (Role::ConstructionWorker, Walk::Block(3, false), 0.9, true),
    (Role::ConstructionWorker, Walk::Block(0, false), 0.4, true),
];

/// A townsperson walking their route: what the town adds to the `gt_npc`
/// walker it is (its `Npc`, `Body` and `WalkRoute`).
#[derive(Component, Debug)]
#[require(Unclimbable)]
pub(crate) struct Pedestrian {
    role: Role,
    layout: Layout,
    pace: f32,
    /// Its own seed, and the corners turned, for the pauses.
    seed: i32,
    corners: i32,
    /// Standing a pause (a corner's or the Institute's) from the frame it was
    /// rolled: `gt_npc` has walked a step on by then, which the step stands in.
    pausing: bool,
    /// Pausing inside the Institute: hidden.
    inside: bool,
    /// Held at a kerb for traffic.
    held: bool,
}

impl Pedestrian {
    /// The pedestrian, its walk, how it is steered and where it starts.
    fn new(
        index: usize,
        role: Role,
        walk: Walk,
        fraction: f32,
        up: bool,
    ) -> (Self, WalkRoute, Npc, Vec2) {
        let layout = walk.layout();
        let (mut route, at) = WalkRoute::part_way(layout.route.clone(), fraction);
        if !up {
            route.turn_back();
        }
        let route = route.when_blocked(WhenBlocked::WaitOn);
        let seed = index as i32;
        let pace = lerp(PACE.0, PACE.1, lattice_hash(seed, 0, 0x70C5));
        let pedestrian = Self {
            role,
            layout,
            pace,
            seed,
            corners: 0,
            pausing: false,
            inside: false,
            held: false,
        };
        let npc = Npc {
            arrival: Some(ARRIVAL),
            stop_gap: WAY - BODY_RADIUS,
            // WaitOn covers continuous blockage, not the stuck clock.
            stuck_s: f32::MAX,
            ignores: PEDESTRIAN,
            way_height: Some(LEVEL),
            ..Npc::new(pace, pace)
        };
        (pedestrian, route, npc, Vec2::from_array(at))
    }

    /// Moving its legs: walking, not standing a pause.
    fn walking(&self, state: NpcState) -> bool {
        state == NpcState::Walking && !self.pausing
    }

    /// The walk clip runs at their pace; the idle one as it is.
    fn clip_speed(&self, state: NpcState) -> f32 {
        if self.walking(state) {
            self.pace / CLIP_PACE
        } else {
            1.0
        }
    }

    /// At the kerb of a street it is about to cross: the middle of the crossing.
    fn crossing_ahead(&self, walk: &WalkRoute, at: Vec2) -> Option<Vec2> {
        let from = walk.last_left()?;
        let to = walk.next_point();
        let points = self.layout.route.points();
        let (kerb, target) = (Vec2::from_array(points[from]), Vec2::from_array(points[to]));
        (self.layout.crosses(from, to) && at.distance(kerb) < 0.5).then(|| kerb.lerp(target, 0.5))
    }

    /// Reached its waypoint: goes in at the Institute's door, or perhaps
    /// stops a while.
    fn arrive(&mut self, walk: &mut WalkRoute, index: usize) {
        self.corners += 1;
        let roll = |salt| lattice_hash(self.seed, self.corners, salt);
        let at_door = self.layout.door && index == self.layout.route.points().len() - 1;
        if at_door {
            self.pausing = true;
            self.inside = true;
            walk.pause(lerp(INSIDE.0, INSIDE.1, roll(0x1D51)));
        } else if roll(0x9A05) < PAUSE_ODDS {
            self.pausing = true;
            walk.pause(lerp(PAUSE.0, PAUSE.1, roll(0x51E7)));
        }
    }
}

/// A vehicle (anything described wider than a person, on the ground) is near
/// the crossing at `crossing`.
fn traffic_near(crossing: Vec3, others: impl IntoIterator<Item = (Vec3, f32)>) -> bool {
    others.into_iter().any(|(other, radius)| {
        radius > VEHICLE_RADIUS
            && (other.y - crossing.y).abs() < LEVEL
            && other.xz().distance(crossing.xz()) < CROSSING_CLEAR
    })
}

fn heading(direction: Vec2) -> Quat {
    // The rigs face +Z.
    Quat::from_rotation_y(direction.x.atan2(direction.y))
}

/// What a role looks and moves like: its animation graph with the idle and
/// walk nodes, and the near model's material, which the far tier borrows
/// (`source` as loaded, `paint` made from it once on entering the game; both
/// tiers then show the same texture images).
struct Look {
    graph: Handle<AnimationGraph>,
    idle: AnimationNodeIndex,
    walk: AnimationNodeIndex,
    source: Handle<GltfMaterial>,
    paint: Handle<StandardMaterial>,
}

/// Each role's look, indexed by role.
#[derive(Resource)]
pub(super) struct TownsfolkLooks(Vec<Look>);

/// Marks a pedestrian's far-tier model.
#[derive(Component)]
pub(super) struct FarTier;

/// The animation player inside a pedestrian's near model, and whether it shows
/// walking. It leads: the far model's player copies it.
#[derive(Component)]
pub(super) struct TownsfolkAnimator {
    pedestrian: Entity,
    walking: bool,
}

/// The animation player inside a pedestrian's far model.
#[derive(Component)]
pub(super) struct FarAnimator {
    pedestrian: Entity,
}

pub(super) fn preload_townsfolk(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut preloaded: ResMut<PreloadedAssets>,
) {
    let looks = TOWNSFOLK
        .iter()
        .zip(TOWNSFOLK_FAR)
        .map(|(&near, far)| {
            // Both tiers share one skeleton, so the near model's clips drive both.
            let clips = [IDLE_CLIP, WALK_CLIP].map(|i| {
                server.load::<AnimationClip>(GltfAssetLabel::Animation(i).from_asset(near))
            });
            preloaded
                .0
                .extend(clips.iter().cloned().map(Handle::untyped));
            for path in [near, far] {
                let scene = GltfAssetLabel::Scene(0).from_asset(path);
                preloaded.0.push(server.load::<WorldAsset>(scene).untyped());
            }
            let (graph, nodes) = AnimationGraph::from_clips(clips);
            let paint = GltfAssetLabel::Material {
                index: 0,
                is_scale_inverted: false,
            };
            let source = server.load(paint.from_asset(near));
            preloaded.0.push(source.clone().untyped());
            Look {
                graph: graphs.add(graph),
                idle: nodes[0],
                walk: nodes[1],
                source,
                paint: Handle::default(),
            }
        })
        .collect();
    commands.insert_resource(TownsfolkLooks(looks));
}

/// Spawns the walkers, each showing the full scan within `NEAR` of the camera
/// and the light far tier beyond it.
pub(super) fn spawn_townsfolk(
    mut commands: Commands,
    server: Res<AssetServer>,
    terrain: Res<Terrain>,
    mut looks: ResMut<TownsfolkLooks>,
    sources: Res<Assets<GltfMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for look in &mut looks.0 {
        let source = sources
            .get(&look.source)
            .expect("the townsfolk materials finish preloading before the Zone opens");
        look.paint = materials.add(standard_material_from_gltf_material(source));
    }
    let near = VisibilityRange {
        end_margin: NEAR..NEAR + NEAR_FADE,
        use_aabb: true,
        ..default()
    };
    let far = VisibilityRange {
        start_margin: near.end_margin.clone(),
        ..detail_range(150.0, 20.0)
    };
    let roots = spawn_pedestrians(&mut commands, &terrain);
    for (root, (role, ..)) in roots.into_iter().zip(WALKERS) {
        let model = |path: &'static str, range: &VisibilityRange| {
            (
                ChildOf(root),
                WorldAssetRoot(server.load(GltfAssetLabel::Scene(0).from_asset(path))),
                Transform::default(),
                Visibility::default(),
                range.clone(),
            )
        };
        commands
            .spawn(model(TOWNSFOLK[role as usize], &near))
            .observe(range_scene_meshes)
            .observe(attach_townsfolk_animator);
        commands
            .spawn((model(TOWNSFOLK_FAR[role as usize], &far), FarTier))
            .observe(range_scene_meshes)
            .observe(attach_townsfolk_animator)
            .observe(share_near_paint);
    }
}

/// Spawns the 15 pedestrians' roots, in `WALKERS` order, with everything the
/// walk reads and no model: the seam the golden trace (`townsfolk_trace.rs`)
/// shares with `spawn_townsfolk`, which dresses each root in its models.
fn spawn_pedestrians(commands: &mut Commands, terrain: &Terrain) -> Vec<Entity> {
    WALKERS
        .into_iter()
        .enumerate()
        .map(|(i, walker)| spawn_walker(commands, terrain, i, walker))
        .collect()
}

/// Spawns pedestrian number `index`, `walker` as `WALKERS` has it.
fn spawn_walker(
    commands: &mut Commands,
    terrain: &Terrain,
    index: usize,
    (role, walk, fraction, up): (Role, Walk, f32, bool),
) -> Entity {
    let (pedestrian, route, npc, at) = Pedestrian::new(index, role, walk, fraction, up);
    let toward = Vec2::from_array(route.route().points()[route.next_point()]);
    let pose = Transform::from_xyz(at.x, terrain.mesh_height_at(at), at.y)
        .with_rotation(heading(toward - at))
        .with_scale(Vec3::splat(MODEL_SCALE));
    commands
        .spawn((
            Name::new("Townsperson"),
            pose,
            GlobalTransform::from(pose),
            Visibility::default(),
            Collider(BODY),
            Describe {
                place: Place::Townsfolk(role),
                radius: BODY_RADIUS,
                height: 1.9,
            },
            gt_npc::Body {
                radius: BODY_RADIUS,
                tags: PEDESTRIAN,
            },
            pedestrian,
            route,
            npc,
            WorldRoot,
        ))
        .id()
}

/// Hooks a pedestrian's rig up to its animation graph once either of its
/// models has spawned.
fn attach_townsfolk_animator(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    looks: Res<TownsfolkLooks>,
    models: Query<(&ChildOf, Has<FarTier>)>,
    pedestrians: Query<(&Pedestrian, &NpcState)>,
    children: Query<&Children>,
    mut players: Query<&mut AnimationPlayer>,
) {
    let Ok((parent, far)) = models.get(ready.entity) else {
        return;
    };
    let owner = parent.parent();
    let Ok((pedestrian, state)) = pedestrians.get(owner) else {
        return;
    };
    let Some(look) = looks.0.get(pedestrian.role as usize) else {
        return;
    };
    for entity in children.iter_descendants(ready.entity) {
        let Ok(mut animation_player) = players.get_mut(entity) else {
            continue;
        };
        let mut rig = commands.entity(entity);
        rig.insert(AnimationGraphHandle(look.graph.clone()));
        if far {
            rig.insert(FarAnimator { pedestrian: owner });
            continue;
        }
        let mut transitions = AnimationTransitions::new();
        let walking = pedestrian.walking(*state);
        transitions
            .play(
                &mut animation_player,
                if walking { look.walk } else { look.idle },
                Duration::ZERO,
            )
            .set_speed(pedestrian.clip_speed(*state))
            .repeat();
        rig.insert((
            transitions,
            TownsfolkAnimator {
                pedestrian: owner,
                walking,
            },
        ));
    }
}

/// Draws a far model with its near model's material: the far GLB carries no
/// textures, so the 4K maps are loaded once per role.
fn share_near_paint(
    ready: On<WorldInstanceReady>,
    looks: Res<TownsfolkLooks>,
    parents: Query<&ChildOf>,
    pedestrians: Query<&Pedestrian>,
    children: Query<&Children>,
    mut paints: Query<&mut MeshMaterial3d<StandardMaterial>>,
) {
    let Some(look) = parents
        .get(ready.entity)
        .and_then(|parent| pedestrians.get(parent.parent()))
        .ok()
        .and_then(|pedestrian| looks.0.get(pedestrian.role as usize))
    else {
        return;
    };
    for entity in children.iter_descendants(ready.entity) {
        if let Ok(mut paint) = paints.get_mut(entity) {
            paint.0 = look.paint.clone();
        }
    }
}

/// A described thing new to the world that no walker owns and has no body yet.
type Unmirrored = (Added<Describe>, Without<gt_npc::Body>, Without<Pedestrian>);

/// Gives what a pedestrian waits for a `gt_npc` body: every described thing
/// that is not a pedestrian (radius 0 or less is a pin, 0.01 m, as it was a
/// disc of the stop distance; over 100 m none stands in a town's way) and the
/// stalker. Pedestrians and the other walkers already have theirs.
pub(super) fn mirror_bodies(
    mut commands: Commands,
    described: Query<(Entity, &Describe), Unmirrored>,
    stalkers: Query<Entity, (Added<Player>, Without<gt_npc::Body>)>,
) {
    for (entity, describe) in &described {
        if describe.radius <= MAX_MIRRORED {
            commands.entity(entity).insert(gt_npc::Body {
                radius: describe.radius.max(0.01),
                tags: 0,
            });
        }
    }
    for stalker in &stalkers {
        commands.entity(stalker).insert(gt_npc::Body {
            radius: STALKER_RADIUS,
            tags: 0,
        });
    }
}

/// Holds a pedestrian at the kerb of a street it is about to cross while a
/// vehicle is near the crossing, and lets it go when none is.
pub(super) fn hold_at_kerbs(
    mut pedestrians: Query<(&mut Pedestrian, &mut WalkRoute, &Transform)>,
    others: Query<(&GlobalTransform, &Describe), Without<Pedestrian>>,
) {
    for (mut pedestrian, mut walk, transform) in &mut pedestrians {
        let at = transform.translation;
        let held = pedestrian
            .crossing_ahead(&walk, at.xz())
            .is_some_and(|middle| {
                let vehicles = others
                    .iter()
                    .map(|(pose, describe)| (pose.translation(), describe.radius));
                traffic_near(middle.extend(at.y).xzy(), vehicles)
            });
        if pedestrian.held != held {
            pedestrian.held = held;
            walk.hold(held);
        }
    }
}

/// Rolls what a pedestrian does at each point it reaches: the door, a pause at
/// a corner. `gt_npc` has walked on a step past it, so the pause starts a
/// frame late.
pub(super) fn note_points(
    mut reached: MessageReader<PointReached>,
    mut pedestrians: Query<(&mut Pedestrian, &mut WalkRoute, &NpcState)>,
) {
    for (mut pedestrian, _, state) in &mut pedestrians {
        if pedestrian.pausing && *state != NpcState::Resting {
            pedestrian.pausing = false;
            pedestrian.inside = false;
        }
    }
    for message in reached.read() {
        if let Ok((mut pedestrian, mut walk, _)) = pedestrians.get_mut(message.npc) {
            pedestrian.arrive(&mut walk, message.index);
        }
    }
}

/// Walks each pedestrian where `gt_npc` steered it this frame, over the
/// rendered ground, turning smoothly toward where they head; one inside the
/// Institute stands facing the way home.
pub(super) fn move_townsfolk(
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut pedestrians: Query<(&Pedestrian, &NpcMove, &NpcState, &WalkRoute, &mut Transform)>,
) {
    let dt = time.delta_secs();
    let turn = 1.0 - (-TURN_RATE * dt).exp();
    for (pedestrian, wanted, state, walk, mut transform) in &mut pedestrians {
        let at = transform.translation.xz();
        if pedestrian.pausing {
            if pedestrian.inside {
                // Comes back out facing the way home.
                let home = Vec2::from_array(walk.route().points()[walk.next_point()]);
                if let Some(direction) = (home - at).try_normalize() {
                    transform.rotation = heading(direction);
                }
            }
            continue;
        }
        let next = at + wanted.velocity * dt;
        if next != at {
            transform.translation = next.extend(terrain.mesh_height_at(next)).xzy();
        }
        let toward = wanted.toward.filter(|_| *state == NpcState::Walking);
        if let Some(direction) = toward.and_then(|toward| (toward - next).try_normalize()) {
            transform.rotation = transform.rotation.slerp(heading(direction), turn);
        }
    }
}

/// Hides a scientist inside the Institute, and their collider with them.
pub(super) fn show_townsfolk(
    mut commands: Commands,
    mut pedestrians: Query<(Entity, &Pedestrian, &mut Visibility)>,
) {
    for (entity, pedestrian, mut visibility) in &mut pedestrians {
        let hidden = *visibility == Visibility::Hidden;
        if pedestrian.inside && !hidden {
            *visibility = Visibility::Hidden;
            commands.entity(entity).remove::<Collider>();
        } else if !pedestrian.inside && hidden {
            *visibility = Visibility::Inherited;
            commands.entity(entity).insert(Collider(BODY));
        }
    }
}

/// What is settled before `gt_npc` steers: who is a body, who is held at a
/// kerb. The golden trace runs it with `walk_systems`.
pub(super) fn hold_systems() -> ScheduleConfigs<ScheduleSystem> {
    (mirror_bodies, hold_at_kerbs).chain().before(NpcSystems)
}

/// What follows the steering, in the order it needs: the points reached, who is
/// hidden, each step. The animators follow it (`world/mod.rs`); the golden
/// trace runs it alone.
pub(super) fn walk_systems() -> ScheduleConfigs<ScheduleSystem> {
    (note_points, show_townsfolk, move_townsfolk)
        .chain()
        .after(NpcSystems)
}

/// Cross-fades each pedestrian between standing and walking, at a stride
/// matching their pace.
pub(super) fn animate_townsfolk(
    looks: Res<TownsfolkLooks>,
    pedestrians: Query<(&Pedestrian, &NpcState)>,
    mut animators: Query<(
        &mut TownsfolkAnimator,
        &mut AnimationPlayer,
        &mut AnimationTransitions,
    )>,
) {
    for (mut animator, mut animation_player, mut transitions) in &mut animators {
        let Ok((pedestrian, state)) = pedestrians.get(animator.pedestrian) else {
            continue;
        };
        let walking = pedestrian.walking(*state);
        if walking == animator.walking {
            continue;
        }
        let Some(look) = looks.0.get(pedestrian.role as usize) else {
            continue;
        };
        transitions
            .play(
                &mut animation_player,
                if walking { look.walk } else { look.idle },
                BLEND,
            )
            .set_speed(pedestrian.clip_speed(*state))
            .repeat();
        animator.walking = walking;
    }
}

/// Keeps each far model's rig in step with its near model's (same clips, times
/// and blend weights), so the crossfade between the tiers never shows two poses.
pub(super) fn follow_near_animators(
    leaders: Query<(&TownsfolkAnimator, &AnimationPlayer)>,
    mut followers: Query<(&FarAnimator, &mut AnimationPlayer), Without<TownsfolkAnimator>>,
) {
    for (follower, mut animation_player) in &mut followers {
        let lead = leaders
            .iter()
            .find(|(leader, _)| leader.pedestrian == follower.pedestrian);
        if let Some((_, lead)) = lead {
            animation_player.clone_from(lead);
        }
    }
}

/// A far model copies its near model's player each frame, so the near rig
/// must keep running while the far one is seen.
pub(crate) fn share_sight_with_leaders(
    leaders: Query<(Entity, &TownsfolkAnimator)>,
    followers: Query<(Entity, &FarAnimator)>,
    mut rigs: ResMut<SeenRigs>,
) {
    for (follower, far) in &followers {
        if !rigs.is_seen(follower) {
            continue;
        }
        let lead = leaders
            .iter()
            .find(|(_, near)| near.pedestrian == far.pedestrian);
        if let Some((leader, _)) = lead {
            rigs.mark_seen(leader);
        }
    }
}

// A child of this module, to read what `Pedestrian` keeps private.
#[cfg(test)]
#[path = "townsfolk_trace.rs"]
mod townsfolk_trace;

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    #[test]
    fn a_seen_far_model_keeps_its_near_rig_running() {
        let mut world = World::new();
        let (seen, unseen) = (world.spawn_empty().id(), world.spawn_empty().id());
        let pair = |world: &mut World, pedestrian| {
            let leader = world
                .spawn(TownsfolkAnimator {
                    pedestrian,
                    walking: true,
                })
                .id();
            let follower = world.spawn(FarAnimator { pedestrian }).id();
            (leader, follower)
        };
        let (leader, follower) = pair(&mut world, seen);
        let (hidden_leader, _) = pair(&mut world, unseen);
        let mut rigs = SeenRigs::default();
        rigs.mark_seen(follower);
        world.insert_resource(rigs);
        world.run_system_cached(share_sight_with_leaders).unwrap();
        let rigs = world.resource::<SeenRigs>();
        assert!(rigs.is_seen(leader));
        assert!(!rigs.is_seen(hidden_leader));
    }
    use crate::world::cordon::in_zone;
    use crate::world::{sites, town, traffic_routes};

    /// Every route's legs, sampled each half meter, with whether the leg
    /// crosses a street and whether it is the drive up to the Institute.
    fn samples(layout: &Layout) -> Vec<(Vec2, bool, bool)> {
        let points: Vec<Vec2> = layout
            .route
            .points()
            .iter()
            .map(|&p| Vec2::from_array(p))
            .collect();
        let n = points.len();
        let last = n - 1;
        let legs = if layout.looped() { n } else { n - 1 };
        (0..legs)
            .flat_map(|a| {
                let b = (a + 1) % n;
                let (from, to) = (points[a], points[b]);
                let steps = (from.distance(to) * 2.0).ceil() as usize;
                let crossing = layout.crosses(a, b);
                let drive = layout.door && b + 1 >= last;
                (0..=steps).map(move |i| (from.lerp(to, i as f32 / steps as f32), crossing, drive))
            })
            .collect()
    }

    fn distance_to_lanes(at: Vec2) -> f32 {
        traffic_routes()
            .into_iter()
            .flat_map(|(points, closed)| {
                let n = points.len();
                let legs = if closed { n } else { n - 1 };
                (0..legs)
                    .map(|i| [points[i], points[(i + 1) % n]])
                    .collect::<Vec<_>>()
            })
            .map(|[a, b]| {
                let along = (b - a).normalize();
                let run = (at - a).dot(along).clamp(0.0, a.distance(b));
                at.distance(a + along * run)
            })
            .fold(f32::INFINITY, f32::min)
    }

    #[test]
    fn routes_keep_to_dry_sidewalks_off_the_carriageway_and_buildings() {
        let terrain = Terrain::new();
        let routes = blocks(false).into_iter().chain([institute_route()]);
        for route in routes {
            for (at, crossing, drive) in samples(&route) {
                assert!(!in_zone(at), "in the Zone at {at}");
                assert_eq!(terrain.water_depth_at(at.x, at.y), 0.0, "wet at {at}");
                assert!(!town::near_building(at, 1.0), "in a building at {at}");
                if !crossing {
                    assert!(distance_to_lanes(at) > 4.0, "in traffic at {at}");
                }
                if route.looped() {
                    assert!(town::contains(at), "out of town at {at}");
                } else if !drive {
                    // Only the drive's last meters enter the Institute's grounds.
                    assert!(
                        !sites::clear_footprint(at, 0.0) || town::paved(at),
                        "on a site at {at}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_scientists_walk_ends_at_the_institute_door() {
        let institute = LANDMARKS[0];
        assert_eq!(
            institute.junction,
            roads::INSTITUTE,
            "the Institute leads LANDMARKS"
        );
        let route = institute_route();
        let points: Vec<Vec2> = route
            .route
            .points()
            .iter()
            .map(|&p| Vec2::from_array(p))
            .collect();
        let door = *points.last().expect("a route has points");
        assert_eq!(door, institute_door());
        assert!(door.distance(institute.entrance()) <= DOOR_IN + 1e-3);
        assert!(door.distance(institute.center) < institute.entrance().distance(institute.center));
        assert!(town::paved(points[0]), "it starts on the plaza");
        // It crosses the ring street once, and no other street.
        let crossings = (1..points.len()).filter(|&b| route.crosses(b - 1, b));
        assert_eq!(crossings.count(), 1);
    }

    /// An app with the walk's real systems and `gt_npc`, no models.
    fn walker_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, gt_npc::NpcPlugin::new()))
            .insert_resource(Terrain::new())
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_nanos(16_666_667),
            ))
            .add_systems(Update, (hold_systems(), walk_systems()));
        app
    }

    /// Pedestrian `WALKERS[index]` alone in `app`.
    fn spawn_one(app: &mut App, index: usize) -> Entity {
        app.world_mut()
            .run_system_once(move |mut commands: Commands, terrain: Res<Terrain>| {
                spawn_walker(&mut commands, &terrain, index, WALKERS[index])
            })
            .expect("a pedestrian spawns")
    }

    /// A described thing of `radius` at `at`, as the game's own are.
    fn put_described(app: &mut App, at: Vec3, radius: f32) -> Entity {
        let describe = Describe {
            place: Place::Vehicle,
            radius,
            height: 2.0,
        };
        let pose = Transform::from_translation(at);
        app.world_mut()
            .spawn((describe, pose, GlobalTransform::from(pose)))
            .id()
    }

    fn state_of(app: &App, walker: Entity) -> NpcState {
        *app.world().get::<NpcState>(walker).expect("a state")
    }

    fn place_of(app: &App, walker: Entity) -> Vec3 {
        app.world()
            .get::<Transform>(walker)
            .expect("a pose")
            .translation
    }

    fn update(app: &mut App, frames: usize) {
        for _ in 0..frames {
            app.update();
        }
    }

    #[test]
    fn every_town_route_builds_as_a_crate_route() {
        for reverse in [false, true] {
            for layout in blocks(reverse) {
                assert_eq!(layout.route.points().len(), 4);
                assert!(layout.looped() && !layout.door);
            }
        }
        let institute = institute_route();
        assert_eq!(institute.route.ends(), Ends::BackAndForth);
        assert!(institute.door);
    }

    #[test]
    fn a_worker_rounds_their_block_pausing_at_some_corners() {
        let mut app = walker_app();
        // More than ten minutes of walking, with a coarser frame than the
        // golden trace. Run the actual town's systems, route and seed.
        let frame = Duration::from_millis(200);
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(frame));
        let walker = spawn_one(&mut app, 5);
        let start = place_of(&app, walker);
        let route = app.world().get::<WalkRoute>(walker).expect("a town route");
        let points = route.route().points().len();
        let seconds = 2.0 * route.route().length() / PACE.0 + 2.0 * points as f32 * PAUSE.1 + 10.0;
        let frames = (seconds / frame.as_secs_f32()).ceil() as usize;

        let mut left_start = false;
        let mut laps = 0;
        let mut paused = false;
        let mut resumed = false;
        let mut previous = start;
        for _ in 0..frames {
            app.update();
            let at = place_of(&app, walker);
            let pedestrian = app.world().get::<Pedestrian>(walker).expect("a worker");
            assert!(!pedestrian.inside);
            if state_of(&app, walker) == NpcState::Resting {
                assert!(pedestrian.pausing, "resting at a corner");
                assert_eq!(at, previous, "stood still during the pause");
                paused = true;
            } else if paused && at != previous {
                resumed = true;
            }
            previous = at;

            let distance = at.xz().distance(start.xz());
            left_start |= distance > 50.0;
            if left_start && distance < 30.0 {
                laps += 1;
                assert!(pedestrian.corners as usize >= laps * points);
                left_start = false;
                if laps == 2 {
                    break;
                }
            }
        }
        assert!(paused && resumed, "never paused and walked on");
        assert_eq!(laps, 2, "did not come round the block twice");
    }

    #[test]
    fn the_mirror_gives_every_described_thing_and_the_player_a_body() {
        let mut world = World::new();
        let described = |radius| Describe {
            place: Place::Vehicle,
            radius,
            height: 1.0,
        };
        let pin = world.spawn(described(0.0)).id();
        let wide = world.spawn(described(3.0)).id();
        let huge = world.spawn(described(150.0)).id();
        let own = gt_npc::Body {
            radius: 7.0,
            tags: 5,
        };
        let kept = world.spawn((described(1.0), own)).id();
        let person = world
            .spawn((
                described(0.5),
                Pedestrian::new(0, Role::Scientist, Walk::Institute, 0.0, true).0,
            ))
            .id();
        let stalker = world.spawn(Player::default()).id();
        world.run_system_once(mirror_bodies).expect("it runs");
        let body = |world: &World, entity| world.get::<gt_npc::Body>(entity).copied();
        assert_eq!(
            body(&world, pin).map(|b| (b.radius, b.tags)),
            Some((0.01, 0))
        );
        assert_eq!(
            body(&world, wide).map(|b| (b.radius, b.tags)),
            Some((3.0, 0))
        );
        assert!(body(&world, huge).is_none(), "none over 100 m");
        assert_eq!(
            body(&world, kept).map(|b| (b.radius, b.tags)),
            Some((7.0, 5))
        );
        assert!(body(&world, person).is_none(), "pedestrians have their own");
        assert_eq!(
            body(&world, stalker).map(|b| b.radius),
            Some(STALKER_RADIUS)
        );
    }

    /// The first walker of a block, walking, and the unit way it faces.
    fn walk_a_block(app: &mut App) -> (Entity, Vec3, Vec3) {
        let walker = spawn_one(app, 5);
        update(app, 2);
        assert_eq!(state_of(app, walker), NpcState::Walking);
        let pose = *app.world().get::<Transform>(walker).expect("a pose");
        (walker, pose.translation, pose.rotation * Vec3::Z)
    }

    #[test]
    fn a_describe_with_no_radius_still_stops_a_pedestrian() {
        let mut app = walker_app();
        let (walker, at, ahead) = walk_a_block(&mut app);
        put_described(&mut app, at + ahead, 0.0);
        update(&mut app, 3);
        assert_eq!(state_of(&app, walker), NpcState::Waiting);
    }

    #[test]
    fn a_pedestrian_stops_as_far_ahead_of_the_stalker_as_before() {
        let mut app = walker_app();
        let (walker, at, ahead) = walk_a_block(&mut app);
        let stalker = Transform::from_translation(at + ahead * 4.0);
        app.world_mut()
            .spawn((Player::default(), stalker, GlobalTransform::from(stalker)));
        update(&mut app, 240);
        assert_eq!(state_of(&app, walker), NpcState::Waiting);
        // 0.4 m for the stalker and 1.2 m, not 2.1 m, from its centre.
        let gap = place_of(&app, walker)
            .xz()
            .distance(stalker.translation.xz());
        assert!((1.55..=1.601).contains(&gap), "stopped {gap} m from them");
    }

    #[test]
    fn a_pedestrian_resumes_its_route_after_intermittent_blockage() {
        let mut app = walker_app();
        let (walker, at, ahead) = walk_a_block(&mut app);
        let blocker = put_described(&mut app, at + ahead, 0.5);
        update(&mut app, 9 * 60);
        assert_eq!(state_of(&app, walker), NpcState::Waiting);
        assert_eq!(place_of(&app, walker), at);

        app.world_mut().despawn(blocker);
        app.update();
        assert_eq!(state_of(&app, walker), NpcState::Walking);
        let advanced = place_of(&app, walker);
        let step = advanced.xz().distance(at.xz());
        // This breaks the continuous wait, but is below the crate's 5 cm
        // progress threshold, so it does not reset the stuck clock.
        assert!(step > 0.0 && step < 0.05, "advanced {step} m");

        let blocker = put_described(&mut app, at + ahead, 0.5);
        update(&mut app, 6 * 60);
        assert!(
            app.world().get::<WalkRoute>(walker).is_some(),
            "lost the route to the stuck clock"
        );
        assert_eq!(state_of(&app, walker), NpcState::Waiting);
        assert_eq!(place_of(&app, walker), advanced);

        app.world_mut().despawn(blocker);
        update(&mut app, 60);
        assert_eq!(state_of(&app, walker), NpcState::Walking);
        assert!(place_of(&app, walker).xz().distance(advanced.xz()) > 1.0);
    }

    #[test]
    fn a_pedestrian_holds_at_the_kerb_while_traffic_is_near_and_crosses_when_clear() {
        let mut app = walker_app();
        // The scientist's start, just past the ring street's kerb, heading for
        // its far side.
        let layout = institute_route();
        let points = layout.route.points();
        let first_leg = Vec2::from_array(points[0]).distance(Vec2::from_array(points[1]));
        let fraction = first_leg / layout.route.length() + 1e-4;
        let walker = app
            .world_mut()
            .run_system_once(move |mut commands: Commands, terrain: Res<Terrain>| {
                let walker = (Role::Scientist, Walk::Institute, fraction, true);
                spawn_walker(&mut commands, &terrain, 0, walker)
            })
            .expect("a pedestrian spawns");
        let middle = Vec2::from_array(points[1]).midpoint(Vec2::from_array(points[2]));
        let height = app.world().resource::<Terrain>().mesh_height_at(middle);
        let sedan = put_described(&mut app, Vec3::new(middle.x + 60.0, height, middle.y), 2.2);
        update(&mut app, 3);
        let kerb = place_of(&app, walker);
        update(&mut app, 120);
        assert_eq!(state_of(&app, walker), NpcState::Resting, "held");
        assert_eq!(place_of(&app, walker), kerb, "it stands at the kerb");
        app.world_mut().despawn(sedan);
        update(&mut app, 120);
        assert_eq!(state_of(&app, walker), NpcState::Walking);
        assert!(place_of(&app, walker).distance(kerb) > 1.0, "it crossed");
    }

    #[test]
    fn a_pedestrian_far_from_the_crossing_is_no_reason_to_hold() {
        let vehicle = (Vec3::new(CROSSING_CLEAR + 1.0, 0.0, 0.0), 2.2);
        assert!(!traffic_near(Vec3::ZERO, [vehicle]));
        let flying = (Vec3::new(10.0, LEVEL, 0.0), 2.2);
        assert!(!traffic_near(Vec3::ZERO, [flying]), "not on the ground");
        let sedan = (Vec3::new(60.0, 0.0, 0.0), 2.2);
        assert!(traffic_near(Vec3::ZERO, [sedan]));
        let person = (Vec3::new(60.0, 0.0, 0.0), 0.4);
        assert!(
            !traffic_near(Vec3::ZERO, [person]),
            "a person is not traffic"
        );
    }

    #[test]
    fn a_pedestrian_sees_the_crossing_ahead_at_its_kerb_only() {
        let layout = institute_route();
        let points = layout.route.points();
        let (kerb, far) = (Vec2::from_array(points[1]), Vec2::from_array(points[2]));
        let fraction = Vec2::from_array(points[0]).distance(kerb) / layout.route.length() + 1e-4;
        let (scientist, walk, ..) =
            Pedestrian::new(0, Role::Scientist, Walk::Institute, fraction, true);
        assert_eq!(
            scientist.crossing_ahead(&walk, kerb),
            Some(kerb.midpoint(far))
        );
        assert!(
            scientist
                .crossing_ahead(&walk, kerb + Vec2::X * 3.0)
                .is_none()
        );
    }

    #[test]
    fn a_pedestrian_at_the_door_goes_in_hidden_and_comes_out() {
        let mut app = walker_app();
        // The scientist who starts at the Institute's door.
        let walker = spawn_one(&mut app, 3);
        update(&mut app, 3);
        let world = app.world();
        assert_eq!(world.get::<Visibility>(walker), Some(&Visibility::Hidden));
        assert!(
            world.get::<Collider>(walker).is_none(),
            "no collider inside"
        );
        assert_eq!(state_of(&app, walker), NpcState::Resting);
        // 90 s at most, and out again, walking home.
        let hidden = |app: &App| app.world().get::<Visibility>(walker) == Some(&Visibility::Hidden);
        let mut frames = 0;
        while hidden(&app) && frames < (INSIDE.1 * 60.0) as usize + 120 {
            app.update();
            frames += 1;
        }
        assert!(!hidden(&app), "came out");
        assert!(app.world().get::<Collider>(walker).is_some());
        assert_eq!(state_of(&app, walker), NpcState::Walking);
    }

    #[test]
    fn walkers_are_a_mix_of_trades_with_scientists_at_the_institute() {
        let count = |role| WALKERS.iter().filter(|w| w.0 == role).count();
        assert!((10..=16).contains(&WALKERS.len()));
        assert!(count(Role::Scientist) >= 4);
        assert!(count(Role::FactoryWorker) >= 4 && count(Role::ConstructionWorker) >= 4);
        let to_institute = WALKERS
            .iter()
            .filter(|w| matches!(w.1, Walk::Institute))
            .count();
        assert!(to_institute >= 3);
    }
}
