//! A golden trace of the stalker's walking motor, recorded on today's code
//! before the `gt_collision` walker replaces it and compared bit for bit
//! after.
//!
//! [`scenes`] drives the real `move_player` through twelve scenes, one row a
//! frame: the gaits on flat ground, a run at three frame lengths, a course of
//! solids, the rolls, a soft leg, a bog and a load, deep water, hills, a click
//! order, a cut scene and a death holding the body, a pickup kept and lost,
//! and the map's edge.
//!
//! The columns are `scene,frame,dt,x,y,z,qx,qy,qz,qw,vx,vz,vy,grounded,gait,
//! posture,action,jump_pose,roll,effort,mud_effort,pickup,order`: the feet, the
//! rotation, the planar and vertical velocity, the motion's enums, the roll
//! (`pose:dx:dz:clip_time`), the effort easings, the pickup's `elapsed` and the
//! click order's remaining length (`-` where there is none).
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline before the walker swap" --nocapture --ignored record_motion_trace
//! grep -h '^TRACE motion ' <job log> | cut -d' ' -f3- > tests/fixtures/motion_trace.csv
//! ```
//!
//! and compares it with `pwq test motion_trace_matches_the_fixture`. The
//! comparison is of strings, exact by design: the walker must give the same
//! `f32`s, to the last bit. Only the [`adapter`] module is ported.

use std::time::Duration;

use bevy::prelude::*;

use super::camera::stalker_orbit;
use super::effort::CarryLoad;
use super::orders::STALKER_ARRIVAL;
use super::{
    DeathMotion, EDGE_MARGIN, Gait, Locomotion, Maimed, Mired, MoveOrder, Player, dying,
    ground_position, move_player,
};
use crate::states::CutScene;
use crate::world::{Collider, Pillar, TERRAIN_HALF_SIZE, Terrain, Unclimbable, Weight};

/// Everything the `gt_collision` swap rewrites: how a `Locomotion` is built,
/// read and given a pickup.
mod adapter {
    use bevy::prelude::*;

    use crate::player::Locomotion;
    use crate::player::actions::{AvatarAction, PickupState};
    use crate::zone::collect::{Collectible, Hoard};

    /// A stalker standing on the ground.
    pub fn grounded() -> Locomotion {
        Locomotion {
            motion: gt_collision::Walker {
                grounded: true,
                ..default()
            },
            ..default()
        }
    }

    /// What the stalker is doing; a pickup reads `busy`.
    pub fn action(locomotion: &Locomotion) -> String {
        match locomotion.action {
            AvatarAction::Busy => "busy".to_string(),
            other => format!("{other:?}"),
        }
    }

    /// `-`, or the roll's `pose:dx:dz:clip_time`.
    pub fn roll(locomotion: &Locomotion) -> String {
        locomotion.roll.map_or("-".to_string(), |roll| {
            format!(
                "{:?}:{}:{}:{}",
                roll.pose,
                roll.direction.x,
                roll.direction.y,
                roll.clip_time()
            )
        })
    }

    /// The columns from `vx` to `mud_effort`.
    pub fn motion(locomotion: &Locomotion) -> String {
        let velocity = locomotion.planar_velocity;
        format!(
            "{},{},{},{},{:?},{:?},{},{:?},{},{},{}",
            velocity.x,
            velocity.y,
            locomotion.vertical_speed,
            locomotion.grounded,
            locomotion.gait,
            locomotion.posture,
            action(locomotion),
            locomotion.jump_pose,
            roll(locomotion),
            locomotion.effort,
            locomotion.mud_effort,
        )
    }

    /// A pickup under way, as the save's test builds one.
    pub fn set_pickup(locomotion: &mut Locomotion) {
        locomotion.action = AvatarAction::Busy;
        locomotion.pickup = Some(PickupState {
            target: Collectible {
                hoard: Hoard::Artifact,
                id: 3,
            },
            at: Vec3::ZERO,
            feet: Vec3::ZERO,
            elapsed: 0.2,
            committed: false,
        });
    }
}

const W: KeyCode = KeyCode::KeyW;
const A: KeyCode = KeyCode::KeyA;
const D: KeyCode = KeyCode::KeyD;
const S: KeyCode = KeyCode::KeyS;
const SHIFT: KeyCode = KeyCode::ShiftLeft;
const ALT: KeyCode = KeyCode::AltLeft;
const CTRL: KeyCode = KeyCode::ControlLeft;
const SPACE: KeyCode = KeyCode::Space;
const ROLL_FORWARD: KeyCode = KeyCode::Digit2;
const ROLL_BACK: KeyCode = KeyCode::Digit3;
const ROLL_LEFT: KeyCode = KeyCode::KeyQ;
const ROLL_RIGHT: KeyCode = KeyCode::KeyE;

/// Frame lengths, in seconds.
const DT_60: f32 = 1.0 / 60.0;
const DT_30: f32 = 1.0 / 30.0;
const DT_144: f32 = 1.0 / 144.0;
const DT_LONG: f32 = 0.25;

/// What a frame left, for the checks of what each scene meets.
struct Step {
    at: Vec3,
    gait: Gait,
    grounded: bool,
    action: String,
    space: bool,
}

/// One scene: a stalker, the world's ground, and the frames it has run.
struct Scene {
    app: App,
    stalker: Entity,
    name: &'static str,
    frame: usize,
    held: Vec<KeyCode>,
    rows: Vec<String>,
    steps: Vec<Step>,
    marks: Vec<(&'static str, usize)>,
}

impl Scene {
    /// The stalker on the ground at `start`, the camera turned to `yaw`.
    fn new(name: &'static str, start: Vec2, yaw: f32) -> Self {
        let terrain = Terrain::new();
        let feet = ground_position(&terrain, Vec3::new(start.x, 0.0, start.y));
        let mut app = App::new();
        app.init_resource::<Time>()
            .insert_resource(terrain)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, move_player);
        let world = app.world_mut();
        world.spawn((Transform::default(), stalker_orbit(yaw, Vec3::ZERO)));
        let stalker = world
            .spawn((
                Player::default(),
                adapter::grounded(),
                Transform::from_translation(feet),
            ))
            .id();
        Self {
            app,
            stalker,
            name,
            frame: 0,
            held: Vec::new(),
            rows: Vec::new(),
            steps: Vec::new(),
            marks: Vec::new(),
        }
    }

    /// One frame of `dt` seconds with `keys` held.
    fn frame(&mut self, keys: &[KeyCode], dt: f32) {
        let mut input = self.app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.clear();
        for &key in self.held.iter().filter(|key| !keys.contains(key)) {
            input.release(key);
        }
        for &key in keys {
            input.press(key);
        }
        self.held = keys.to_vec();
        self.app
            .world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(dt));
        self.app.world_mut().run_schedule(Update);
        self.record(keys, dt);
    }

    fn record(&mut self, keys: &[KeyCode], dt: f32) {
        let world = self.app.world();
        let pose = world
            .get::<Transform>(self.stalker)
            .expect("the stalker's pose");
        let locomotion = world
            .get::<Locomotion>(self.stalker)
            .expect("the stalker's locomotion");
        let order = world
            .get::<MoveOrder>(self.stalker)
            .expect("the stalker's order");
        let Vec3 { x, y, z } = pose.translation;
        let rotation = pose.rotation;
        let (qx, qy, qz, qw) = (rotation.x, rotation.y, rotation.z, rotation.w);
        let pickup = locomotion
            .pickup
            .map_or("-".to_string(), |pickup| pickup.elapsed.to_string());
        let remaining = if order.has_waypoints() {
            order.remaining(pose.translation.xz()).to_string()
        } else {
            "-".to_string()
        };
        self.rows.push(format!(
            "{},{},{dt},{x},{y},{z},{qx},{qy},{qz},{qw},{},{pickup},{remaining}",
            self.name,
            self.frame,
            adapter::motion(locomotion),
        ));
        self.steps.push(Step {
            at: pose.translation,
            gait: locomotion.gait,
            grounded: locomotion.grounded,
            action: adapter::action(locomotion),
            space: keys.contains(&SPACE),
        });
        self.frame += 1;
    }

    fn hold(&mut self, keys: &[KeyCode], frames: usize, dt: f32) {
        for _ in 0..frames {
            self.frame(keys, dt);
        }
    }

    /// Holds `keys` until the stalker is at `z` or beyond it, toward -Z, but
    /// no longer than 1,200 frames: a stuck scene shows in its checks.
    fn walk_to(&mut self, keys: &[KeyCode], z: f32, dt: f32) {
        for _ in 0..1200 {
            self.frame(keys, dt);
            if self.steps.last().is_some_and(|step| step.at.z <= z) {
                break;
            }
        }
    }

    /// `key` for one frame, then nothing for `frames`.
    fn tap(&mut self, key: KeyCode, frames: usize, dt: f32) {
        self.frame(&[key], dt);
        self.hold(&[], frames, dt);
    }

    /// Names the next frame, for the checks.
    fn mark(&mut self, name: &'static str) {
        self.marks.push((name, self.steps.len()));
    }

    /// The frame a mark named.
    fn marked(&self, name: &str) -> usize {
        self.marks
            .iter()
            .find(|(mark, _)| *mark == name)
            .map(|&(_, frame)| frame)
            .unwrap_or_else(|| panic!("scene {} has no mark {name}", self.name))
    }

    /// A solid standing on the ground at `at`, `lift` above it.
    fn spawn(&mut self, pillars: &'static [Pillar], at: Vec2, lift: f32) -> Entity {
        let ground = self.app.world().resource::<Terrain>().height_at(at.x, at.y);
        let pose = Transform::from_xyz(at.x, ground + lift, at.y);
        self.app
            .world_mut()
            .spawn((Collider(pillars), pose, GlobalTransform::from(pose)))
            .id()
    }

    fn insert(&mut self, bundle: impl Bundle) {
        self.app.world_mut().entity_mut(self.stalker).insert(bundle);
    }

    fn remove<C: Component>(&mut self) {
        self.app.world_mut().entity_mut(self.stalker).remove::<C>();
    }

    /// A click order over `waypoints` from where the stalker stands.
    fn give_order(&mut self, waypoints: Vec<Vec2>) {
        let world = self.app.world_mut();
        let feet = world
            .get::<Transform>(self.stalker)
            .expect("the stalker's pose")
            .translation;
        world
            .get_mut::<MoveOrder>(self.stalker)
            .expect("the stalker's order")
            .give(waypoints, feet.xz(), false, STALKER_ARRIVAL);
    }

    fn set_pickup(&mut self) {
        let mut locomotion = self
            .app
            .world_mut()
            .get_mut::<Locomotion>(self.stalker)
            .expect("the stalker's locomotion");
        adapter::set_pickup(&mut locomotion);
    }
}

/// A cylinder standing on its entity.
const fn post(radius: f32, bottom: f32, top: f32) -> Pillar {
    Pillar {
        x: 0.0,
        z: 0.0,
        radius,
        bottom,
        top,
    }
}

/// Where the course's roof stands, and how high its underside is over the
/// ground there.
const ROOF_Z: f32 = -18.0;
const ROOF_BOTTOM: f32 = 2.3;
/// The fence runs between these two points of the ground plane.
const FENCE: [Vec2; 2] = [Vec2::new(-3.0, -40.0), Vec2::new(3.0, -43.0)];

/// Flat ground: nothing, then each gait for a second.
fn gaits() -> Scene {
    let mut scene = Scene::new("gaits", Vec2::ZERO, 0.0);
    scene.hold(&[], 10, DT_60);
    scene.hold(&[W], 60, DT_60);
    scene.hold(&[W, SHIFT], 60, DT_60);
    scene.hold(&[W, ALT], 60, DT_60);
    scene.hold(&[W, CTRL], 60, DT_60);
    scene.hold(&[], 30, DT_60);
    scene
}

/// The camera turned: the keys are relative to it.
fn turned() -> Scene {
    let mut scene = Scene::new("turned", Vec2::ZERO, 0.9);
    scene.hold(&[W, D], 60, DT_60);
    scene.hold(&[S], 30, DT_60);
    scene.hold(&[A, SHIFT], 40, DT_60);
    scene.hold(&[], 20, DT_60);
    scene
}

/// A run at three frame lengths and a long frame.
fn frames() -> Scene {
    let mut scene = Scene::new("frames", Vec2::ZERO, 0.0);
    scene.hold(&[W, SHIFT], 20, DT_30);
    scene.hold(&[W, SHIFT], 40, DT_144);
    scene.hold(&[W, SHIFT], 3, DT_LONG);
    scene.hold(&[W, SHIFT], 20, DT_60);
    scene
}

/// The stalker at (0, 0) walking toward -Z at a rock, a light solid, a low
/// branch, a roof, a ledge, a step too high to roll up, a post and a fence,
/// each on the ground under it. The walks end where they get to, not after a
/// count of frames, so each obstacle is met whatever the ground's pace.
fn course() -> Scene {
    const ROCK: &[Pillar] = &[Pillar::centered(0.4, 1.2)];
    const BRANCH: &[Pillar] = &[post(0.6, 0.6, 0.9)];
    const ROOF: &[Pillar] = &[post(1.5, ROOF_BOTTOM, ROOF_BOTTOM + 0.4)];
    const LEDGE: &[Pillar] = &[post(1.5, 0.0, 1.0)];
    const STEP: &[Pillar] = &[post(1.0, 0.0, 0.6)];
    const POST: &[Pillar] = &[post(0.3, 0.0, 1.5)];
    const FENCE_POST: &[Pillar] = &[post(0.3, 0.0, 2.0)];

    let mut scene = Scene::new("course", Vec2::ZERO, 0.0);
    let ahead = |z: f32| Vec2::new(0.0, z);
    scene.spawn(ROCK, ahead(-5.0), 0.6);
    let light = scene.spawn(ROCK, ahead(-9.0), 0.6);
    scene.app.world_mut().entity_mut(light).insert(Weight(50.0));
    scene.spawn(BRANCH, ahead(-13.0), 0.0);
    scene.spawn(ROOF, ahead(ROOF_Z), 0.0);
    scene.spawn(LEDGE, ahead(-24.0), 0.0);
    scene.spawn(STEP, ahead(-31.0), 0.0);
    scene.spawn(POST, ahead(-36.0), 0.0);
    let [from, to] = FENCE;
    let posts = (from.distance(to) / 0.5).ceil() as u32;
    for index in 0..=posts {
        let at = from.lerp(to, index as f32 / posts as f32);
        let fence_post = scene.spawn(FENCE_POST, at, 0.0);
        scene
            .app
            .world_mut()
            .entity_mut(fence_post)
            .insert(Unclimbable);
    }

    // Climbs the rock, drops off it and walks through the light solid.
    scene.walk_to(&[W], -11.2, DT_60);
    // Crawls in under the branch.
    scene.hold(&[CTRL, W], 180, DT_60);
    // Standing asked under the branch falls back to prone until clear.
    scene.walk_to(&[W], -17.5, DT_60);
    // Jumps into the roof, then crouches and walks on under it.
    scene.mark("roof-jump");
    scene.tap(SPACE, 20, DT_60);
    scene.hold(&[ALT, W], 30, DT_60);
    scene.hold(&[W], 20, DT_60);
    // Up the ledge and off it.
    scene.walk_to(&[W], -27.0, DT_60);
    scene.walk_to(&[W], -28.9, DT_60);
    // A forward roll the step stops, then over the step.
    scene.mark("step-roll");
    scene.tap(ROLL_FORWARD, 20, DT_60);
    scene.walk_to(&[W], -34.2, DT_60);
    // A forward roll the post stops, then over the post.
    scene.mark("post-roll");
    scene.tap(ROLL_FORWARD, 20, DT_60);
    scene.walk_to(&[W], -39.5, DT_60);
    // Along the fence.
    scene.hold(&[W, A], 80, DT_60);
    scene
}

/// The four tap rolls, a held roll steered by A, a roll at a long frame, and
/// the rolls the body refuses: with Space, prone and airborne.
fn rolls() -> Scene {
    let mut scene = Scene::new("rolls", Vec2::ZERO, 0.0);
    for key in [ROLL_FORWARD, ROLL_BACK, ROLL_LEFT, ROLL_RIGHT] {
        scene.tap(key, 40, DT_60);
    }
    scene.mark("held-roll");
    scene.hold(&[ROLL_FORWARD], 20, DT_60);
    scene.hold(&[ROLL_FORWARD, A], 130, DT_60);
    scene.hold(&[], 40, DT_60);
    scene.tap(ROLL_LEFT, 20, DT_30);
    scene.mark("jump-roll");
    scene.frame(&[SPACE, ROLL_FORWARD], DT_60);
    scene.hold(&[], 60, DT_60);
    scene.hold(&[CTRL], 30, DT_60);
    scene.mark("prone-roll");
    scene.frame(&[CTRL, ROLL_FORWARD], DT_60);
    scene.hold(&[CTRL], 10, DT_60);
    scene.frame(&[SPACE], DT_60);
    scene.hold(&[], 2, DT_60);
    scene.mark("air-roll");
    scene.frame(&[ROLL_BACK], DT_60);
    scene.hold(&[], 60, DT_60);
    scene
}

/// A soft leg, a bog's mud and a heavy load.
fn hindered() -> Scene {
    let mut scene = Scene::new("hindered", Vec2::ZERO, 0.0);
    scene.insert(Maimed);
    scene.mark("maimed");
    scene.hold(&[W], 40, DT_60);
    scene.hold(&[W, SHIFT], 40, DT_60);
    scene.tap(SPACE, 10, DT_60);
    scene.tap(ROLL_FORWARD, 10, DT_60);
    scene.hold(&[W, ALT], 40, DT_60);
    scene.mark("healed");
    scene.remove::<Maimed>();
    scene.insert(Mired);
    scene.hold(&[W, SHIFT], 60, DT_60);
    scene.remove::<Mired>();
    // The heaviest load `avatar_roll_load_scale` uses.
    scene.insert(CarryLoad(1.0));
    scene.tap(ROLL_FORWARD, 40, DT_60);
    scene.tap(SPACE, 60, DT_60);
    scene.hold(&[W, SHIFT], 60, DT_60);
    scene
}

/// Deep water, walking and crawling: in is refused, out is allowed.
fn water() -> Scene {
    let mut scene = Scene::new("water", Vec2::new(-1700.0, 760.0), 0.0);
    scene.hold(&[A], 60, DT_30);
    scene.hold(&[D], 60, DT_30);
    scene.hold(&[CTRL], 20, DT_30);
    scene.hold(&[CTRL, A], 60, DT_30);
    scene.hold(&[CTRL, D], 60, DT_30);
    scene
}

/// A run over the hills, with a jump on the way.
fn hills() -> Scene {
    // Where `walking_over_hills_keeps_stalker_and_camera_above_ground` starts,
    // the camera swung round so that W walks toward +X.
    let mut scene = Scene::new("hills", Vec2::new(0.0, 40.0), -std::f32::consts::FRAC_PI_2);
    for frame in 0..300 {
        if frame == 100 || frame == 200 {
            scene.frame(&[W, SHIFT, SPACE], DT_60);
        } else {
            scene.frame(&[W, SHIFT], DT_60);
        }
    }
    scene
}

/// A click order with a long frame, WASD taking over, and a roll cancelling a
/// second one.
fn orders() -> Scene {
    let mut scene = Scene::new("orders", Vec2::ZERO, 0.0);
    scene.give_order(vec![
        Vec2::new(0.0, -4.0),
        Vec2::new(3.0, -8.0),
        Vec2::new(3.0, -14.0),
    ]);
    scene.hold(&[], 60, DT_60);
    scene.frame(&[], DT_LONG);
    scene.hold(&[], 60, DT_60);
    scene.hold(&[W], 10, DT_60);
    // Over 9 m: the stalker runs.
    scene.give_order(vec![Vec2::new(3.0, -40.0)]);
    scene.hold(&[], 20, DT_60);
    scene.tap(ROLL_FORWARD, 40, DT_60);
    scene
}

/// A cut scene and a death each hold the body.
fn held() -> Scene {
    let mut scene = Scene::new("held", Vec2::ZERO, 0.0);
    scene.hold(&[W, SHIFT], 20, DT_60);
    scene
        .app
        .world_mut()
        .insert_resource(State::new(CutScene::Playing));
    scene.mark("cut-scene");
    scene.hold(&[W, SHIFT], 10, DT_60);
    scene.app.world_mut().remove_resource::<State<CutScene>>();
    scene.hold(&[W, SHIFT], 20, DT_60);
    scene.hold(&[CTRL, W], 30, DT_60);
    let pose = *scene
        .app
        .world()
        .get::<Transform>(scene.stalker)
        .expect("the stalker's pose");
    scene.insert(dying(DeathMotion::Slump, &pose, 0.0));
    scene.mark("death");
    scene.hold(&[CTRL, W], 5, DT_60);
    scene.remove::<super::Dying>();
    scene.hold(&[], 10, DT_60);
    scene
}

/// A pickup kept while the stalker stands, and lost to a step, a crouch, a
/// jump and a roll.
fn pickup() -> Scene {
    let mut scene = Scene::new("pickup", Vec2::ZERO, 0.0);
    scene.set_pickup();
    scene.mark("kept");
    scene.hold(&[], 5, DT_60);
    scene.mark("lost");
    scene.hold(&[W], 5, DT_60);
    scene.set_pickup();
    scene.hold(&[], 5, DT_60);
    scene.hold(&[ALT], 5, DT_60);
    scene.set_pickup();
    scene.tap(SPACE, 30, DT_60);
    scene.set_pickup();
    scene.tap(ROLL_RIGHT, 30, DT_60);
    scene
}

/// Running into the terrain's edge.
fn edge() -> Scene {
    let start = Vec2::new(TERRAIN_HALF_SIZE - EDGE_MARGIN - 3.0, 0.0);
    let mut scene = Scene::new("edge", start, 0.0);
    scene.hold(&[D, SHIFT], 120, DT_60);
    scene
}

/// The twelve scenes, in the order the fixture keeps them.
fn recordings() -> Vec<Scene> {
    vec![
        gaits(),
        turned(),
        frames(),
        course(),
        rolls(),
        hindered(),
        water(),
        hills(),
        orders(),
        held(),
        pickup(),
        edge(),
    ]
}

/// The rows of every scene.
fn scenes() -> Vec<String> {
    recordings()
        .into_iter()
        .flat_map(|scene| scene.rows)
        .collect()
}

// --- the tests ---

/// Prints the fixture, each line marked for the controller's `grep` and `cut`.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_motion_trace() {
    // The harness may have left its own words on the line.
    println!();
    for row in scenes() {
        println!("TRACE motion {row}");
    }
}

/// Today's motor against the committed recording, line for line.
#[test]
fn motion_trace_matches_the_fixture() {
    let path = format!(
        "{}/tests/fixtures/motion_trace.csv",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "no motion trace at {path} ({error}). Record it with:\n\
             pwq test --single \"golden baseline before the walker swap\" --nocapture \
             --ignored record_motion_trace"
        )
    });
    let recorded: Vec<&str> = text.lines().collect();
    let replayed = scenes();
    for (line, (golden, new)) in recorded.iter().zip(&replayed).enumerate() {
        assert_eq!(new, golden, "motion_trace.csv, line {}", line + 1);
    }
    assert_eq!(
        replayed.len(),
        recorded.len(),
        "the lines of motion_trace.csv"
    );
}

fn find<'a>(scenes: &'a [Scene], name: &str) -> &'a Scene {
    scenes
        .iter()
        .find(|scene| scene.name == name)
        .expect("the scene")
}

/// Where the roll started at `mark` stopped: the step after its last rolling
/// frame, within `frames` of the mark.
fn roll_end(scene: &Scene, mark: &str, frames: usize) -> Vec3 {
    let from = scene.marked(mark);
    let last = (from..from + frames)
        .rev()
        .find(|&frame| scene.steps[frame].action == "Roll")
        .expect("the roll starts");
    scene.steps[last + 1].at
}

/// How far the first roll from `mark` took the stalker, as the crow flies.
fn roll_length(scene: &Scene, mark: &str) -> f32 {
    let steps = &scene.steps;
    let first = (scene.marked(mark)..steps.len())
        .find(|&frame| steps[frame].action == "Roll")
        .expect("the roll starts");
    let last = (first..steps.len())
        .take_while(|&frame| steps[frame].action == "Roll")
        .last()
        .expect("the roll runs");
    steps[first - 1].at.xz().distance(steps[last + 1].at.xz())
}

/// The scenes meet what they were laid out to meet: a trace that walked past
/// an obstacle would compare equal and prove nothing about it.
#[test]
fn the_scenes_meet_what_they_test() {
    let all = recordings();

    let gaits = &find(&all, "gaits").steps;
    for gait in [Gait::Walk, Gait::Run, Gait::CrouchWalk, Gait::Crawl] {
        assert!(
            gaits.iter().any(|step| step.gait == gait),
            "gaits: {gait:?}"
        );
    }

    let course = find(&all, "course");
    let near = |step: &Step, z: f32, reach: f32| (step.at.z - z).abs() < reach;
    let steps = &course.steps;
    assert!(
        steps
            .iter()
            .any(|step| step.gait == Gait::Climb && near(step, -5.0, 1.0)),
        "climbs the rock"
    );
    assert!(
        steps
            .iter()
            .any(|step| step.gait == Gait::Crawl && near(step, -13.0, 0.9)),
        "crawls under the branch"
    );
    let ground = Terrain::new().height_at(0.0, ROOF_Z);
    let head_room = ground + ROOF_BOTTOM - 1.8;
    // A clamped jump stops a hair under the underside.
    assert!(
        steps
            .iter()
            .filter(|step| !step.grounded && near(step, ROOF_Z, 1.5))
            .any(|step| (head_room - step.at.y).abs() < 0.01),
        "jumps into the roof"
    );
    assert!(
        steps
            .iter()
            .any(|step| !step.grounded && !step.space && step.at.z < -25.0 && step.at.z > -27.0),
        "drops off the ledge"
    );
    // The roll body meets the step's edge at -29.18, the post's at -34.88.
    assert!(
        roll_end(course, "step-roll", 21).z > -29.25,
        "the step stops the roll"
    );
    assert!(
        (roll_end(course, "post-roll", 21).z + 34.88).abs() < 0.1,
        "the post stops the roll"
    );
    let [from, to] = FENCE;
    let normal = (to - from).perp().normalize();
    let side = |step: &Step| (step.at.xz() - from).dot(normal);
    assert!(
        steps.iter().all(|step| side(step) * side(&steps[0]) > 0.0),
        "never through the fence"
    );
    assert!(
        steps.iter().any(|step| side(step).abs() < 0.8),
        "reaches the fence"
    );

    let rolls = find(&all, "rolls");
    assert!(roll_length(rolls, "held-roll") > 2.5, "the held roll");
    for (mark, frames) in [("jump-roll", 61), ("prone-roll", 11), ("air-roll", 61)] {
        let from = rolls.marked(mark);
        assert!(
            rolls.steps[from..from + frames]
                .iter()
                .all(|step| step.action != "Roll"),
            "no roll after {mark}"
        );
    }

    let hindered = find(&all, "hindered");
    let soft = hindered.marked("maimed")..hindered.marked("healed");
    assert!(
        hindered.steps[soft]
            .iter()
            .all(|step| step.gait != Gait::Run),
        "no running on a soft leg"
    );

    let water = find(&all, "water");
    assert!(
        water.steps[..60].iter().all(|step| step.at.x >= -1700.0),
        "deep water holds the stalker out"
    );

    let held = find(&all, "held");
    for (mark, frames) in [("cut-scene", 10), ("death", 5)] {
        let from = held.marked(mark);
        assert!(
            held.steps[from..from + frames]
                .iter()
                .all(|step| step.action == "Overridden"),
            "held at {mark}"
        );
    }

    let pickup = find(&all, "pickup");
    let (kept, lost) = (pickup.marked("kept"), pickup.marked("lost"));
    assert!(
        pickup.steps[kept..lost]
            .iter()
            .all(|step| step.action == "busy"),
        "a standing stalker keeps the pickup"
    );
    assert!(
        pickup.steps[lost..lost + 5]
            .iter()
            .all(|step| step.action != "busy"),
        "a step loses it"
    );

    let edge = find(&all, "edge");
    let limit = TERRAIN_HALF_SIZE - EDGE_MARGIN;
    let farthest = edge
        .steps
        .iter()
        .map(|step| step.at.x)
        .fold(f32::MIN, f32::max);
    assert_eq!(farthest, limit, "reaches the edge and goes no further");
}
