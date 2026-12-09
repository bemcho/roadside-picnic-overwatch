//! Arthur Burbridge, Red's companion on the last walk. He waits at the
//! Borscht's door, then walks Red's trail ten metres behind (`gt_npc`'s
//! `Follow`, kept to the trail so he never cuts a corner, held while Red orders
//! him down or to wait, and marked with Red's gait at each point so his pace
//! and clip follow what Red did there). Red
//! orders him down (X: prone for 4 s) or to wait (Z, until Z again); coming
//! back within 2 m of him while he waits cuts the trail, so Red can lead him a
//! new line. Twice on the Ridge he panics and bolts for a hazard: a "Down!"
//! within 1.5 s stops him short; unheeded, he runs on to his mark inside its
//! reach and stands there, frozen, until the Zone takes him.

mod look;

pub(super) use look::{animate_arthur, pose_arthur, preload_arthur};

use bevy::gizmos::config::GizmoConfigGroup;
use bevy::prelude::*;

use gt_npc::{Body, Follow, Npc, NpcMove, NpcState, TrailMark};

use super::legs::borscht_door;
use super::{Leg, Walk};
use crate::player::{
    Dying, Gait, Locomotion, Mortal, Player, Respawn, Stride, Who, gait_from_mark,
};
use crate::save::SaveRestored;
use crate::states::Expedition;
use crate::story::{Chapter, Finished, StoryRoot};
use crate::world::{
    Collider, Describe, PILLARS, Place, STEP_HEIGHT, TOWNSFOLK_BODY, Terrain, borscht,
    posed_pillars,
};
use crate::zone::Brushes;
use crate::zone::chapter_four::{PANIC_BEATS, PanicBeat};

/// How long a "Down!" keeps him prone, in seconds.
pub(crate) const DOWN_SECONDS: f32 = 4.0;
/// How long after he bolts a "Down!" still reaches him, in seconds.
const HEED_SECONDS: f32 = 1.5;
/// How fast he runs when he bolts, in m/s.
pub(super) const PANIC_SPEED: f32 = 4.5;
/// How near a panic beat's spot on the trail sets him off, in metres.
const PANIC_REACH: f32 = 3.0;
/// How near Red comes back to him, waiting, to cut the trail, in metres.
pub(crate) const CUT_REACH: f32 = 2.0;
/// How far past the Borscht's door he waits, into the street, in metres.
const BESIDE_DOOR: f32 = 1.5;
/// How much trail he keeps between himself and Red, in metres.
pub(super) const FOLLOW_GAP: f32 = 10.0;
/// How far the trail's line floats over the ground, in metres.
const TRAIL_LIFT: f32 = 0.1;
/// The trail's line: faint, so it reads as a hint, not an order.
const TRAIL_COLOR: Color = Color::srgba(0.9, 0.88, 0.7, 0.35);

/// Arthur, and what he has been told.
#[derive(Component, Debug)]
pub(crate) struct Arthur {
    order: Order,
    panic: Option<Panic>,
    /// Which of `PANIC_BEATS` have set him off already.
    bolted: [bool; PANIC_BEATS.len()],
    /// How fast he moved last frame, in m/s; his clip keeps step with it.
    pace: f32,
}

/// Red's standing order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Order {
    /// Walk Red's trail.
    Follow,
    /// Prone where he is, until then.
    Down { until: f32 },
    /// Hold where he is.
    Wait,
}

/// A bolt for a hazard: where he runs, and until when a "Down!" stops him.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Panic {
    toward: Vec2,
    heed_until: f32,
}

/// The fastest he goes on the trail, catching up with a running Red, in m/s.
const CATCH_UP: f32 = 4.0;

impl Arthur {
    pub(crate) fn new() -> Self {
        Self {
            order: Order::Follow,
            panic: None,
            bolted: [false; PANIC_BEATS.len()],
            pace: 0.0,
        }
    }

    /// Running for a hazard (Red's "Down!" prompt shows).
    pub(crate) fn panicking(&self) -> bool {
        self.panic.is_some()
    }

    pub(crate) fn pace(&self) -> f32 {
        self.pace
    }

    /// Sets him off for the first beat whose spot he has come to at `at`.
    fn startle(&mut self, at: Vec2, beats: &[PanicBeat], now: f32) {
        for (i, beat) in beats.iter().enumerate() {
            if !self.bolted[i] && at.distance(beat.at) < PANIC_REACH {
                self.bolted[i] = true;
                self.bolt(beat.toward, now);
            }
        }
    }

    pub(crate) fn order(&self) -> Order {
        self.order
    }

    /// "Down!" (X): prone for `DOWN_SECONDS`, or up again if he is down. A
    /// bolt it reaches in time ends there; past that he no longer hears it.
    pub(crate) fn order_down(&mut self, now: f32) {
        match self.panic {
            Some(panic) if now < panic.heed_until => self.panic = None,
            Some(_) => return,
            None => {}
        }
        self.order = match self.order {
            Order::Down { .. } => Order::Follow,
            _ => Order::Down {
                until: now + DOWN_SECONDS,
            },
        };
    }

    /// "Wait" (Z): hold where he is, or follow again.
    pub(crate) fn toggle_wait(&mut self) {
        if self.panic.is_none() {
            self.order = match self.order {
                Order::Wait => Order::Follow,
                _ => Order::Wait,
            };
        }
    }

    /// He bolts for `toward`.
    pub(crate) fn bolt(&mut self, toward: Vec2, now: f32) {
        self.panic = Some(Panic {
            toward,
            heed_until: now + HEED_SECONDS,
        });
    }

    /// Ends a "Down!" whose time is up.
    pub(crate) fn settle(&mut self, now: f32) {
        if let Order::Down { until } = self.order
            && now >= until
        {
            self.order = Order::Follow;
        }
    }

    /// Where a bolt takes him from `at` in `dt` seconds; `None` when he is not
    /// bolting. Once at his mark he stays there.
    pub(crate) fn panic_step(&self, at: Vec2, dt: f32) -> Option<Vec2> {
        self.panic
            .map(|panic| at.move_towards(panic.toward, PANIC_SPEED * dt))
    }
}

/// The gait Arthur walks a trail point in: he crawls where Red lay or crawled
/// and walks where Red stood, jumped or climbed.
pub(crate) fn follow_gait(gait: Gait) -> Gait {
    match gait {
        Gait::Crawl | Gait::Prone => Gait::Crawl,
        Gait::Run => Gait::Run,
        _ => Gait::Walk,
    }
}

/// How fast he goes in `gait`, as Red does, but no faster than `CATCH_UP`.
pub(crate) fn pace(gait: Gait) -> f32 {
    let red = Player::default();
    let speed = match gait {
        Gait::Crawl | Gait::Prone => red.crawl_speed,
        Gait::Run => red.run_speed,
        _ => red.walk_speed,
    };
    speed.min(CATCH_UP)
}

/// Where he waits for Red: in the street past the Borscht's door.
fn waiting_spot() -> Vec2 {
    let (middle, junction) = borscht();
    borscht_door() + (junction - middle).normalize_or(Vec2::Y) * BESIDE_DOOR
}

/// Keeps Arthur in the world from the end of Chapter 1 until the Rim (where
/// the grinder takes him), and back at the door after a load in place or a
/// respawn.
pub(super) fn keep_arthur(
    mut commands: Commands,
    server: Res<AssetServer>,
    terrain: Res<Terrain>,
    (walk, chapter, finished): (Res<Walk>, Res<Chapter>, Res<Finished>),
    (mut restored, mut respawns): (MessageReader<SaveRestored>, MessageReader<Respawn>),
    roots: Query<Entity, With<StoryRoot>>,
    arthurs: Query<Entity, With<Arthur>>,
) {
    let chapter_one_done = chapter.done() || finished.0.contains(&1);
    let wanted = chapter_one_done && (Leg::Waiting..=Leg::Rim).contains(&walk.leg);
    let reload = restored.read().count() + respawns.read().count() > 0;
    for arthur in &arthurs {
        if !wanted || reload {
            commands.entity(arthur).despawn();
        }
    }
    let Ok(root) = roots.single() else {
        return;
    };
    // On the Rim a missing Arthur is the grinder's: bring him back only on
    // a reload, or a sacrifice skipped in its first second would cue
    // another.
    let missing = arthurs.is_empty() && walk.leg != Leg::Rim;
    if wanted && (missing || reload) {
        let at = waiting_spot();
        let pose = Transform::from_translation(at.extend(terrain.mesh_height_at(at)).xzy());
        commands
            .spawn((
                Arthur::new(),
                Name::new("Arthur"),
                Mortal(Who::Arthur),
                Stride::default(),
                Collider(TOWNSFOLK_BODY),
                Brushes,
                Describe {
                    place: Place::Arthur,
                    radius: 0.45,
                    height: 1.9,
                },
                // The design gives him no stuck end: his walks are held and
                // released, never abandoned.
                Npc {
                    stuck_s: f32::MAX,
                    ..Npc::new(pace(Gait::Walk), pace(Gait::Walk))
                },
                Body {
                    radius: TOWNSFOLK_BODY[0].radius,
                    tags: 0,
                },
                pose,
                // `gt_npc` reads each leader's `GlobalTransform` and this
                // frame's mark: set where he is now, at the spawn.
                GlobalTransform::from(pose),
                Visibility::default(),
                ChildOf(root),
            ))
            .with_children(|arthur| look::spawn_model(arthur, &server));
    }
}

/// Arthur's orders, hold, pace and Red's mark: everything `gt_npc` reads before
/// it steers and records the trail.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) struct ArthurOrders;

/// Arthur's motor, after `gt_npc` steered him.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) struct ArthurMotion;

/// Runs Arthur's walking, either side of `gt_npc`: his orders, his hold and his
/// pace and Red's mark before it steers and records the trail, his motor after.
/// The expedition orders the walk's legs before [`ArthurOrders`] and its cues
/// after [`ArthurMotion`].
pub(super) fn add_arthur(app: &mut App) {
    app.add_systems(
        Update,
        (
            (
                keep_follow,
                order_arthur,
                startle_arthur,
                steer_arthur,
                mark_red_trail,
            )
                .chain()
                .in_set(ArthurOrders)
                .before(gt_npc::NpcSystems),
            move_arthur.in_set(ArthurMotion).after(gt_npc::NpcSystems),
        ),
    );
}

/// What he follows: Red's trail, walking along it, with no limit he could ever
/// reach (`gt_npc` keeps the whole of it).
fn arthur_follow(red: Entity) -> Follow {
    Follow::new(red, FOLLOW_GAP)
        .keep_to_trail()
        .with_max_trail(f32::MAX)
}

/// Gives him a `Follow` while the walk is followed and takes it away after
/// (down to the Sphere nobody is left to walk the trail).
pub(super) fn keep_follow(
    mut commands: Commands,
    walk: Res<Walk>,
    stalkers: Query<Entity, With<Player>>,
    arthurs: Query<(Entity, Option<&Follow>), With<Arthur>>,
) {
    let Ok((arthur, follow)) = arthurs.single() else {
        return;
    };
    match (walk.followed(), follow.is_some()) {
        (true, false) => {
            if let Ok(red) = stalkers.single() {
                commands.entity(arthur).insert(arthur_follow(red));
            }
        }
        (false, true) => {
            commands.entity(arthur).remove::<Follow>();
        }
        _ => {}
    }
}

/// Red's gait as the mark of each trail point, so Arthur paces and walks as Red
/// did there. Written where Red is now, before `gt_npc` records it, so a point
/// and its mark come from the same frame.
pub(super) fn mark_red_trail(
    walk: Res<Walk>,
    mut stalkers: Query<(&Locomotion, &mut TrailMark), With<Player>>,
) {
    let Ok((locomotion, mut mark)) = stalkers.single_mut() else {
        return;
    };
    let wanted = TrailMark(if walk.followed() {
        locomotion.gait as u32
    } else {
        0
    });
    mark.set_if_neq(wanted);
}

/// Holds him where he stands under a Wait, a Down or a bolt, and paces him by
/// the gait of the trail point he heads for; a hold keeps the trail growing, so
/// Red can walk on and come back to a fresh line.
pub(super) fn steer_arthur(
    time: Res<Time>,
    mut arthurs: Query<(&mut Arthur, &mut Npc, Option<&mut Follow>), Without<Dying>>,
) {
    let now = time.elapsed_secs();
    for (mut arthur, mut npc, follow) in &mut arthurs {
        arthur.settle(now);
        let held = arthur.order() != Order::Follow || arthur.panicking();
        let gait = follow
            .as_deref()
            .and_then(Follow::mark_ahead)
            .map_or(Gait::Walk, gait_from_mark);
        let pace = pace(follow_gait(gait));
        npc.walk = pace;
        npc.run = pace;
        if let Some(mut follow) = follow {
            follow.hold(held);
        }
    }
}

/// Red's orders (X: "Down!", Z: "Wait"), and the trail cut when Red comes
/// back to him waiting.
pub(super) fn order_arthur(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    expedition: Res<State<Expedition>>,
    mut commands: Commands,
    stalkers: Query<(Entity, &Transform), With<Player>>,
    mut arthurs: Query<(Entity, &mut Arthur, &Transform, Option<&Follow>), Without<Player>>,
) {
    let (Ok((red, red_pose)), Ok((entity, mut arthur, pose, follow))) =
        (stalkers.single(), arthurs.single_mut())
    else {
        return;
    };
    if *expedition.get() != Expedition::UnderWay {
        return;
    }
    if keys.just_pressed(KeyCode::KeyX) {
        arthur.order_down(time.elapsed_secs());
    }
    if keys.just_pressed(KeyCode::KeyZ) {
        arthur.toggle_wait();
    }
    let back = red_pose.translation.xz().distance(pose.translation.xz()) < CUT_REACH;
    let trailing = follow.is_some_and(|follow| follow.trail().next().is_some());
    if arthur.order() == Order::Wait && back && trailing {
        // A fresh follow starts a fresh trail from where Red stands: the old
        // one is no line to walk any more.
        commands.entity(entity).insert(arthur_follow(red));
    }
}

/// Sets him off at the Ridge's panic beats.
pub(super) fn startle_arthur(
    time: Res<Time>,
    walk: Res<Walk>,
    mut arthurs: Query<(&mut Arthur, &Transform)>,
) {
    if walk.leg != Leg::Ridge {
        return;
    }
    for (mut arthur, pose) in &mut arthurs {
        arthur.startle(pose.translation.xz(), &PANIC_BEATS, time.elapsed_secs());
    }
}

/// What `move_arthur` reads of Arthur: what `gt_npc` wants this frame, what it
/// says he is doing, his pose and shown gait, and the trail he walks.
type WalkingArthur<'a> = (
    &'a mut Arthur,
    &'a NpcMove,
    &'a NpcState,
    &'a mut Transform,
    &'a mut Stride,
    Option<&'a Follow>,
);

/// Moves Arthur where `gt_npc` steered him this frame — along the trail, prone,
/// waiting or bolting — on the ground (or on whatever Red climbed) under him,
/// in the gait his order and the trail point he heads for give.
pub(super) fn move_arthur(
    time: Res<Time>,
    terrain: Res<Terrain>,
    solids: Query<(&Collider, &GlobalTransform), Without<Arthur>>,
    // A dying Arthur goes nowhere: his death motion has the body.
    mut arthurs: Query<WalkingArthur, Without<Dying>>,
) {
    let dt = time.delta_secs();
    for (mut arthur, wanted, state, mut pose, mut stride, follow) in &mut arthurs {
        let at = pose.translation.xz();
        let still = if stride.0.is_prone() {
            Gait::Prone
        } else {
            Gait::Idle
        };
        let (next, gait) = if let Some(next) = arthur.panic_step(at, dt) {
            (next, if next == at { Gait::Idle } else { Gait::Run })
        } else {
            let next = at + wanted.velocity * dt;
            let gait = match arthur.order() {
                Order::Down { .. } => Gait::Prone,
                Order::Wait => still,
                Order::Follow => match (state, follow) {
                    (NpcState::Following, Some(follow)) => {
                        let mark = follow.mark_ahead().unwrap_or_default();
                        follow_gait(gait_from_mark(mark))
                    }
                    _ => still,
                },
            };
            (next, gait)
        };
        stride.0 = gait;
        arthur.pace = if dt > 0.0 {
            next.distance(at) / dt
        } else {
            0.0
        };
        if next == at {
            continue;
        }
        let feet = pose.translation.y + STEP_HEIGHT;
        let radius = TOWNSFOLK_BODY[0].radius;
        let ground = terrain.mesh_height_at(next);
        let top = PILLARS
            .support_height(next, feet, radius, posed_pillars(solids.iter()))
            .map_or(ground, |top| top.max(ground));
        let heading = next - at;
        pose.translation = next.extend(top).xzy();
        pose.rotation = Quat::from_rotation_y(heading.x.atan2(heading.y));
    }
}

/// The gizmo group the trail is drawn with, for its own width and depth bias.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub(super) struct TrailGizmos;

/// The trail's points laid over the ground, rebuilt only when the trail
/// gains or spends a point (Precalculate once); the legs from Arthur to its
/// first point and from its last to Red are laid each frame.
#[derive(Default)]
pub(super) struct TrailLine {
    ends: Option<(usize, Vec2, Vec2)>,
    line: Vec<Vec3>,
}

/// Draws the faint line from Arthur along the trail to Red, so the player
/// sees what he will walk: the follower's own trail, which a cut or a hold
/// leaves where it is.
pub(super) fn draw_trail(
    mut gizmos: Gizmos<TrailGizmos>,
    terrain: Res<Terrain>,
    expedition: Res<State<Expedition>>,
    mut cache: Local<TrailLine>,
    stalkers: Query<&Transform, With<Player>>,
    arthurs: Query<(&Transform, Option<&Follow>), With<Arthur>>,
) {
    let (Ok(red), Ok((arthur, follow))) = (stalkers.single(), arthurs.single()) else {
        return;
    };
    if *expedition.get() != Expedition::UnderWay {
        return;
    }
    // No follow yet (its first frame, or just after a load) is an empty trail.
    let points = || follow.into_iter().flat_map(Follow::trail);
    let lay = |at: Vec2| at.extend(terrain.mesh_height_at(at) + TRAIL_LIFT).xzy();
    // The follower's trail has no length accessor: its first point, its last
    // and its count are the cache's key, read once a frame.
    let mut count = 0;
    let mut first = None;
    let mut last = None;
    for point in points() {
        first.get_or_insert(point);
        last = Some(point);
        count += 1;
    }
    let key = first
        .zip(last)
        .map(|(first, last)| (count, Vec2::from_array(first), Vec2::from_array(last)));
    if cache.ends != key {
        cache.ends = key;
        cache.line = points().map(|point| lay(Vec2::from_array(point))).collect();
    }
    let line = [lay(arthur.translation.xz())]
        .into_iter()
        .chain(cache.line.iter().copied())
        .chain([lay(red.translation.xz())]);
    gizmos.linestrip(line, TRAIL_COLOR);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Arthur's run from `at` over `seconds`, ordered down at `down` if given.
    fn bolt_from(at: Vec2, toward: Vec2, down: Option<f32>, seconds: f32) -> Vec2 {
        let mut arthur = Arthur::new();
        arthur.bolt(toward, 0.0);
        let (mut at, mut now, dt) = (at, 0.0, 0.05);
        let mut ordered = false;
        while now < seconds {
            if !ordered && down.is_some_and(|down| now >= down) {
                arthur.order_down(now);
                ordered = true;
            }
            arthur.settle(now);
            if let Some(next) = arthur.panic_step(at, dt) {
                at = next;
            }
            now += dt;
        }
        at
    }

    /// Arthur at `spot`, as `keep_arthur` spawns him: a steerable NPC whose
    /// trail comes from Red's.
    fn spawn_arthur(app: &mut App, spot: Vec3) -> Entity {
        let pose = Transform::from_translation(spot);
        app.world_mut()
            .spawn((
                Arthur::new(),
                Stride::default(),
                Npc {
                    stuck_s: f32::MAX,
                    ..Npc::new(pace(Gait::Walk), pace(Gait::Walk))
                },
                Body {
                    radius: TOWNSFOLK_BODY[0].radius,
                    tags: 0,
                },
                pose,
                GlobalTransform::from(pose),
            ))
            .id()
    }

    /// An app with Arthur's walking and `gt_npc`, on the walk's states.
    fn following_app(leg: Leg) -> App {
        use bevy::state::app::StatesPlugin;

        use crate::states::AppState;

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::transform::TransformPlugin,
            StatesPlugin,
            gt_npc::NpcPlugin::new(),
        ))
        .init_resource::<ButtonInput<KeyCode>>()
        .insert_state(AppState::InGame)
        .add_sub_state::<Expedition>()
        .insert_resource(Walk {
            leg,
            ..Walk::starting()
        })
        .insert_resource(Terrain::new());
        add_arthur(&mut app);
        app
    }

    #[test]
    // In the world: Red walks 40 m along the Chapter 4 track and Arthur,
    // starting where Red did, follows on the ground 10 m behind.
    fn arthur_walks_red_s_trail_in_the_world() {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;

        use crate::world::chapter_four_track;

        let terrain = Terrain::new();
        let track = chapter_four_track();
        let (start, toward) = (track[7], (track[8] - track[7]).normalize());
        let ground = |at: Vec2| at.extend(terrain.mesh_height_at(at)).xzy();
        let mut app = following_app(Leg::Breach);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            50,
        )))
        .insert_resource(terrain.clone());
        let red_pose = Transform::from_translation(ground(start));
        let red = app
            .world_mut()
            .spawn((
                Player::default(),
                TrailMark::default(),
                red_pose,
                GlobalTransform::from(red_pose),
            ))
            .id();
        let arthur = spawn_arthur(&mut app, ground(start));
        for frame in 0..=800 {
            let walked = (frame as f32 * 0.05 * 1.8).min(40.0);
            let mut entity = app.world_mut().entity_mut(red);
            let at = start + toward * walked;
            *entity.get_mut::<Transform>().expect("Red") = Transform::from_translation(ground(at));
            entity.get_mut::<Locomotion>().expect("a gait").gait = Gait::Walk;
            app.update();
        }
        let pose = app.world().get::<Transform>(arthur).expect("Arthur");
        let behind = (start + toward * 40.0).distance(pose.translation.xz());
        assert!((behind - FOLLOW_GAP).abs() < 0.6, "{behind} m behind");
        let below = terrain.mesh_height_at(pose.translation.xz()) - pose.translation.y;
        assert!(below.abs() < 0.05, "on the ground, not {below} m off it");
    }

    #[test]
    // Arthur follows from the briefing to the rim; on the Sphere leg he is
    // gone, so his follow and its trail go with him.
    fn the_trail_is_kept_only_while_arthur_follows() {
        let mut app = following_app(Leg::Rim);
        let red_pose = Transform::default();
        let red = app
            .world_mut()
            .spawn((
                Player::default(),
                TrailMark::default(),
                red_pose,
                GlobalTransform::from(red_pose),
            ))
            .id();
        let arthur = spawn_arthur(&mut app, Vec3::ZERO);
        let step_to = |app: &mut App, x: f32| -> bool {
            app.world_mut()
                .get_mut::<Transform>(red)
                .expect("Red")
                .translation
                .x = x;
            app.update();
            app.world().get::<Follow>(arthur).is_some()
        };
        assert!(step_to(&mut app, 0.0), "followed on the rim");
        app.world_mut().resource_mut::<Walk>().leg = Leg::Sphere;
        assert!(!step_to(&mut app, 2.0), "the follow goes on the Sphere leg");
        assert!(!step_to(&mut app, 4.0), "and none comes back");
    }

    /// A walk under way on `leg`, Arthur and Red's trail far out in the Zone,
    /// with the systems that bring them home on a respawn or a load.
    fn walk_far_out(leg: Leg) -> App {
        use bevy::asset::AssetPlugin;
        use bevy::state::app::StatesPlugin;

        use crate::player::Respawn;
        use crate::states::AppState;

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            bevy::transform::TransformPlugin,
            StatesPlugin,
            gt_npc::NpcPlugin::new(),
        ))
        .init_asset::<bevy::world_serialization::WorldAsset>()
        .insert_state(AppState::InGame)
        .add_sub_state::<Expedition>()
        .insert_resource(Terrain::new())
        .insert_resource(Walk {
            leg,
            ..Walk::starting()
        })
        .insert_resource(Chapter::finished())
        .init_resource::<Finished>()
        .add_message::<SaveRestored>()
        .add_message::<Respawn>()
        .add_systems(Update, (super::super::end_on_restore, keep_arthur).chain());
        let root = app.world_mut().spawn(StoryRoot).id();
        let far = Vec2::new(-700.0, 30.0);
        let pose = Transform::from_translation(far.extend(0.0).xzy());
        let red = app
            .world_mut()
            .spawn((
                Player::default(),
                TrailMark::default(),
                pose,
                GlobalTransform::from(pose),
            ))
            .id();
        let mut arthur = Arthur::new();
        arthur.bolt(far + Vec2::X * 5.0, 0.0);
        let spot = pose.translation;
        app.world_mut().spawn((
            arthur,
            pose,
            GlobalTransform::from(pose),
            ChildOf(root),
            Npc {
                stuck_s: f32::MAX,
                ..Npc::new(pace(Gait::Walk), pace(Gait::Walk))
            },
            Body {
                radius: TOWNSFOLK_BODY[0].radius,
                tags: 0,
            },
            arthur_follow(red),
        ));
        app.world_mut()
            .resource_mut::<NextState<Expedition>>()
            .set(Expedition::UnderWay);
        // Two points of Red's trail for the follow to lose.
        app.update();
        app.world_mut()
            .get_mut::<Transform>(red)
            .expect("Red")
            .translation = (far + Vec2::X * 2.0).extend(spot.y).xzy();
        app.update();
        app
    }

    /// Arthur stands at the door, alone and calm, his follow and its trail are
    /// gone and the walk is off.
    fn assert_home(app: &mut App) {
        let mut arthurs = app.world_mut().query::<(&Transform, &Arthur)>();
        let spots: Vec<(Vec2, bool)> = arthurs
            .iter(app.world())
            .map(|(pose, arthur)| (pose.translation.xz(), arthur.panic.is_some()))
            .collect();
        assert_eq!(spots.len(), 1, "{spots:?}");
        assert!(spots[0].0.distance(waiting_spot()) < 1e-3, "{spots:?}");
        assert!(!spots[0].1, "he no longer bolts");
        let mut follows = app.world_mut().query_filtered::<Entity, With<Follow>>();
        assert_eq!(
            follows.iter(app.world()).count(),
            0,
            "the follow and its trail are gone"
        );
        assert_eq!(
            *app.world().resource::<State<Expedition>>().get(),
            Expedition::Off
        );
    }

    #[test]
    fn a_restored_save_puts_arthur_back_at_the_door_and_ends_the_walk() {
        // As `restore_progress` leaves it for a save of an unfinished walk.
        let mut app = walk_far_out(Leg::Waiting);
        app.world_mut().write_message(SaveRestored);
        app.update();
        app.update();
        assert_home(&mut app);
    }

    #[test]
    // With no save to load (the web, or none yet), a death on the walk
    // respawns: the walk starts over from the door, not half-run.
    fn a_respawn_on_the_walk_starts_it_over_from_the_door() {
        let mut app = walk_far_out(Leg::Ridge);
        app.world_mut().write_message(crate::player::Respawn);
        app.update();
        app.update();
        assert_eq!(app.world().resource::<Walk>().leg, Leg::Waiting);
        assert_home(&mut app);
    }

    #[test]
    // A sacrifice skipped in the rim's first second leaves the leg on the
    // Rim a moment longer; the grinder has taken him, so he must not be
    // brought back to the door (and run for the grinder a second time).
    fn the_rim_never_brings_arthur_back_once_the_grinder_has_him() {
        let mut app = walk_far_out(Leg::Rim);
        let mut arthurs = app.world_mut().query_filtered::<Entity, With<Arthur>>();
        let taken: Vec<Entity> = arthurs.iter(app.world()).collect();
        for arthur in taken {
            app.world_mut().despawn(arthur);
        }
        app.update();
        app.update();
        let mut arthurs = app.world_mut().query::<&Arthur>();
        assert_eq!(arthurs.iter(app.world()).count(), 0);
    }

    #[test]
    fn each_beat_sets_him_off_once() {
        let beat = PANIC_BEATS[0];
        let mut arthur = Arthur::new();
        arthur.startle(beat.at + Vec2::X * (PANIC_REACH + 0.5), &PANIC_BEATS, 0.0);
        assert!(arthur.panic.is_none(), "not yet");
        arthur.startle(beat.at, &PANIC_BEATS, 1.0);
        assert_eq!(arthur.panic.map(|panic| panic.toward), Some(beat.toward));
        arthur.order_down(1.5);
        arthur.startle(beat.at, &PANIC_BEATS, 2.0);
        assert!(arthur.panic.is_none(), "once only");
    }

    #[test]
    fn down_holds_him_four_seconds() {
        let mut arthur = Arthur::new();
        arthur.order_down(10.0);
        arthur.settle(10.0 + DOWN_SECONDS - 0.1);
        assert!(matches!(arthur.order(), Order::Down { .. }));
        arthur.settle(10.0 + DOWN_SECONDS);
        assert_eq!(arthur.order(), Order::Follow);
        // X again stands him up at once.
        arthur.order_down(20.0);
        arthur.order_down(21.0);
        assert_eq!(arthur.order(), Order::Follow);
    }

    #[test]
    fn wait_holds_him_until_z_again() {
        let mut arthur = Arthur::new();
        arthur.toggle_wait();
        arthur.settle(1000.0);
        assert_eq!(arthur.order(), Order::Wait);
        arthur.toggle_wait();
        assert_eq!(arthur.order(), Order::Follow);
    }

    #[test]
    fn a_panic_ordered_down_in_time_stops_short() {
        let toward = Vec2::new(7.0, 0.0);
        let at = bolt_from(Vec2::ZERO, toward, Some(1.0), 4.0);
        assert!(at.x <= 4.6, "stopped at {at}");
    }

    #[test]
    fn a_panic_unanswered_reaches_its_mark() {
        let toward = Vec2::new(7.0, 0.0);
        assert!(bolt_from(Vec2::ZERO, toward, None, 4.0).distance(toward) < 1e-3);
        // A "Down!" after 1.5 s comes too late.
        assert!(bolt_from(Vec2::ZERO, toward, Some(1.6), 4.0).distance(toward) < 1e-3);
    }

    #[test]
    fn every_gait_survives_its_trail_mark() {
        for gait in [
            Gait::Idle,
            Gait::Walk,
            Gait::Run,
            Gait::CrouchIdle,
            Gait::CrouchWalk,
            Gait::Jump,
            Gait::Crawl,
            Gait::Prone,
            Gait::Climb,
        ] {
            assert_eq!(gait_from_mark(gait as u32), gait, "{gait:?}");
        }
        assert_eq!(gait_from_mark(u32::MAX), Gait::Walk);
    }

    #[test]
    fn he_walks_crawls_and_runs_as_red_did_but_no_faster_than_he_can_catch_up() {
        assert_eq!(follow_gait(Gait::Prone), Gait::Crawl);
        assert_eq!(follow_gait(Gait::Climb), Gait::Walk);
        assert_eq!(follow_gait(Gait::CrouchIdle), Gait::Walk);
        assert_eq!(follow_gait(Gait::CrouchWalk), Gait::Walk);
        assert_eq!(pace(Gait::Crawl), Player::default().crawl_speed);
        assert_eq!(pace(Gait::Walk), Player::default().walk_speed);
        assert_eq!(pace(Gait::Run), CATCH_UP);
    }
}
