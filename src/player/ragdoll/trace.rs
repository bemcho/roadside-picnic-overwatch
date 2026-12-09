//! Golden trace of Roadside's ragdoll body, recorded on today's code before the
//! `gt_ragdoll` swap and compared bit for bit after it.
//!
//! [`trace`] drops the stalker's body five ways on the real solver and writes
//! every part, bone and measure as it falls and comes to rest, gets it up from
//! two of those rests with both authored faces, braces the standing skin, and
//! sweeps the rest test across its four bounds.
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline before the gt_ragdoll swap" --nocapture --ignored record_ragdoll_trace
//! grep -h '^TRACE ragdoll ' <job log> | cut -d' ' -f3- > tests/fixtures/ragdoll_trace.csv
//! ```
//!
//! and compares it with `pwq test ragdoll_trace_matches_the_fixture`. The
//! comparison is of strings, exact by design: the crate must give the same
//! `f32`s, to the last bit. Only the [`adapter`] module is ported.

use std::time::Duration;

use avian3d::prelude::{Collider, Gravity, PhysicsPlugins, RigidBody, SubstepCount};
use bevy::{
    app::{TaskPoolOptions, TaskPoolPlugin},
    prelude::*,
    time::TimeUpdateStrategy,
};

use super::super::rig::{Rig, tests::stalker_fixture};
use super::{RestWindow, restore_pose};

/// Six seconds of the 120 Hz solver.
const TICKS: u32 = 720;
/// Parts and measures are written this often, whole poses less often.
const SAMPLE_EVERY: u32 = 24;
const POSE_EVERY: u32 = 120;

/// Everything the `gt_ragdoll` swap rewrites.
mod adapter {
    use bevy::prelude::*;

    use super::{RestWindow, Rig};

    pub fn resolve(world: &World, root: Entity) -> Option<Rig> {
        Rig::resolve(world, root)
    }

    pub fn metrics(rig: &Rig) -> [f32; 3] {
        [
            rig.raw_angular_peak,
            rig.max_joint_gap,
            rig.max_floor_penetration,
        ]
    }

    /// `try_recover`'s face and yaw, copied.
    pub fn facing(basis: Quat) -> (bool, f32) {
        let front = basis * Vec3::Z;
        let face_up = front.y > 0.0;
        let head = (basis * Vec3::Y).xz().normalize_or_zero();
        let heading = if front.y.abs() > 0.5 {
            if face_up { -head } else { head }
        } else {
            front.xz()
        };
        (face_up, heading.x.atan2(heading.y))
    }

    /// `sample_rise`'s ground fit, copied, on `height_at`.
    pub fn fit_to_ground(
        rig: &Rig,
        world: &mut World,
        fraction: f32,
        height_at: fn(Vec2) -> f32,
    ) -> f32 {
        let correction = rig
            .recovery_points(world)
            .iter()
            .map(|point| height_at(point.xz()) - point.y)
            .fold(f32::NEG_INFINITY, f32::max);
        if correction.abs() <= 0.18 {
            rig.align_recovery_support(world, fraction, correction);
        }
        correction
    }

    pub fn admits(supported: bool, linear: f32, angular: f32, core: f32, limbs: f32) -> bool {
        RestWindow::admits(supported, linear, angular, core, limbs)
    }

    pub fn rest_elapsed(rest: &RestWindow) -> f32 {
        rest.elapsed
    }

    pub fn rest_anchor(rest: &RestWindow) -> Vec<(Vec3, Quat)> {
        rest.anchor.clone()
    }
}

/// `rig::tests::proof_app`, copied, on one worker thread.
fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins.set(TaskPoolPlugin {
            task_pool_options: TaskPoolOptions::with_num_threads(1),
        }),
        TransformPlugin,
        PhysicsPlugins::default(),
    ))
    .insert_resource(Time::<Fixed>::from_hz(120.0))
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
    .insert_resource(SubstepCount(6))
    .insert_resource(Gravity(Vec3::ZERO));
    app.finish();
    app.cleanup();
    app.update();
    *app.world_mut().resource_mut::<TimeUpdateStrategy>() =
        TimeUpdateStrategy::ManualDuration(Duration::from_nanos(8_333_334));
    app
}

// `{}` prints the shortest text that reads back as the same `f32`.
fn join(values: impl IntoIterator<Item = f32>, separator: &str) -> String {
    let texts: Vec<String> = values.into_iter().map(|value| value.to_string()).collect();
    texts.join(separator)
}

fn csv(values: impl IntoIterator<Item = f32>) -> String {
    join(values, ",")
}

fn placed(translation: Vec3, rotation: Quat) -> String {
    csv(translation
        .to_array()
        .into_iter()
        .chain(rotation.to_array()))
}

struct Fall {
    name: &'static str,
    floor: Transform,
    root: Transform,
    height: fn(Vec2) -> f32,
    linear: Vec3,
    angular: Vec3,
    contact: Vec3,
    impulse: Vec3,
}

/// The measured rear start of `avatar_recovery_rear_slope_solver_probe`.
const SLOPE_ORIGIN: Vec3 = Vec3::new(993.6039, 1.8717015, -161.02177);
const SLOPE_GRADE: f32 = 0.10062;

fn falls() -> [Fall; 5] {
    let flat = |name: &'static str, impulse: Vec3| Fall {
        name,
        floor: Transform::from_xyz(0.0, -0.1, 0.0),
        root: Transform::from_xyz(0.0, 1.0, 0.0),
        height: |_| 0.0,
        linear: Vec3::ZERO,
        angular: Vec3::ZERO,
        contact: Vec3::new(0.0, 1.9, 0.0),
        impulse,
    };
    let tilt = Quat::from_rotation_z(SLOPE_GRADE.atan());
    [
        flat("front", 2.5 * Vec3::Z),
        flat("rear", -2.5 * Vec3::Z),
        Fall {
            contact: Vec3::new(0.1, 2.2, 0.0),
            ..flat("oblique", Vec3::new(1.8, 0.0, 1.8))
        },
        Fall {
            linear: Vec3::new(3.0, 0.0, 1.0),
            angular: Vec3::new(0.0, 2.0, 0.0),
            contact: Vec3::new(0.0, 2.4, 0.0),
            ..flat("carried", Vec3::new(0.0, 0.0, -3.0))
        },
        Fall {
            floor: Transform::from_translation(SLOPE_ORIGIN + tilt * Vec3::NEG_Y * 0.1)
                .with_rotation(tilt),
            root: Transform::from_translation(SLOPE_ORIGIN)
                .with_rotation(Quat::from_rotation_y(0.20826)),
            height: |p| SLOPE_ORIGIN.y + (p.x - SLOPE_ORIGIN.x) * SLOPE_GRADE,
            contact: SLOPE_ORIGIN + Vec3::new(-0.04964, 0.95, -0.23482),
            ..flat("slope", Vec3::new(0.78567, 0.0, 3.71789))
        },
    ]
}

/// A body that has been falling for [`TICKS`].
struct Fallen {
    app: App,
    root: Entity,
    rig: Rig,
}

fn fall_rows(rows: &mut Vec<String>, fall: &Fall) -> Fallen {
    let mut app = app();
    let world = app.world_mut();
    world.insert_resource(Gravity(Vec3::NEG_Y * 9.81));
    world.spawn((
        RigidBody::Static,
        Collider::cuboid(40.0, 0.2, 40.0),
        fall.floor,
    ));
    let root = stalker_fixture(world);
    *world.get_mut::<Transform>(root).expect("root") = fall.root;
    let mut rig = adapter::resolve(world, root).expect("fixture rig");
    rig.activate(world, fall.linear, fall.angular, fall.contact, fall.impulse);
    let mut rest = RestWindow::default();
    state_rows(
        rows,
        &format!("fall,{},start", fall.name),
        &rig,
        &rest,
        world,
    );
    for tick in 1..=TICKS {
        app.update();
        let world = app.world_mut();
        rig.sample(world);
        rig.measure_floor(fall.height);
        rest.observe(&rig, world, 1.0 / 120.0);
        rig.write_pose(world, 0.37);
        let head = format!("fall,{},{tick}", fall.name);
        if tick % SAMPLE_EVERY == 0 {
            state_rows(rows, &head, &rig, &rest, world);
        }
        if tick % POSE_EVERY == 0 {
            pose_rows(rows, &head, &rig, world);
        }
    }
    Fallen { app, root, rig }
}

fn state_rows(rows: &mut Vec<String>, head: &str, rig: &Rig, rest: &RestWindow, world: &World) {
    for (index, (position, rotation)) in rig.rest_pose().into_iter().enumerate() {
        rows.push(format!(
            "{head},body,{index},{}",
            placed(position, rotation)
        ));
    }
    let (linear, angular) = rig.speed(world);
    let (core, limbs) = rig.rest_pose_change(&adapter::rest_anchor(rest));
    let none = || "none".to_string();
    let hips = rig
        .hips(world)
        .map_or_else(none, |hips| placed(hips.translation, hips.rotation));
    let basis = rig
        .body_basis(world)
        .map_or_else(none, |basis| csv(basis.to_array()));
    rows.push(format!(
        "{head},state,{},{},{},{},{},{hips},{basis}",
        csv(adapter::metrics(rig)),
        csv([linear, angular]),
        rig.supported(world),
        adapter::rest_elapsed(rest),
        csv([core, limbs]),
    ));
}

fn pose_rows(rows: &mut Vec<String>, head: &str, rig: &Rig, world: &World) {
    let pose = rig.current_pose(world).expect("complete pose");
    for (index, (_, bone)) in pose.iter().enumerate() {
        rows.push(format!(
            "{head},bone,{index},{},{}",
            placed(bone.translation, bone.rotation),
            csv(bone.scale.to_array()),
        ));
    }
    for (bone, linear, angular) in rig.rest_diagnostics(world) {
        rows.push(format!("{head},diag,{bone},{}", csv([linear, angular])));
    }
}

fn rise_ground(p: Vec2) -> f32 {
    0.05 * p.x
}

/// The authored get-up from where the body lies, with both faces.
fn rise_rows(rows: &mut Vec<String>, name: &str, fallen: Fallen) {
    let Fallen {
        mut app,
        root,
        mut rig,
    } = fallen;
    let world = app.world_mut();
    let (face_up, yaw) = adapter::facing(rig.body_basis(world).expect("body basis"));
    rows.push(format!("facing,{name},{face_up},{yaw}"));
    // As `try_recover` does: stand the root on the ground under the hips,
    // turned that way, and put the resting skin back on it. Left where the
    // fall began, it would be too high for the ground fit ever to apply.
    let hips = rig.hips(world).expect("hips").translation;
    *world.get_mut::<Transform>(root).expect("root") =
        Transform::from_translation(hips.with_y(rise_ground(hips.xz())))
            .with_rotation(Quat::from_rotation_y(yaw));
    rig.write_pose(world, 1.0);
    let start = rig.current_pose(world).expect("resting pose");
    rig.teardown(world);
    let target = rig.bind_pose();
    for (face, face_up) in [("up", true), ("down", false)] {
        restore_pose(world, &start);
        let fractions = [0.0, 0.02]
            .into_iter()
            .chain((1..=20).map(|k| 0.05 * k as f32));
        for fraction in fractions {
            rig.recovery_pose(world, fraction, face_up, &start, &target);
            let fit = adapter::fit_to_ground(&rig, world, fraction, rise_ground);
            let head = format!("rise,{name},{face},{fraction}");
            rows.push(format!("{head},fit,{fit}"));
            sample_rows(rows, &head, &rig, world);
        }
    }
}

fn sample_rows(rows: &mut Vec<String>, head: &str, rig: &Rig, world: &World) {
    let pose = rig.current_pose(world).expect("complete pose");
    for (index, (_, bone)) in pose.iter().enumerate() {
        rows.push(format!(
            "{head},bone,{index},{}",
            placed(bone.translation, bone.rotation),
        ));
    }
    let points: Vec<String> = rig
        .recovery_points(world)
        .into_iter()
        .map(|point| join(point.to_array(), ";"))
        .collect();
    rows.push(format!(
        "{head},points,{},{}",
        points.len(),
        points.join(" ")
    ));
    let clearance: Vec<String> = rig
        .recovery_clearance(world)
        .into_iter()
        .map(|(center, radius)| join(center.to_array().into_iter().chain([radius]), ";"))
        .collect();
    rows.push(format!(
        "{head},clear,{},{}",
        clearance.len(),
        clearance.join(" ")
    ));
}

/// The brace over repeated calls, with two fresh animation writes between.
fn brace_rows(rows: &mut Vec<String>) {
    let mut world = World::new();
    let root = stalker_fixture(&mut world);
    let mut rig = adapter::resolve(&world, root).expect("fixture rig");
    let arm = rig.bind_pose()[6].0;
    for (call, strength) in (1..).zip([0.25, 0.5, 0.5, 1.0, 0.0, 0.7, 0.7]) {
        if call == 3 || call == 6 {
            world.get_mut::<Transform>(arm).expect("arm").rotation *= Quat::from_rotation_z(0.2);
        }
        rig.brace_pose(&mut world, strength);
        let pose = rig.current_pose(&world).expect("complete pose");
        for bone in [1, 2, 3, 4, 6, 7, 10, 11] {
            let rotation = csv(pose[bone].1.rotation.to_array());
            rows.push(format!("brace,{call},{bone},{rotation}"));
        }
    }
}

/// Each rest reading just under, on and over its bound.
fn admit_rows(rows: &mut Vec<String>) {
    for supported in [false, true] {
        for linear in [0.49, 0.5, 0.51] {
            for angular in [3.9, 4.0, 4.1] {
                for core in [0.034, 0.035, 0.036] {
                    for limbs in [0.054, 0.055, 0.056] {
                        let admitted = adapter::admits(supported, linear, angular, core, limbs);
                        let readings = csv([linear, angular, core, limbs]);
                        rows.push(format!("admit,{supported},{readings},{admitted}"));
                    }
                }
            }
        }
    }
}

fn trace() -> Vec<String> {
    let mut rows = Vec::new();
    for fall in falls() {
        let fallen = fall_rows(&mut rows, &fall);
        if matches!(fall.name, "front" | "rear") {
            rise_rows(&mut rows, fall.name, fallen);
        }
    }
    brace_rows(&mut rows);
    admit_rows(&mut rows);
    rows
}

/// Prints the fixture, each line marked for the controller's `grep`.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_ragdoll_trace() {
    let rows = trace();
    // The harness may have left its own words on the line.
    println!();
    for row in rows {
        println!("TRACE ragdoll {row}");
    }
}

/// Today's ragdoll against the committed recording, line for line.
#[test]
fn ragdoll_trace_matches_the_fixture() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/ragdoll_trace.csv"
    );
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "no ragdoll trace at {path} ({error}). Record it with:\n\
             pwq test --single \"golden baseline before the gt_ragdoll swap\" --nocapture \
             --ignored record_ragdoll_trace"
        )
    });
    let rows = trace();
    let recorded: Vec<&str> = text.lines().collect();
    for (index, (now, then)) in rows.iter().zip(&recorded).enumerate() {
        assert_eq!(now.as_str(), *then, "{path}: line {}", index + 1);
    }
    assert_eq!(rows.len(), recorded.len(), "{path}: row count");
}
