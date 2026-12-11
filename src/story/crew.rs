//! Kirill Panov and Tender, Red's crew on Chapter 1's run. They wait by the
//! galosh in the yard and ride its deck; at the Garage Kirill climbs down and
//! follows Red step for step, comes round the full empty by way of the
//! canisters (and the cobweb above them) to lift it, and carries it with him.
//! They share the townsfolk's rigged models and clips. No collider: they ride
//! the deck and walk at Red's elbow, where a body would only jam the two.
//! Both are `Mortal`: an anomaly that takes either fails the run, which the
//! respawn after the death splash starts over from the yard.

use std::time::Duration;

use bevy::ecs::schedule::ScheduleConfigs;
use bevy::ecs::system::ScheduleSystem;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;
use gt_npc::{Ends, Npc, NpcMove, NpcState, Route, RouteEnded, StandOff, WalkRoute};

use super::{BERTH, Chapter, ChapterGalosh, ChapterGaloshRider, Stage, StoryRoot, scene};
use crate::assets::{PreloadedAssets, TOWNSFOLK};
use crate::player::{DECK, DeathRig, Dying, Gait, Mortal, Player, Rig, Stride, Who};
use crate::world::{Describe, InstitutePass, Place, Terrain};
use crate::zone::inventory::Helper;
use crate::zone::{Brushes, garage};

const MODEL_SCALE: f32 = 1.84;
/// The townsfolk rigs' clip indices.
const IDLE_CLIP: usize = 1;
const WALK_CLIP: usize = 4;
const BLEND: Duration = Duration::from_millis(300);
const WALK_SPEED: f32 = 1.6;
/// Kirill quickens, up to this, to keep his place at Red's elbow.
const CATCH_UP_SPEED: f32 = 4.0;
/// Lifting, Kirill steps round the empty slowly, his eyes on it, and so
/// backs into the cobweb by the canisters without seeing it.
const STEP_SPEED: f32 = 0.7;
/// How far behind Red Kirill keeps on foot, and how far apart they carry.
const FOLLOW: f32 = 2.0;
const CARRY_SPAN: f32 = 1.4;
const ARRIVED: f32 = 0.15;
/// Kirill's body, for what walks the town and waits for him.
const BODY_RADIUS: f32 = 0.45;
/// The shortest leg `gt_npc` takes in a route, metres.
const MIN_LEG: f32 = 0.1;
/// How wide Kirill steps round the full empty.
const ROUND_EMPTY: f32 = 1.0;
/// Where the crew rides the galosh's deck: Kirill at the controls, Tender
/// sitting it out astern, in spots relative to the hull.
const KIRILL_SEAT: Vec3 = Vec3::new(-0.3, DECK, 1.0);
const TENDER_SEAT: Vec3 = Vec3::new(0.3, DECK, -1.9);

/// A crew mate helps lift what a stalker cannot lift alone. The crew goes
/// into the Zone on Institute business, so the cordon lets them be.
#[derive(Component)]
#[require(Helper, InstitutePass)]
pub(crate) struct Kirill;

#[derive(Component)]
#[require(Helper, InstitutePass)]
pub(crate) struct Tender;

/// A crew member on foot: whether they have reached where they were sent,
/// and what the animator needs of their walk.
#[derive(Component)]
pub(crate) struct Walker {
    arrived: bool,
    walking: bool,
    /// How fast they walk now, in m/s; the walk clip keeps step with it.
    pace: f32,
}

impl Default for Walker {
    /// Standing, with nowhere to go: arrived.
    fn default() -> Self {
        Self {
            arrived: true,
            walking: false,
            pace: 0.0,
        }
    }
}

impl Walker {
    /// At the end of their walk, or with none.
    pub(crate) fn arrived(&self) -> bool {
        self.arrived
    }
}

/// Each crew member's animation graph, idle and walk nodes: Kirill first.
#[derive(Resource)]
pub(super) struct CrewLooks([(Handle<AnimationGraph>, [AnimationNodeIndex; 2]); 2]);

/// The animation player in a crew member's model.
#[derive(Component)]
pub(super) struct CrewAnimator {
    owner: Entity,
    look: usize,
    walking: bool,
}

/// Which look a crew member's model uses: the scientist for Kirill, the
/// factory worker's overalls for the lab assistant.
const MODELS: [usize; 2] = [0, 1];

pub(super) fn preload_crew(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut preloaded: ResMut<PreloadedAssets>,
) {
    let looks = MODELS.map(|model| {
        let path = TOWNSFOLK[model];
        let clips = [IDLE_CLIP, WALK_CLIP]
            .map(|i| server.load::<AnimationClip>(GltfAssetLabel::Animation(i).from_asset(path)));
        preloaded
            .0
            .extend(clips.iter().cloned().map(Handle::untyped));
        let (graph, nodes) = AnimationGraph::from_clips(clips);
        (graphs.add(graph), [nodes[0], nodes[1]])
    });
    commands.insert_resource(CrewLooks(looks));
}

pub(super) fn spawn_crew(
    mut commands: Commands,
    server: Res<AssetServer>,
    terrain: Res<Terrain>,
    roots: Query<Entity, With<StoryRoot>>,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    for look in 0..2 {
        let at = waiting_spot(look);
        let scene = GltfAssetLabel::Scene(0).from_asset(TOWNSFOLK[MODELS[look]]);
        let mut member = commands.spawn((
            Walker::default(),
            Stride::default(),
            Transform::from_translation(at.extend(terrain.mesh_height_at(at)).xzy())
                .with_rotation(Quat::from_rotation_y(FRAC_PI_2_EAST)),
            Visibility::default(),
            ChildOf(root),
        ));
        if look == 0 {
            member.insert((
                Kirill,
                Mortal(Who::Kirill),
                Brushes,
                describe(Place::Kirill),
                kirill_steering(),
            ));
        } else {
            member.insert((Tender, Mortal(Who::Tender), describe(Place::Tender)));
        }
        member.with_children(|member| {
            member
                .spawn((
                    DeathRig::new(Rig::TOWNSFOLK[MODELS[look]]),
                    Transform::from_scale(Vec3::splat(MODEL_SCALE)),
                    WorldAssetRoot(server.load(scene)),
                ))
                .observe(attach_crew_animator);
        });
    }
}

/// Facing east, toward the galosh from its west side.
const FRAC_PI_2_EAST: f32 = std::f32::consts::FRAC_PI_2;

fn describe(place: Place) -> Describe {
    Describe {
        place,
        radius: BODY_RADIUS,
        height: 1.9,
    }
}

/// How `gt_npc` steers Kirill: at his own paces, reaching a point within a
/// step of it and never waiting for anyone (he is no crowd's walker, and the
/// town's walkers wait for him through the `Describe` above, so his body
/// carries no tag). He has no stuck end: his walks end where they are.
pub(crate) fn kirill_steering() -> (Npc, gt_npc::Body) {
    let npc = Npc {
        arrival: Some(ARRIVED),
        stop_gap: 0.0,
        stuck_s: f32::MAX,
        ..Npc::new(WALK_SPEED, CATCH_UP_SPEED)
    };
    let body = gt_npc::Body {
        radius: BODY_RADIUS,
        tags: 0,
    };
    (npc, body)
}

/// Where each waits in the yard, beside the galosh's west side.
fn waiting_spot(look: usize) -> Vec2 {
    BERTH + Vec2::new(-2.6, if look == 0 { 1.2 } else { -1.4 })
}

fn attach_crew_animator(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    looks: Res<CrewLooks>,
    models: Query<&ChildOf>,
    kirill: Query<(), With<Kirill>>,
    children: Query<&Children>,
    mut players: Query<&mut AnimationPlayer>,
) {
    let Ok(parent) = models.get(ready.entity) else {
        return;
    };
    let owner = parent.parent();
    let look = if kirill.contains(owner) { 0 } else { 1 };
    let (graph, [idle, _]) = &looks.0[look];
    for entity in children.iter_descendants(ready.entity) {
        let Ok(mut player) = players.get_mut(entity) else {
            continue;
        };
        let mut transitions = AnimationTransitions::new();
        transitions
            .play(&mut player, *idle, Duration::ZERO)
            .repeat();
        commands.entity(entity).insert((
            AnimationGraphHandle(graph.clone()),
            transitions,
            CrewAnimator {
                owner,
                look,
                walking: false,
            },
        ));
    }
}

/// Cross-fades each crew member between standing and walking.
pub(super) fn animate_crew(
    looks: Res<CrewLooks>,
    walkers: Query<&Walker>,
    mut animators: Query<(
        &mut CrewAnimator,
        &mut AnimationPlayer,
        &mut AnimationTransitions,
    )>,
) {
    for (mut animator, mut player, mut transitions) in &mut animators {
        let walker = walkers.get(animator.owner).ok();
        let walking = walker.is_some_and(|walker| walker.walking);
        let [idle, walk] = looks.0[animator.look].1;
        if walking != animator.walking {
            transitions
                .play(&mut player, if walking { walk } else { idle }, BLEND)
                .repeat();
            animator.walking = walking;
        }
        if let (Some(walker), Some(stride)) = (walker, player.animation_mut(walk)) {
            stride.set_speed(walker.pace / WALK_SPEED);
        }
    }
}

/// Where Kirill heads on foot in the Garage stages, given Red and the empty.
/// `gt_npc` walks it: the Lifting route as a `WalkRoute`; the Garage's and the
/// Carry's point is the one a `StandOff` keeps from Red.
fn kirill_goal(stage: Stage, kirill: Vec2, red: Vec2, entered: bool) -> Option<Vec<Vec2>> {
    let empty = garage::full_empty().xz();
    match stage {
        // Step for step, a couple of paces behind.
        Stage::Garage => Some(vec![red + (kirill - red).normalize_or(Vec2::X) * FOLLOW]),
        // Round to the empty's far side, stepping back by the canisters,
        // into the threads strung above them, which tear without a sound.
        Stage::Lifting if entered => {
            let canisters = garage::canisters().xz();
            let out = (empty - canisters).normalize_or(Vec2::X);
            // Past the empty on his own side of it, never through it.
            let side = out.perp() * (kirill - empty).dot(out.perp()).signum();
            let round = empty + side * ROUND_EMPTY;
            let web = canisters + out * scene::CANISTER_REACH;
            let across = empty + (empty - red).normalize_or(Vec2::X) * 0.9;
            Some(vec![round, web, across])
        }
        Stage::Carry => Some(vec![
            red + (kirill - red).normalize_or(Vec2::X) * CARRY_SPAN,
        ]),
        _ => None,
    }
}

/// A crew member still on their feet: a dying one is left to the death motion.
type Standing<F> = (F, Without<Dying>);
/// Red, whom Kirill follows: the stalker, who is nobody's crew.
type Leaders<'w, 's> = Query<'w, 's, (Entity, &'static Transform), (With<Player>, Without<Walker>)>;
/// Kirill as the stage sends him: his walk, his paces and where he stands.
type Sent<'a> = (Entity, &'a mut Walker, &'a mut Npc, &'a Transform);
/// Kirill as he steps where `gt_npc` steered him.
type Stepping<'a> = (
    &'a mut Walker,
    &'a NpcMove,
    &'a NpcState,
    &'a mut Transform,
    &'a mut Stride,
);
/// A crew member as the deck poses them: their pose, visibility and whether
/// they are Kirill (whose look and seat differ from Tender's).
type Seat<'a> = (&'a mut Transform, &'a mut Visibility, Has<Kirill>);

/// A crew member as the seat note reads them: who they are, which look is
/// theirs, and whether they already ride the deck.
type Seats<'w, 's> =
    Query<'w, 's, (Entity, Has<Kirill>, Has<ChapterGaloshRider>), (With<Walker>, Without<Dying>)>;

/// Where `stage` seats this crew member: on the galosh's deck, at a spot
/// relative to the hull, or on foot (`None`). The stage alone decides, so the
/// walk, the deck's pose and the anomalies' seat note all agree on it.
pub(crate) fn crew_seat(stage: Stage, kirill: bool) -> Option<Vec3> {
    match stage {
        // Waiting in the yard, home after it, or done: nobody rides the deck.
        Stage::Briefing | Stage::Done => None,
        Stage::Garage | Stage::Lifting | Stage::Carry if kirill => None,
        _ if kirill => Some(KIRILL_SEAT),
        _ => Some(TENDER_SEAT),
    }
}

/// The crew's `Update` systems in the order the hazards' judge needs them:
/// the stage seats the crew, then Kirill steps where `gt_npc` steered him,
/// both before the judge reads them that same frame.
pub(crate) fn walk_systems() -> ScheduleConfigs<ScheduleSystem> {
    (note_crew_seats, move_systems()).chain()
}

/// Kirill's stage walk, given before `gt_npc` steers him. `NpcSystems` come
/// before the stalker's move, which `enter_stage` follows, so this sees the
/// stage the frame before left: he takes the walk up a frame after the stage
/// begins.
pub(crate) fn steer_systems() -> ScheduleConfigs<ScheduleSystem> {
    steer_crew.before(gt_npc::NpcSystems)
}

/// Kirill's step and his animator's facts, after `gt_npc` steered him.
fn move_systems() -> ScheduleConfigs<ScheduleSystem> {
    (note_route_end, move_crew)
        .chain()
        .after(gt_npc::NpcSystems)
}

/// Notes who rides the galosh's deck before the walk and the anomalies' judge
/// read it: the stage decides the seats, and `steer_crew` sends a crew member
/// off in the same frame that stage lets them walk, so the marker cannot wait
/// for `seat_crew`'s PostUpdate pose. The same-frame remark holds for a
/// companion who sits down as the stage turns: they are spared from that
/// frame, not the next.
pub(crate) fn note_crew_seats(
    mut commands: Commands,
    chapter: Res<Chapter>,
    galoshes: Query<(), With<ChapterGalosh>>,
    crew: Seats,
) {
    let deck = galoshes.single().is_ok();
    for (entity, kirill, seated) in &crew {
        let aboard = deck && crew_seat(chapter.stage, kirill).is_some();
        match (aboard, seated) {
            (true, false) => {
                commands.entity(entity).insert(ChapterGaloshRider);
            }
            (false, true) => {
                commands.entity(entity).remove::<ChapterGaloshRider>();
            }
            _ => {}
        }
    }
}

/// Gives Kirill the walk of the stage he has just entered: a `StandOff` from
/// Red (a couple of paces behind him on foot, the carrying span with the empty
/// between them), a route round the full empty, or none. A stage with nowhere
/// to walk (aboard, or after a restart) stands him still.
pub(crate) fn steer_crew(
    mut commands: Commands,
    chapter: Res<Chapter>,
    stalkers: Leaders,
    mut kirill: Query<Sent, Standing<With<Kirill>>>,
    mut planned: Local<Option<Stage>>,
) {
    let (Ok((red, red_at)), Ok((entity, mut walker, mut npc, pose))) =
        (stalkers.single(), kirill.single_mut())
    else {
        return;
    };
    if *planned == Some(chapter.stage) {
        return;
    }
    *planned = Some(chapter.stage);
    let (walk, run) = match chapter.stage {
        Stage::Lifting => (STEP_SPEED, STEP_SPEED),
        _ => (WALK_SPEED, CATCH_UP_SPEED),
    };
    (npc.walk, npc.run) = (walk, run);
    walker.arrived = true;
    let mut crew = commands.entity(entity);
    crew.remove::<(WalkRoute, StandOff)>();
    match chapter.stage {
        Stage::Garage => {
            crew.insert(StandOff::new(red, FOLLOW));
        }
        Stage::Carry => {
            crew.insert(StandOff::new(red, CARRY_SPAN));
        }
        Stage::Lifting => {
            let at = pose.translation.xz();
            let path = kirill_goal(chapter.stage, at, red_at.translation.xz(), true);
            if let Some(route) = path.and_then(|path| round_the_empty(&path)) {
                walker.arrived = false;
                crew.insert(WalkRoute::new(route));
            }
        }
        _ => {}
    }
}

/// His way round the empty as a route to walk once: a point nearer the one
/// before it than `gt_npc` takes for a leg is dropped.
fn round_the_empty(path: &[Vec2]) -> Option<Route> {
    let mut points: Vec<Vec2> = Vec::new();
    for &point in path {
        if points
            .last()
            .is_none_or(|last| last.distance(point) >= MIN_LEG)
        {
            points.push(point);
        }
    }
    let points = points.iter().map(|point| point.to_array()).collect();
    Route::new(points, Ends::Stop).ok()
}

/// Kirill's walk is over when `gt_npc` says so: the chapter's `kirill_ready`
/// reads it.
fn note_route_end(
    mut ended: MessageReader<RouteEnded>,
    mut kirill: Query<&mut Walker, With<Kirill>>,
) {
    for message in ended.read() {
        if let Ok(mut walker) = kirill.get_mut(message.npc) {
            walker.arrived = true;
        }
    }
}

/// Walks Kirill where `gt_npc` steered him this frame, and keeps his `Stride`
/// (what the anomalies judge) in step. A dying Kirill walks no further.
pub(crate) fn move_crew(
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut kirill: Query<Stepping, Standing<With<Kirill>>>,
) {
    let Ok((mut walker, wanted, state, mut pose, mut stride)) = kirill.single_mut() else {
        return;
    };
    walker.walking = matches!(state, NpcState::Walking | NpcState::Following);
    walker.pace = wanted.velocity.length();
    stride.0 = if walker.walking {
        Gait::Walk
    } else {
        Gait::Idle
    };
    if !walker.walking {
        return;
    }
    let at = pose.translation.xz();
    let moved = at + wanted.velocity * time.delta_secs();
    let floor = terrain.mesh_height_at(moved).max(garage_floor(moved));
    pose.translation = moved.extend(floor).xzy();
    if let Some(toward) = wanted.toward {
        let offset = toward - at;
        pose.rotation = Quat::from_rotation_y(offset.x.atan2(offset.y));
    }
}

/// The Garage's floor slab, under its roof and apron; far below elsewhere.
fn garage_floor(at: Vec2) -> f32 {
    let slab = garage::full_empty();
    if at.distance(slab.xz()) < 25.0 {
        slab.y
    } else {
        f32::NEG_INFINITY
    }
}

/// Poses the crew on the galosh's deck while it carries them, keeps them
/// waiting in the yard before the run, and sees them home after it. Who rides
/// the deck is noted earlier in the frame (`note_crew_seats`); this poses
/// them before the transforms propagate, so the deck's motion shows at once.
pub(crate) fn seat_crew(
    chapter: Res<Chapter>,
    terrain: Res<Terrain>,
    galoshes: Query<&Transform, (With<ChapterGalosh>, Without<Walker>)>,
    mut crew: Query<Seat, Standing<With<Walker>>>,
) {
    let Ok(galosh) = galoshes.single() else {
        return;
    };
    for (mut pose, mut shown, kirill) in &mut crew {
        if chapter.stage == Stage::Briefing {
            let at = waiting_spot(if kirill { 0 } else { 1 });
            *pose = Transform::from_translation(at.extend(terrain.mesh_height_at(at)).xzy())
                .with_rotation(Quat::from_rotation_y(FRAC_PI_2_EAST));
        }
        if let Some(seat) = crew_seat(chapter.stage, kirill) {
            pose.translation = galosh.transform_point(seat);
            pose.rotation = galosh.rotation;
        }
        shown.set_if_neq(if chapter.done() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

#[cfg(test)]
mod tests {
    use bevy::time::TimeUpdateStrategy;
    use gt_npc::NpcPlugin;

    use super::*;

    /// An app with the crew's real systems and `gt_npc`, a stalker for Red
    /// at `red` and Kirill at `kirill`, and no models.
    fn crew_app(red: Vec2, kirill: Vec2) -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, NpcPlugin::new()))
            .insert_resource(Terrain::new())
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_nanos(
                16_666_667,
            )))
            .init_resource::<Chapter>()
            .add_systems(Update, (steer_systems(), walk_systems()));
        let pose = |at: Vec2| Transform::from_translation(at.extend(0.0).xzy());
        let red_pose = pose(red);
        let red = app
            .world_mut()
            .spawn((Player::default(), red_pose, GlobalTransform::from(red_pose)))
            .id();
        let kirill_pose = pose(kirill);
        let kirill = app
            .world_mut()
            .spawn((
                Kirill,
                Walker::default(),
                Stride::default(),
                kirill_pose,
                GlobalTransform::from(kirill_pose),
                kirill_steering(),
            ))
            .id();
        (app, red, kirill)
    }

    fn stage(app: &mut App, stage: Stage) {
        app.world_mut().resource_mut::<Chapter>().stage = stage;
    }

    /// Red moves to `at`, between frames, as the stalker's own move does.
    fn put_red(app: &mut App, red: Entity, at: Vec2) {
        let pose = Transform::from_translation(at.extend(0.0).xzy());
        app.world_mut()
            .entity_mut(red)
            .insert((pose, GlobalTransform::from(pose)));
    }

    fn place(app: &App, who: Entity) -> Vec2 {
        app.world()
            .get::<Transform>(who)
            .expect("a pose")
            .translation
            .xz()
    }

    fn update(app: &mut App, frames: usize) {
        for _ in 0..frames {
            app.update();
        }
    }

    #[test]
    fn kirill_stands_off_red_at_two_metres_and_backs_away_when_red_walks_into_him() {
        let red_at = Vec2::new(100.0, 100.0);
        let (mut app, red, kirill) = crew_app(red_at, red_at - Vec2::X * 6.0);
        stage(&mut app, Stage::Garage);
        update(&mut app, 300);
        let apart = place(&app, kirill).distance(red_at);
        assert!((1.85..=2.15).contains(&apart), "{apart} m from Red");
        assert_eq!(
            app.world().get::<Stride>(kirill).map(|s| s.0),
            Some(Gait::Idle)
        );
        // Red walks into him: he gives way, walking, and keeps his distance.
        let mut at = red_at;
        let mut walked = false;
        for _ in 0..120 {
            at -= Vec2::X * 1.5 / 60.0;
            put_red(&mut app, red, at);
            app.update();
            walked |= app.world().get::<Stride>(kirill).map(|s| s.0) == Some(Gait::Walk);
        }
        assert!(walked, "he never backed away");
        let apart = place(&app, kirill).distance(at);
        assert!((1.8..=2.15).contains(&apart), "{apart} m from Red");
    }

    #[test]
    fn a_stage_change_gives_kirill_the_goal_of_that_stage() {
        let empty = garage::full_empty().xz();
        let (mut app, _, kirill) = crew_app(empty + Vec2::X * 1.5, empty + Vec2::new(1.5, 4.0));
        let goals = |app: &App| {
            let world = app.world();
            let npc = world.get::<Npc>(kirill).expect("steered");
            (
                world.get::<StandOff>(kirill).is_some(),
                world.get::<WalkRoute>(kirill).is_some(),
                (npc.walk, npc.run),
                world.get::<Walker>(kirill).is_some_and(Walker::arrived),
            )
        };
        let foot = (WALK_SPEED, CATCH_UP_SPEED);
        let cases = [
            (Stage::Briefing, (false, false, foot, true)),
            (Stage::Garage, (true, false, foot, true)),
            (
                Stage::Lifting,
                (false, true, (STEP_SPEED, STEP_SPEED), false),
            ),
            (Stage::Carry, (true, false, foot, true)),
            (Stage::Done, (false, false, foot, true)),
        ];
        for (at, expected) in cases {
            stage(&mut app, at);
            update(&mut app, 2);
            assert_eq!(goals(&app), expected, "{at:?}");
        }
    }

    #[test]
    fn kirill_is_arrived_when_his_route_ends_and_not_before() {
        let empty = garage::full_empty().xz();
        let red = empty + Vec2::X * 1.5;
        let (mut app, _, kirill) = crew_app(red, red + Vec2::Y * 2.0);
        stage(&mut app, Stage::Lifting);
        let arrived = |app: &App| {
            app.world()
                .get::<Walker>(kirill)
                .is_some_and(Walker::arrived)
        };
        update(&mut app, 60 * 5);
        assert!(!arrived(&app), "still on his way after 5 s");
        assert!(app.world().get::<WalkRoute>(kirill).is_some());
        update(&mut app, 60 * 35);
        assert!(arrived(&app), "arrived within 40 s");
        assert!(app.world().get::<WalkRoute>(kirill).is_none());
    }

    #[test]
    fn kirill_s_route_survives_two_points_closer_than_ten_centimetres() {
        let (a, b) = (Vec2::new(10.0, 10.0), Vec2::new(12.0, 10.0));
        let route = round_the_empty(&[a, a + Vec2::X * 0.05, b]).expect("a route");
        assert_eq!(route.points().len(), 2, "the near point goes");
        let one = round_the_empty(&[a, a, a + Vec2::Y * 0.01]).expect("a route");
        assert_eq!(one.points().len(), 1, "all one place: one point");
    }

    #[test]
    fn the_crew_is_on_institute_business() {
        let mut world = World::new();
        for member in [world.spawn(Kirill).id(), world.spawn(Tender).id()] {
            assert!(world.get::<InstitutePass>(member).is_some());
        }
    }

    #[test]
    fn the_heat_protection_follows_the_chapter_crew_seats() {
        let mut world = World::new();
        world.insert_resource(Terrain::new());
        world.init_resource::<Chapter>();
        let galosh = world.spawn((ChapterGalosh, Transform::default())).id();
        let kirill = world
            .spawn((
                Kirill,
                Walker::default(),
                Transform::default(),
                Visibility::Inherited,
            ))
            .id();
        let tender = world
            .spawn((
                Tender,
                Walker::default(),
                Transform::default(),
                Visibility::Inherited,
            ))
            .id();

        world.run_system_cached(note_crew_seats).unwrap();
        assert!(world.get::<ChapterGaloshRider>(kirill).is_none());
        assert!(world.get::<ChapterGaloshRider>(tender).is_none());

        world.resource_mut::<Chapter>().stage = Stage::Outbound;
        world.run_system_cached(note_crew_seats).unwrap();
        assert!(world.get::<ChapterGaloshRider>(kirill).is_some());
        assert!(world.get::<ChapterGaloshRider>(tender).is_some());

        world.resource_mut::<Chapter>().stage = Stage::Garage;
        world.run_system_cached(note_crew_seats).unwrap();
        assert!(world.get::<ChapterGaloshRider>(kirill).is_none());
        assert!(world.get::<ChapterGaloshRider>(tender).is_some());

        world.despawn(galosh);
        world.run_system_cached(note_crew_seats).unwrap();
        assert!(world.get::<ChapterGaloshRider>(tender).is_none());
    }

    #[test]
    // The pose and the seat are one decision: `seat_crew` puts each companion
    // where `crew_seat` says the stage seats them, and no further changes.
    // The hull sails between readings, so a companion who merely stayed put
    // cannot pass for one the deck carried.
    fn the_deck_s_pose_follows_the_same_stage_seats() {
        let mut world = World::new();
        world.insert_resource(Terrain::new());
        world.init_resource::<Chapter>();
        let galosh = world.spawn((ChapterGalosh, Transform::default())).id();
        let kirill = world
            .spawn((
                Kirill,
                Walker::default(),
                Transform::default(),
                Visibility::Inherited,
            ))
            .id();
        let tender = world
            .spawn((
                Tender,
                Walker::default(),
                Transform::default(),
                Visibility::Inherited,
            ))
            .id();
        let at = |world: &World, entity| {
            world
                .get::<Transform>(entity)
                .map(|pose| pose.translation)
                .unwrap_or_default()
        };
        // Where the deck's pose puts a seat with the hull where it stands.
        let seat = |world: &World, seat| {
            world
                .get::<Transform>(galosh)
                .map(|hull| hull.transform_point(seat))
                .unwrap_or_default()
        };
        // Each companion's distance from the seat the stage gives them.
        let aboard = |world: &World| {
            (
                at(world, kirill).distance(seat(world, KIRILL_SEAT)),
                at(world, tender).distance(seat(world, TENDER_SEAT)),
            )
        };
        let sail = |world: &mut World, to: Vec3| {
            world
                .get_mut::<Transform>(galosh)
                .expect("the galosh stands")
                .translation = to;
        };

        world.resource_mut::<Chapter>().stage = Stage::Outbound;
        world.run_system_cached(seat_crew).unwrap();
        let (kirill_seat, tender_seat) = aboard(&world);
        assert!(kirill_seat < 1e-4 && tender_seat < 1e-4, "both aboard");

        // The deck sails on: both riders go with it.
        let first = Vec3::new(30.0, 4.0, -12.0);
        sail(&mut world, first);
        world.run_system_cached(seat_crew).unwrap();
        let (kirill_seat, tender_seat) = aboard(&world);
        assert!(
            kirill_seat < 1e-4 && tender_seat < 1e-4,
            "both aboard, where the deck went"
        );

        // The stage lets Kirill off: he stays where the deck left him, and the
        // deck sailing on under Tender does not carry him along.
        world.resource_mut::<Chapter>().stage = Stage::Garage;
        world.run_system_cached(seat_crew).unwrap();
        let stepped_off = at(&world, kirill);
        assert!(
            stepped_off.distance(first + KIRILL_SEAT) < 1e-4,
            "Kirill stepped off where he stood: {stepped_off}"
        );
        let second = first + Vec3::new(-8.0, 1.0, 5.0);
        sail(&mut world, second);
        world.run_system_cached(seat_crew).unwrap();
        assert!(
            at(&world, kirill).distance(stepped_off) < 1e-4,
            "Kirill on foot was carried along with the deck"
        );
        let (_, tender_seat) = aboard(&world);
        assert!(
            tender_seat < 1e-4,
            "Tender still aboard, where the deck went"
        );
    }

    #[test]
    fn kirill_comes_round_the_empty_by_way_of_the_cobweb() {
        let empty = garage::full_empty().xz();
        let red = empty + Vec2::new(1.5, 0.0);
        let Some(path) = kirill_goal(Stage::Lifting, red + Vec2::Y * 2.0, red, true) else {
            panic!("a way round");
        };
        let [round, web, across] = path[..] else {
            panic!("round, by the cobweb and across: {path:?}");
        };
        assert!(
            (round.distance(empty) - ROUND_EMPTY).abs() < 1e-3,
            "round it"
        );
        let canisters = garage::canisters().xz();
        assert!(
            web.distance(canisters) < 1.5,
            "past the cobweb at {canisters}"
        );
        assert!(across.distance(empty) < 1.0, "beside the empty");
        assert!(
            across.distance(red) > empty.distance(red),
            "across from Red"
        );
        // Once on his way, he keeps to it.
        assert!(kirill_goal(Stage::Lifting, path[0], red, false).is_none());
    }

    #[test]
    fn on_foot_kirill_keeps_a_couple_of_paces_behind_red() {
        let red = Vec2::new(10.0, 0.0);
        let Some(path) = kirill_goal(Stage::Garage, Vec2::ZERO, red, false) else {
            panic!("following");
        };
        assert!((path[0].distance(red) - FOLLOW).abs() < 1e-4);
    }

    #[test]
    // Kirill is as mortal as anyone; his authored walk round the full empty
    // must not lead him into the Garage's jelly pit, or the chapter could
    // never be won.
    fn kirill_s_way_round_the_empty_keeps_out_of_the_jelly_pit() {
        let empty = garage::full_empty().xz();
        let pit = garage::jelly_pit().xz();
        let clear = crate::zone::AnomalyKind::WitchsJelly.radius() + 0.3;
        for i in 0..16 {
            let angle = i as f32 / 16.0 * std::f32::consts::TAU;
            let red = empty + Vec2::from_angle(angle) * 1.5;
            let kirill = red + Vec2::from_angle(angle + 0.8) * FOLLOW;
            let Some(path) = kirill_goal(Stage::Lifting, kirill, red, true) else {
                panic!("a way round");
            };
            let mut from = kirill;
            for to in path {
                let near = pit - from;
                let along = (to - from).normalize_or_zero();
                let t = near.dot(along).clamp(0.0, from.distance(to));
                let closest = from + along * t;
                assert!(
                    closest.distance(pit) > clear,
                    "Red at {angle:.2} rad: through the pit at {closest}"
                );
                from = to;
            }
        }
    }
}
