//! Golden traces of Roadside's pillar collision, recorded on today's code
//! before the `gt_collision` swap and compared bit for bit after it.
//!
//! [`query_rows`] sweeps every pillar query over a [`scene`] of generated
//! pillar files and hand-made solids, probe by probe: a digest of every
//! answer, per query, body and feet height, and the telling answers on a
//! coarser lattice in full. [`course`] walks the real `move_player` down a
//! course of solids it climbs, walks through, crawls under, jumps beneath,
//! rolls into and slides along, one row a frame.
//!
//! The controller records the fixtures:
//!
//! ```text
//! pwq test --single "golden baseline" --nocapture --ignored record_collision_traces
//! grep -h '^TRACE query ' <job log> | cut -d' ' -f3- > tests/fixtures/collision_query_trace.csv
//! grep -h '^TRACE stalker ' <job log> | cut -d' ' -f3- > tests/fixtures/stalker_trace.csv
//! ```
//!
//! and compares them with `pwq test collision_traces_match_the_fixtures`. The
//! comparison is of strings, exact by design: the crate must give the same
//! `f32`s, to the last bit. Only the [`adapter`] module is ported.

use std::f32::consts::FRAC_PI_4;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;

use super::actions::{AvatarAction, ROLL_BODY};
use super::camera::stalker_orbit;
use super::{Gait, Locomotion, PRONE, Player, STANDING, move_player};
use crate::world::{Body, Collider, Pillar, Terrain, Unclimbable, Weight};

/// A scene as the queries read it; the number tags a supporting collider.
type Scene<'a> = [(&'a Collider, &'a GlobalTransform, u8)];

/// Everything the `gt_collision` swap rewrites: one function a query.
mod adapter {
    use bevy::prelude::*;

    use super::super::STANDING;
    use super::super::actions::{body_fits, ceiling_feet, headroom_obstruction};
    use super::Scene;
    use crate::world::{Body, Collider, Pillar};

    fn solids<'a>(
        scene: &'a Scene<'a>,
    ) -> impl Iterator<Item = (&'a Collider, &'a GlobalTransform)> {
        scene.iter().map(|&(collider, pose, _)| (collider, pose))
    }

    fn posed<'a>(scene: &'a Scene<'a>) -> impl Iterator<Item = Pillar> + 'a {
        solids(scene).flat_map(|(collider, pose)| collider.posed(pose))
    }

    pub fn push_out(scene: &Scene, point: Vec2, feet: f32, body: Body) -> Vec2 {
        crate::world::push_out(point, feet, body, solids(scene))
    }

    pub fn fence_out(scene: &Scene, point: Vec2, feet: f32, body: Body) -> Vec2 {
        crate::world::fence_out(point, feet, body, solids(scene))
    }

    pub fn support_height(scene: &Scene, point: Vec2, feet: f32, radius: f32) -> Option<f32> {
        crate::world::support_height(point, feet, radius, solids(scene))
    }

    pub fn support(scene: &Scene, point: Vec2, feet: f32, radius: f32) -> Option<(f32, u8)> {
        crate::world::support(point, feet, radius, scene.iter().copied())
    }

    pub fn climb_top(
        scene: &Scene,
        point: Vec2,
        feet: f32,
        body: Body,
        toward: Vec2,
    ) -> Option<f32> {
        crate::world::climb_top(point, feet, body, toward, solids(scene))
    }

    pub fn fits(scene: &Scene, feet: Vec3, body: Body) -> bool {
        body_fits(feet, body, posed(scene))
    }

    /// Today's query knows only the standing body.
    pub fn obstruction(scene: &Scene, feet: Vec3, body: Body) -> Option<Pillar> {
        assert_eq!(
            (body.radius, body.height),
            (STANDING.radius, STANDING.height)
        );
        headroom_obstruction(feet, posed(scene))
    }

    pub fn ceiling(scene: &Scene, feet: Vec3, body: Body) -> Option<f32> {
        ceiling_feet(feet, body, posed(scene))
    }
}

// --- the query sweep ---

const ROCK: &[Pillar] = include!("../world/pillars/rock_4m.rs");
const WATCHTOWER: &[Pillar] = include!("../world/pillars/zone_watchtower.rs");
const CAR: &[Pillar] = include!("../world/pillars/armored_vehicle.rs");
const CHECKPOINT: &[Pillar] = include!("../world/pillars/uhd_checkpoint.rs");
/// The car's and the checkpoint's pillar files are in model units: the scales
/// the game poses them with, and the checkpoint's ground in those units.
const CAR_SCALE: f32 = 5.2;
const CHECKPOINT_SCALE: f32 = 11.0;
const CHECKPOINT_DATUM: f32 = -0.41;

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

/// A log to step over: five low cylinders in a row.
fn log() -> &'static [Pillar] {
    Box::leak(Box::new([-1.0, -0.5, 0.0, 0.5, 1.0].map(|x| Pillar {
        x,
        ..post(0.3, 0.0, 0.3)
    })))
}

fn leaked(pillar: Pillar) -> &'static [Pillar] {
    Box::leak(Box::new([pillar]))
}

/// The colliders swept, with their tags: a scaled rock, a watchtower's split
/// columns, a tilted car, the checkpoint's fence, a log, a branch and a roof.
fn scene() -> Vec<(Collider, GlobalTransform, u8)> {
    let at = |x: f32, y: f32, z: f32| Transform::from_xyz(x, y, z);
    let yawed = |pose: Transform, yaw: f32| pose.with_rotation(Quat::from_rotation_y(yaw));
    let tilted =
        at(0.0, 0.0, 14.0).with_rotation(Quat::from_euler(EulerRot::YXZ, -0.4, 0.08, 0.03));
    [
        (
            ROCK,
            yawed(at(0.0, 0.0, 0.0), 0.7).with_scale(Vec3::splat(3.0)),
        ),
        (WATCHTOWER, yawed(at(14.0, 0.0, 0.0), 1.2)),
        (CAR, tilted.with_scale(Vec3::splat(CAR_SCALE))),
        (
            CHECKPOINT,
            at(14.0, -CHECKPOINT_DATUM * CHECKPOINT_SCALE, 14.0)
                .with_scale(Vec3::splat(CHECKPOINT_SCALE)),
        ),
        (log(), at(-8.0, 0.0, 0.0)),
        (leaked(post(0.2, 1.0, 1.3)), at(-8.0, 0.0, 6.0)),
        (leaked(post(1.5, 2.2, 2.6)), at(-8.0, 0.0, 12.0)),
    ]
    .into_iter()
    .zip(1..)
    .map(|((pillars, pose), tag)| (Collider(pillars), GlobalTransform::from(pose), tag))
    .collect()
}

/// The probes step this far, in meters.
const PROBE_STEP: f32 = 0.5;
/// Off the scene's symmetric lines.
const PROBE_OFFSET: f32 = 0.13;
/// Every how many probes, each way, a telling answer is kept in full (2 m).
const KEPT_EVERY: usize = 4;
const FEET: [f32; 3] = [0.0, 0.35, 2.0];

/// A probe on the ground plane, and whether it is on the kept lattice.
struct Probe {
    at: Vec2,
    kept: bool,
}

/// Every half meter over the posed pillars' bounds, grown by 2 m.
fn probes(scene: &Scene) -> Vec<Probe> {
    let (mut low, mut high) = (Vec2::INFINITY, Vec2::NEG_INFINITY);
    for &(collider, pose, _) in scene {
        for pillar in collider.posed(pose) {
            low = low.min(pillar.xz() - pillar.radius);
            high = high.max(pillar.xz() + pillar.radius);
        }
    }
    let from = low - 2.0 + PROBE_OFFSET;
    let count = ((high + 2.0 - from) / PROBE_STEP).floor().as_uvec2() + 1;
    let probes: Vec<Probe> = (0..count.y as usize)
        .flat_map(|z| (0..count.x as usize).map(move |x| (x, z)))
        .map(|(x, z)| Probe {
            at: from + Vec2::new(x as f32, z as f32) * PROBE_STEP,
            kept: x % KEPT_EVERY == 0 && z % KEPT_EVERY == 0,
        })
        .collect();
    assert!(probes.len() <= 8_000, "{} probes", probes.len());
    probes
}

#[derive(Clone, Copy)]
enum Query {
    PushOut,
    FenceOut,
    SupportHeight,
    Support,
    /// Toward the compass direction this many eighths round.
    ClimbTop(u8),
    Fits,
    Ceiling,
    Obstruction,
}

/// An optional answer's text, and whether it tells anything.
fn found(answer: Option<String>) -> (String, bool) {
    match answer {
        Some(text) => (text, true),
        None => ("none".to_string(), false),
    }
}

impl Query {
    fn all() -> impl Iterator<Item = Query> {
        [
            Query::PushOut,
            Query::FenceOut,
            Query::SupportHeight,
            Query::Support,
        ]
        .into_iter()
        .chain((0..8).map(Query::ClimbTop))
        .chain([Query::Fits, Query::Ceiling, Query::Obstruction])
    }

    fn name(self) -> String {
        match self {
            Query::PushOut => "push_out".into(),
            Query::FenceOut => "fence_out".into(),
            Query::SupportHeight => "support_height".into(),
            Query::Support => "support".into(),
            Query::ClimbTop(eighth) => format!("climb_top_{eighth}"),
            Query::Fits => "fits".into(),
            Query::Ceiling => "ceiling".into(),
            Query::Obstruction => "obstruction".into(),
        }
    }

    /// The answer's text, and whether it tells anything: a point moved, a
    /// thing found, a body that does not fit.
    fn ask(self, scene: &Scene, at: Vec2, feet: f32, body: Body) -> (String, bool) {
        let stood = Vec3::new(at.x, feet, at.y);
        let moved = |to: Vec2| (format!("{};{}", to.x, to.y), to != at);
        match self {
            Query::PushOut => moved(adapter::push_out(scene, at, feet, body)),
            Query::FenceOut => moved(adapter::fence_out(scene, at, feet, body)),
            Query::SupportHeight => found(
                adapter::support_height(scene, at, feet, body.radius).map(|top| top.to_string()),
            ),
            Query::Support => found(
                adapter::support(scene, at, feet, body.radius)
                    .map(|(top, tag)| format!("{top};{tag}")),
            ),
            Query::ClimbTop(eighth) => {
                let toward = Vec2::from_angle(f32::from(eighth) * FRAC_PI_4);
                found(adapter::climb_top(scene, at, feet, body, toward).map(|top| top.to_string()))
            }
            Query::Fits => {
                let fits = adapter::fits(scene, stood, body);
                (fits.to_string(), !fits)
            }
            Query::Ceiling => {
                found(adapter::ceiling(scene, stood, body).map(|limit| limit.to_string()))
            }
            Query::Obstruction => found(
                adapter::obstruction(scene, stood, body)
                    .map(|p| format!("{};{};{};{};{}", p.x, p.z, p.radius, p.bottom, p.top)),
            ),
        }
    }
}

/// FNV-1a, 64 bit, carried on from `hash`.
fn fnv1a(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The sweep: a digest line per query, body and feet over every probe's row,
/// and the telling rows on the kept lattice.
fn query_rows() -> (Vec<String>, Vec<String>) {
    let owned = scene();
    let scene: Vec<_> = owned
        .iter()
        .map(|(collider, pose, tag)| (collider, pose, *tag))
        .collect();
    let probes = probes(&scene);
    let (mut digests, mut rows) = (Vec::new(), Vec::new());
    let bodies = [
        ("standing", STANDING),
        ("prone", PRONE),
        ("roll", ROLL_BODY),
    ];
    for query in Query::all() {
        // Today only the standing body asks for an obstruction.
        let asked = match query {
            Query::Obstruction => &bodies[..1],
            _ => &bodies[..],
        };
        for &(body_name, body) in asked {
            for feet in FEET {
                let name = query.name();
                let mut hash = 0xcbf2_9ce4_8422_2325;
                for probe in &probes {
                    let (answer, telling) = query.ask(&scene, probe.at, feet, body);
                    let Vec2 { x, y: z } = probe.at;
                    let row = format!("{name},{body_name},{x},{z},{feet},{answer}");
                    hash = fnv1a(fnv1a(hash, row.as_bytes()), b"\n");
                    if probe.kept && telling {
                        rows.push(row);
                    }
                }
                digests.push(format!(
                    "digest,{name},{body_name},{feet},{hash:016x},{}",
                    probes.len()
                ));
            }
        }
    }
    (digests, rows)
}

// --- the stalker's course ---

/// One frame of the course.
struct Step {
    at: Vec3,
    gait: Gait,
    grounded: bool,
    action: AvatarAction,
}

/// The app that runs [`move_player`] at 20 Hz.
struct Course {
    app: App,
    stalker: Entity,
    steps: Vec<Step>,
    held: Vec<KeyCode>,
}

/// Where the course's roof stands, and how high its underside is over the
/// ground there.
const ROOF_Z: f32 = -18.0;
const ROOF_BOTTOM: f32 = 2.3;
/// The fence runs between these two points of the ground plane.
const FENCE: [Vec2; 2] = [Vec2::new(-3.0, -27.0), Vec2::new(3.0, -30.0)];

impl Course {
    /// The stalker at (0, 0) walking toward -Z at a rock, a light solid, a low
    /// branch, a roof, a post and a fence, each on the ground under it.
    fn new() -> Self {
        const ROCK: &[Pillar] = &[Pillar::centered(0.4, 1.2)];
        const BRANCH: &[Pillar] = &[post(0.6, 0.6, 0.9)];
        const ROOF: &[Pillar] = &[post(1.5, ROOF_BOTTOM, ROOF_BOTTOM + 0.4)];
        const POST: &[Pillar] = &[post(0.3, 0.0, 1.5)];
        const FENCE_POST: &[Pillar] = &[post(0.3, 0.0, 2.0)];

        let terrain = Terrain::new();
        let on_ground = |at: Vec2, lift: f32| {
            let pose = Transform::from_xyz(at.x, terrain.height_at(at.x, at.y) + lift, at.y);
            (pose, GlobalTransform::from(pose))
        };
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, move_player);
        let world = app.world_mut();
        let ahead = |z: f32| Vec2::new(0.0, z);
        world.spawn((Collider(ROCK), on_ground(ahead(-5.0), 0.6)));
        world.spawn((Collider(ROCK), Weight(50.0), on_ground(ahead(-9.0), 0.6)));
        world.spawn((Collider(BRANCH), on_ground(ahead(-13.0), 0.0)));
        world.spawn((Collider(ROOF), on_ground(ahead(ROOF_Z), 0.0)));
        world.spawn((Collider(POST), on_ground(ahead(-23.0), 0.0)));
        let [from, to] = FENCE;
        let posts = (from.distance(to) / 0.5).ceil() as u32;
        for index in 0..=posts {
            let at = from.lerp(to, index as f32 / posts as f32);
            world.spawn((Collider(FENCE_POST), Unclimbable, on_ground(at, 0.0)));
        }
        world.spawn((Transform::default(), stalker_orbit(0.0, Vec3::ZERO)));
        let stalker = world
            .spawn((
                Player::default(),
                Locomotion {
                    grounded: true,
                    ..default()
                },
                on_ground(Vec2::ZERO, 0.0).0,
            ))
            .id();
        app.insert_resource(terrain);
        Self {
            app,
            stalker,
            steps: Vec::new(),
            held: Vec::new(),
        }
    }

    /// One frame with `keys` held.
    fn frame(&mut self, keys: &[KeyCode]) {
        let mut input = self.app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.clear();
        for &key in self.held.iter().filter(|key| !keys.contains(key)) {
            input.release(key);
        }
        for &key in keys {
            input.press(key);
        }
        self.held = keys.to_vec();
        self.app.update();
        let world = self.app.world();
        let pose = world
            .get::<Transform>(self.stalker)
            .expect("the stalker's pose");
        let motion = world
            .get::<Locomotion>(self.stalker)
            .expect("the stalker's locomotion");
        self.steps.push(Step {
            at: pose.translation,
            gait: motion.gait,
            grounded: motion.grounded,
            action: motion.action,
        });
    }

    fn hold(&mut self, keys: &[KeyCode], frames: usize) {
        for _ in 0..frames {
            self.frame(keys);
        }
    }

    /// Holds `keys` until the stalker is at `z` or beyond it, toward -Z, but
    /// no longer than 20 s: a stuck course shows in the milestones.
    fn walk_to(&mut self, keys: &[KeyCode], z: f32) {
        for _ in 0..400 {
            self.frame(keys);
            if self.steps.last().is_some_and(|step| step.at.z <= z) {
                break;
            }
        }
    }

    /// `key` for one frame, then nothing for `frames`.
    fn tap(&mut self, key: KeyCode, frames: usize) {
        self.frame(&[key]);
        self.hold(&[], frames);
    }
}

/// Walks the course. The ordinary walks end where they get to, not after a
/// count of frames, so that each obstacle is met whatever the ground's pace.
fn course() -> Vec<Step> {
    let mut course = Course::new();
    let walk = [KeyCode::KeyW];
    // Climbs the rock, drops off it and walks through the light solid.
    course.walk_to(&walk, -11.2);
    // Crawls in under the branch.
    course.hold(&[KeyCode::ControlLeft, KeyCode::KeyW], 60);
    // Stays down until clear of it, then walks on under the roof.
    course.walk_to(&walk, -17.5);
    // Jumps into the roof.
    course.tap(KeyCode::Space, 20);
    course.walk_to(&walk, -20.4);
    // A forward roll into the post.
    course.tap(KeyCode::Digit2, 20);
    // Over the post and up to the fence, then along it.
    course.walk_to(&walk, -26.8);
    course.hold(&[KeyCode::KeyW, KeyCode::KeyA], 80);
    course.steps
}

/// The course as rows: `frame,x,y,z,gait,grounded,action`.
fn stalker_rows() -> Vec<String> {
    course()
        .iter()
        .enumerate()
        .map(|(frame, step)| {
            let Vec3 { x, y, z } = step.at;
            format!(
                "{frame},{x},{y},{z},{:?},{},{:?}",
                step.gait, step.grounded, step.action
            )
        })
        .collect()
}

// --- the tests ---

/// Prints both fixtures, each line marked for the controller's `grep` and
/// `cut`.
#[test]
#[ignore = "records the fixtures; the controller runs it"]
fn record_collision_traces() {
    let (digests, rows) = query_rows();
    // The harness may have left its own words on the line.
    println!();
    for line in digests.iter().chain(&rows) {
        println!("TRACE query {line}");
    }
    for line in stalker_rows() {
        println!("TRACE stalker {line}");
    }
}

/// The course meets what it was laid out to meet: a trace that walked past an
/// obstacle would compare equal and prove nothing about it.
#[test]
fn the_course_meets_every_obstacle() {
    let steps = course();
    let near = |step: &Step, z: f32, reach: f32| (step.at.z - z).abs() < reach;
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
    let head_room = ground + ROOF_BOTTOM - STANDING.height;
    // A clamped jump stops a hair under the underside.
    assert!(
        steps
            .iter()
            .filter(|step| !step.grounded && near(step, ROOF_Z, 1.5))
            .any(|step| (head_room - step.at.y).abs() < 0.01),
        "jumps into the roof"
    );
    let rolled = steps
        .iter()
        .rposition(|step| step.action == AvatarAction::Roll)
        .expect("rolls");
    // The step after the last rolling one is where the post left the stalker;
    // a free tap roll would carry on past it.
    assert!(
        near(&steps[rolled + 1], -21.75, 0.25),
        "the post stops the roll"
    );
    // The fence's line, and the side of it the course starts on.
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
}

/// Today's collision against the committed recordings, line for line.
#[test]
fn collision_traces_match_the_fixtures() {
    let (digests, rows) = query_rows();
    let queries: Vec<String> = digests.into_iter().chain(rows).collect();
    for (file, replayed) in [
        ("collision_query_trace.csv", queries),
        ("stalker_trace.csv", stalker_rows()),
    ] {
        let path = format!("{}/tests/fixtures/{file}", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(&path).unwrap_or_else(|error| {
            panic!(
                "no collision trace at {path} ({error}). Record it with:\n\
                 pwq test --single \"golden baseline before the gt_collision swap\" --nocapture \
                 --ignored record_collision_traces"
            )
        });
        let recorded: Vec<&str> = text.lines().collect();
        for (line, (golden, new)) in recorded.iter().zip(&replayed).enumerate() {
            assert_eq!(new, golden, "{file}, line {}", line + 1);
        }
        assert_eq!(replayed.len(), recorded.len(), "the lines of {file}");
    }
}
