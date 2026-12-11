//! Golden trace of Roadside's pose overlay (`death_rig.rs`), recorded on today's
//! code before the `gt_anim` swap and compared line for line after it.
//!
//! [`rows`] plays 33 scripted runs through the real overlay systems
//! (`capture_dying_rigs`, `pose_dying_rigs`, `pose_dying_bones`, in the game's
//! chain) on a hand-built rig: the model and 17 bones (the 14 role bones of the
//! rig, `thigh.extra` under the hips, `hand.L` under the left forearm and
//! `prop` under the chest, the last three with no role), each with a seeded
//! rotation, under a body that is moved, turned and scaled. A run is 30 frames
//! of the living at 1/60 s, the death, frames to `motion.length() + 0.5 s`, the
//! respawn (the trigger taken off) and 4 more frames. The runs:
//!
//! - `<rig>-<motion>`: both rigs times all 8 death motions (16), a body turned
//!   0.7 rad about Y;
//! - `lying-<rig>-<motion>`: the body parent turned 2.1 rad and the model lying
//!   (a base rotation of 1.4 rad about X, so that a toppling motion keeps its
//!   place and lie and only scales): the four toppling motions on both rigs (8),
//!   then the four others on the stalker's rig (4), which still move the model;
//! - `late-...`: the rig tagged 0.5 s after the death began (2);
//! - `pair`: two bodies dying, the second 0.3 s after the first (1);
//! - `clip-...`: the clip rewrites the hips and the role-less `hand.L` to a
//!   seeded turn before every update, as `a_death_poses_the_rig_and_a_respawn_
//!   restores_it` does (2).
//!
//! Rows (floats in Rust's `{}`; a transform is `tx ty tz rx ry rz rw sx sy sz`):
//!
//! - `frame,<run>,<n>,<FNV-1a of the transform bits of every model and bone>`
//!   after every update;
//! - `pose,<run>,<n>,<model>,<each bone>` (per body, in order) after every 6th
//!   update and after every update from the first respawn on.
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline before the gt_anim overlay swap" --nocapture --ignored record_overlay_trace
//! grep -h '^TRACE overlay ' <job log> | cut -d' ' -f3- > tests/fixtures/overlay_trace.csv
//! ```
//!
//! and compares it with `pwq test overlay_trace_matches_the_fixture`. The
//! comparison is of strings, exact by design: the crate must give the same
//! `f32`s, to the last bit. Only the [`adapter`] module is ported. The seeded
//! inputs use no trigonometric function (a splitmix64 and `normalize`), so a
//! row differs only through the code under trace.

use std::path::Path;

use bevy::prelude::*;
use gt_playtest::golden::{
    FNV_OFFSET, assert_lines_match, fnv1a, fnv1a_from, print_recording, read_fixture,
};

use super::dying::BoneRole;
use super::{DeathMotion, Rig};

/// Everything the `gt_anim` overlay swap rewrites: the systems, the trigger
/// and the tag on the rig.
mod adapter {
    use bevy::ecs::system::RunSystemOnce;
    use bevy::prelude::*;

    use gt_anim::{OverlayPlugin, OverlaySystems, OverlayTree, tag_role_bones};

    use crate::player::animation::{
        DeathClock, DeathMotion, Dying, Rig, death_rig, write_dying_poses,
    };

    /// One body with its model and bones, in the skeleton's order.
    pub(super) struct Rigged {
        pub body: Entity,
        pub model: Entity,
        pub bones: Vec<Entity>,
    }

    /// An app with the death clock, the pose writer and the crate's overlay,
    /// ordered as the game orders them.
    pub(super) fn new_app() -> App {
        let mut app = App::new();
        app.init_resource::<DeathClock>()
            .add_plugins(OverlayPlugin)
            .add_systems(PostUpdate, write_dying_poses)
            .configure_sets(
                PostUpdate,
                (OverlaySystems::Capture, OverlaySystems::Lay).after(write_dying_poses),
            );
        app
    }

    /// A body at `body` with a model at `model` and a bone per `skeleton`
    /// entry (name, parent's index, transform), the rig not yet tagged.
    pub(super) fn spawn_rig(
        app: &mut App,
        rig: Rig,
        body: Transform,
        model: Transform,
        skeleton: &[(String, Option<usize>, Transform)],
    ) -> Rigged {
        let world = app.world_mut();
        let body = world.spawn(body).id();
        let model = world.spawn((death_rig(rig), model, ChildOf(body))).id();
        let mut bones: Vec<Entity> = Vec::new();
        for (name, parent, transform) in skeleton {
            let parent = parent.map_or(model, |index| bones[index]);
            let bone = world
                .spawn((Name::new(name.clone()), *transform, ChildOf(parent)))
                .id();
            bones.push(bone);
        }
        Rigged { body, model, bones }
    }

    /// Tags the rig's role bones (the late run does it after the pose began).
    pub(super) fn tag(app: &mut App, model: Entity) {
        app.world_mut()
            .run_system_once(move |mut commands: Commands, tree: OverlayTree| {
                tag_role_bones(&mut commands, model, &tree);
            })
            .expect("tags the rig");
    }

    /// Inserts `Dying { motion, t0, at, yaw }` at the clock: the trigger of
    /// the game's `RolePose` writer.
    pub(super) fn begin(app: &mut App, body: Entity, motion: DeathMotion, yaw: f32) {
        let t0 = app.world().resource::<DeathClock>().0;
        let at = app
            .world()
            .get::<Transform>(body)
            .expect("the body")
            .translation;
        app.world_mut().entity_mut(body).insert(Dying {
            motion,
            t0,
            at,
            yaw,
        });
    }

    /// Takes the trigger off: the respawn.
    pub(super) fn end(app: &mut App, body: Entity) {
        app.world_mut().entity_mut(body).remove::<Dying>();
    }

    /// Advances the death clock and runs one update.
    pub(super) fn step(app: &mut App, seconds: f32) {
        app.world_mut().resource_mut::<DeathClock>().0 += seconds;
        app.update();
    }
}

use adapter::Rigged;

/// The seconds one frame lasts.
const DT: f32 = 1.0 / 60.0;
/// The frames of the living before the death.
const LIVING: usize = 30;
/// The frames run after the respawn.
const AFTER: usize = 4;
/// The seconds past the motion's length before the respawn.
const LINGER: f32 = 0.5;

/// splitmix64: the inputs' only source of numbers.
struct Seed(u64);

impl Seed {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number in `[-1, 1)`.
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 23) as f32 - 1.0
    }

    /// A turn of up to about 90 degrees about any axis.
    fn turn(&mut self) -> Quat {
        let (x, y, z) = (self.unit(), self.unit(), self.unit());
        Quat::from_xyzw(x, y, z, 2.0 + self.unit()).normalize()
    }
}

/// The rig's bones as (name, parent's index, seeded transform): the 14 role
/// bones in `BoneRole::ALL` order, then three that play no role.
fn skeleton(rig: Rig, salt: u64) -> Vec<(String, Option<usize>, Transform)> {
    // The parent of each role, by its place in the order (hips, spine, chest,
    // head, left arm, left forearm, right arm, right forearm, left leg, ...).
    const PARENTS: [Option<usize>; BoneRole::COUNT] = [
        None,
        Some(0),
        Some(1),
        Some(2),
        Some(2),
        Some(4),
        Some(2),
        Some(6),
        Some(0),
        Some(8),
        Some(9),
        Some(0),
        Some(11),
        Some(12),
    ];
    let mut seed = Seed(0x0ddb_a11 ^ salt);
    let mut bone = |name: &str, parent: Option<usize>| {
        let translation = Vec3::new(seed.unit(), seed.unit(), seed.unit()) * 0.3;
        let scale = Vec3::ONE + Vec3::new(seed.unit(), seed.unit(), seed.unit()) * 0.1;
        let transform = Transform {
            translation,
            rotation: seed.turn(),
            scale,
        };
        (name.to_owned(), parent, transform)
    };
    let mut bones: Vec<_> = BoneRole::ALL
        .into_iter()
        .zip(PARENTS)
        .map(|(role, parent)| bone(rig.bone(role), parent))
        .collect();
    bones.push(bone("thigh.extra", Some(0)));
    bones.push(bone("hand.L", Some(5)));
    bones.push(bone("prop", Some(2)));
    bones
}

/// One body in a run.
struct Actor {
    rig: Rig,
    motion: DeathMotion,
    yaw: f32,
    body: Transform,
    model: Transform,
    /// The frame the death begins on.
    begin: usize,
    /// Frames after the death began when the rig is tagged; `None`: tagged at once.
    tag_after: Option<usize>,
}

impl Actor {
    /// The frame the respawn happens on.
    fn end(&self) -> usize {
        self.begin + ((self.motion.length() + LINGER) * 60.0).round() as usize
    }
}

/// The body of the ordinary runs: moved, turned 0.7 rad and not scaled.
fn standing_body() -> Transform {
    Transform::from_xyz(5.0, 1.0, -3.0).with_rotation(Quat::from_rotation_y(0.7))
}

/// The model of a standing character, scaled to its height.
fn standing_model() -> Transform {
    Transform::from_scale(Vec3::splat(1.84))
}

/// The model of a character already lying prone.
fn lying_model() -> Transform {
    Transform {
        translation: Vec3::new(0.0, 0.22, -0.85),
        rotation: Quat::from_rotation_x(1.4),
        scale: Vec3::splat(1.84),
    }
}

fn actor(rig: Rig, motion: DeathMotion) -> Actor {
    Actor {
        rig,
        motion,
        yaw: 0.9,
        body: standing_body(),
        model: standing_model(),
        begin: LIVING,
        tag_after: None,
    }
}

fn lying(rig: Rig, motion: DeathMotion) -> Actor {
    Actor {
        body: Transform::from_xyz(5.0, 1.0, -3.0).with_rotation(Quat::from_rotation_y(2.1)),
        model: lying_model(),
        ..actor(rig, motion)
    }
}

/// `tx ty tz rx ry rz rw sx sy sz`.
fn text(transform: &Transform) -> String {
    let t = transform.translation;
    let r = transform.rotation;
    let s = transform.scale;
    format!(
        "{} {} {} {} {} {} {} {} {} {}",
        t.x, t.y, t.z, r.x, r.y, r.z, r.w, s.x, s.y, s.z
    )
}

/// The transform bits, folded into `hash`.
fn fold(hash: u64, transform: &Transform) -> u64 {
    let t = transform.translation.to_array();
    let r = transform.rotation.to_array();
    let s = transform.scale.to_array();
    t.into_iter().chain(r).chain(s).fold(hash, |hash, value| {
        fnv1a_from(hash, &value.to_bits().to_le_bytes())
    })
}

fn transform(app: &App, entity: Entity) -> Transform {
    *app.world().get::<Transform>(entity).expect("spawned")
}

/// Plays one run: its rows, `frame` after every update and `pose` on the 6th.
fn play(name: &str, actors: &[Actor], clip: bool) -> Vec<String> {
    let mut app = adapter::new_app();
    let rigged: Vec<Rigged> = actors
        .iter()
        .zip(0u64..)
        .map(|(actor, salt)| {
            let skeleton = skeleton(actor.rig, salt);
            let rigged =
                adapter::spawn_rig(&mut app, actor.rig, actor.body, actor.model, &skeleton);
            if actor.tag_after.is_none() {
                adapter::tag(&mut app, rigged.model);
            }
            rigged
        })
        .collect();
    let respawned = actors.iter().map(Actor::end).min().unwrap_or(0);
    let frames = actors.iter().map(Actor::end).max().unwrap_or(0) + AFTER;
    let mut clip_seed = Seed(fnv1a(name.as_bytes()));
    let mut rows = Vec::new();
    for n in 0..frames {
        for (actor, rigged) in actors.iter().zip(&rigged) {
            if n == actor.begin {
                adapter::begin(&mut app, rigged.body, actor.motion, actor.yaw);
            }
            if actor
                .tag_after
                .is_some_and(|after| n == actor.begin + after)
            {
                adapter::tag(&mut app, rigged.model);
            }
            if n == actor.end() {
                adapter::end(&mut app, rigged.body);
            }
            if clip {
                // The clip writes the hips and a hand afresh each frame.
                for index in [0, 15] {
                    app.world_mut()
                        .get_mut::<Transform>(rigged.bones[index])
                        .expect("a bone")
                        .rotation = clip_seed.turn();
                }
            }
        }
        adapter::step(&mut app, DT);
        let all = || {
            rigged
                .iter()
                .flat_map(|body| std::iter::once(body.model).chain(body.bones.iter().copied()))
        };
        let hash = all().fold(FNV_OFFSET, |hash, entity| {
            fold(hash, &transform(&app, entity))
        });
        rows.push(format!("frame,{name},{n},{hash:016x}"));
        if n % 6 == 0 || n >= respawned {
            let poses: Vec<String> = all().map(|entity| text(&transform(&app, entity))).collect();
            rows.push(format!("pose,{name},{n},{}", poses.join(",")));
        }
    }
    rows
}

fn rig_name(rig: Rig) -> String {
    format!("{rig:?}").to_lowercase()
}

fn motion_name(motion: DeathMotion) -> String {
    format!("{motion:?}").to_lowercase()
}

/// Every run, in order.
fn rows() -> Vec<String> {
    let rigs = [Rig::Stalker, Rig::Humanoid];
    let mut rows = Vec::new();
    for rig in rigs {
        for motion in DeathMotion::ALL {
            let name = format!("{}-{}", rig_name(rig), motion_name(motion));
            rows.extend(play(&name, &[actor(rig, motion)], false));
        }
    }
    for rig in rigs {
        for motion in DeathMotion::ALL.into_iter().filter(|m| m.topples()) {
            let name = format!("lying-{}-{}", rig_name(rig), motion_name(motion));
            rows.extend(play(&name, &[lying(rig, motion)], false));
        }
    }
    for motion in DeathMotion::ALL.into_iter().filter(|m| !m.topples()) {
        let name = format!("lying-stalker-{}", motion_name(motion));
        rows.extend(play(&name, &[lying(Rig::Stalker, motion)], false));
    }
    for (rig, motion) in [
        (Rig::Stalker, DeathMotion::Grinder),
        (Rig::Humanoid, DeathMotion::Slump),
    ] {
        let late = Actor {
            tag_after: Some(30),
            ..actor(rig, motion)
        };
        let name = format!("late-{}-{}", rig_name(rig), motion_name(motion));
        rows.extend(play(&name, &[late], false));
    }
    let first = actor(Rig::Stalker, DeathMotion::Grinder);
    let second = Actor {
        yaw: -1.3,
        body: Transform::from_xyz(-8.0, 0.5, 4.0).with_rotation(Quat::from_rotation_y(-0.4)),
        begin: LIVING + 18,
        ..actor(Rig::Humanoid, DeathMotion::Heat)
    };
    rows.extend(play("pair", &[first, second], false));
    for (rig, motion) in [
        (Rig::Stalker, DeathMotion::Jelly),
        (Rig::Humanoid, DeathMotion::Ghost),
    ] {
        let name = format!("clip-{}-{}", rig_name(rig), motion_name(motion));
        rows.extend(play(&name, &[actor(rig, motion)], true));
    }
    rows
}

/// Prints the rows, each marked for the controller's `grep` and `cut`, then
/// how many of each kind there are.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_overlay_trace() {
    let rows = rows();
    let counts: Vec<(&str, usize)> = ["frame", "pose"]
        .into_iter()
        .map(|kind| {
            (
                kind,
                rows.iter().filter(|row| row.starts_with(kind)).count(),
            )
        })
        .collect();
    print_recording("overlay", &rows);
    for (kind, count) in counts {
        println!("ROWS overlay {kind} {count}");
    }
}

/// Today's overlay against the committed recording, line for line.
#[test]
fn overlay_trace_matches_the_fixture() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/overlay_trace.csv"
    ));
    let recorded = read_fixture(
        path,
        "pwq test --single \"golden baseline before the gt_anim overlay swap\" --nocapture \
         --ignored record_overlay_trace",
    );
    assert_lines_match("overlay_trace.csv", &recorded, &rows());
}

/// The recording only means something if the same code writes the same rows.
#[test]
fn overlay_trace_is_deterministic() {
    assert_eq!(rows(), rows());
}

/// The rows of one run, as their comma-separated fields.
fn run_rows<'a>(rows: &'a [String], kind: &str, run: &str) -> Vec<Vec<&'a str>> {
    rows.iter()
        .map(|row| row.split(',').collect::<Vec<_>>())
        .filter(|fields| fields[0] == kind && fields[1] == run)
        .collect()
}

/// The scripts reach what they script, so a trace that matches is a trace of
/// something.
#[test]
fn the_overlay_script_reaches_what_it_scripts() {
    let rows = rows();
    let runs: Vec<&str> = {
        let mut names: Vec<&str> = rows
            .iter()
            .filter(|row| row.starts_with("frame,"))
            .map(|row| row.split(',').nth(1).expect("a run"))
            .collect();
        names.dedup();
        names
    };
    assert_eq!(runs.len(), 33);
    for run in &runs {
        let frames = run_rows(&rows, "frame", run);
        let hash = |n: usize| frames[n][3];
        // The living are not touched, and the respawn gives the pose back.
        assert!(
            (1..LIVING).all(|n| hash(n) == hash(0)) || run.starts_with("clip-"),
            "{run}"
        );
        let last = frames.len() - 1;
        if !run.starts_with("clip-") && *run != "pair" {
            assert!(
                (last - AFTER + 1..=last).all(|n| hash(n) == hash(0)),
                "{run}"
            );
        }
        // The death moved something, whatever the motion.
        assert!((LIVING..last - AFTER).any(|n| hash(n) != hash(0)), "{run}");
        // 17 bones and the model, per body.
        let bodies = if *run == "pair" { 2 } else { 1 };
        for pose in run_rows(&rows, "pose", run) {
            assert_eq!(pose.len(), 3 + 18 * bodies, "{run}");
        }
    }
    // A body already lying keeps its place and lie when the motion topples.
    let root =
        |fields: &[&str]| -> String { fields[3].split(' ').take(7).collect::<Vec<_>>().join(" ") };
    for run in runs.iter().filter(|run| {
        run.starts_with("lying-")
            && ["ghost", "lightning", "heat", "slump"]
                .iter()
                .any(|m| run.ends_with(*m))
    }) {
        let poses = run_rows(&rows, "pose", run);
        assert!(
            poses.iter().all(|pose| root(pose) == root(&poses[0])),
            "{run}"
        );
    }
    // The late run's bones are tagged halfway through the motion: until then
    // none is held, so every bone still has the pose it lived in.
    let late = run_rows(&rows, "pose", "late-stalker-grinder");
    let bones_at = |n: usize| -> Vec<&str> {
        let pose = late.iter().find(|pose| pose[2] == n.to_string());
        pose.expect("a pose row").iter().skip(4).copied().collect()
    };
    assert_eq!(bones_at(LIVING + 24), bones_at(0), "no bone is held yet");
    assert_ne!(
        bones_at(LIVING + 120),
        bones_at(0),
        "the tagged bones are posed"
    );
}
