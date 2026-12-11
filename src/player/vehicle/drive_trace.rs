//! A golden trace of the armored car's motor, recorded on today's code before
//! `gt_drive` replaces it and compared bit for bit after.
//!
//! The rows, one kind each (the kind is the first column):
//!
//! - `ctrl,<case>,<n>,<speed>,<throttle>,<steer>,<road>`: `apply_drive_controls`
//!   iterated at 0.02 s from three starts, over four water depths, two road
//!   masks and seven inputs, read after 1, 2, 10 and 120 iterations. Starts
//!   above the low-range speed take the one branch that calls `FAST_STEER.tan()`.
//! - `engine,<speed>,<road>,<load>`: `engine_load` over speeds and road masks.
//! - `contact,<x>,<z>,<yaw>,<height>,<qx>,<qy>,<qz>,<qw>,<suspension hash>`: the
//!   four-tyre fit over a lattice of the map, the named places and four yaws.
//! - `step,<scene>,<frame>,<state>`: `drive_step` on the real `Terrain`, a scene
//!   of the places the tests stage (the yard, a road, the mountain wall, the
//!   steep bank, a fall, the marsh's deep pool, the map's edge) and of solids
//!   that stop the hull or only its turn. The state is `x,y,z,qx,qy,qz,qw,
//!   speed,throttle,steer,roll,slide_x,slide_z,vy,grounded,road,turn,
//!   suspension hash` (the hash is FNV-1a over the twelve floats' bits).
//! - `bend,<path>,<x>,<z>,<bend speed>,<limit>`: `bend_limit`.
//! - `pilot,<case>,<throttle>,<steering>,<brake>` or `none`: `autopilot` through
//!   a real `MoveOrder`, `none` once the order is reached.
//! - `wheel,<slot>,<steer>,<roll>,<suspension y>,<tx>,<ty>,<tz>,<qx>,<qy>,<qz>,
//!   <qw>`: `pose_wheel`.
//! - `app,<scene>,<frame>,<state>`: the real `drive_vehicle` system in a
//!   minimal app (the turn is `-`), so the sub-stepping, the autopilot wiring,
//!   the solids test and the order's progress are in the proof. `end` repeats
//!   a scene's last state twice.
//!
//! Frames are every one up to 300, then every fourth (`step`) or fifth (`app`)
//! and the last.
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline before the gt_drive swap" --nocapture --ignored record_drive_trace
//! grep -h '^TRACE drive ' <job log> | cut -d' ' -f3- > tests/fixtures/drive_trace.csv
//! ```
//!
//! and compares it with `pwq test drive_trace_matches_the_fixture`. The
//! comparison is of strings, exact by design: the car must keep every `f32`,
//! to the last bit. Only the [`adapter`] module is ported. Staging uses no
//! sine or cosine of a constant: a yaw goes through `black_box`, so the
//! compiler cannot fold a different value in once the adapter changes.

use std::f32::consts::{FRAC_PI_2, PI};
use std::hint::black_box;
use std::path::Path;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use gt_playtest::golden::{assert_lines_match, fnv1a, print_recording, read_fixture};

use super::{CAR_BEND_SPEED, Driving, GROUND_CLEARANCE, HALF_EXTENTS, drive_vehicle};
use crate::player::Player;
use crate::player::orders::{MoveOrder, Turning, VEHICLE_ARRIVAL, replan_order};
use crate::world::{BASE, Collider, Pillar, SWAMP, TERRAIN_HALF_SIZE, Terrain};

/// Everything the `gt_drive` swap rewrites. Today: Roadside's own car. After
/// the swap: `gt_drive`'s.
mod adapter {
    use bevy::prelude::*;
    use gt_drive::AutopilotRules;

    use crate::player::orders::MoveOrder;
    use crate::world::Terrain;

    use super::super::{CAR_BUILD, autopilot, with_car_ground};
    pub(super) use super::super::{DriveInput, Vehicle};

    /// What the driver asks.
    pub(super) fn input(throttle: f32, steering: f32, brake: bool) -> DriveInput {
        DriveInput {
            throttle,
            steering,
            brake,
        }
    }

    /// A car at rest on the ground (`Vehicle::default()`).
    pub(super) fn car() -> Vehicle {
        Vehicle::default()
    }

    /// `Wheeled::controls(rules, input, depth, road, dt)`.
    pub(super) fn controls(
        vehicle: &mut Vehicle,
        input: DriveInput,
        depth: f32,
        road: f32,
        dt: f32,
    ) {
        vehicle.0.controls(&CAR_BUILD.rules, input, depth, road, dt);
    }

    /// `Wheeled::step(build, ground, at, input, dt, collides)`; returns the turn.
    pub(super) fn step(
        vehicle: &mut Vehicle,
        at: &mut Transform,
        terrain: &Terrain,
        input: DriveInput,
        dt: f32,
        collides: &dyn Fn(&Transform) -> bool,
    ) -> f32 {
        with_car_ground(terrain, |ground| {
            vehicle.0.step(&CAR_BUILD, ground, at, input, dt, collides)
        })
    }

    /// The tyre fit at `center` facing `yaw` on the terrain: rotation, height
    /// and suspension.
    pub(super) fn fit(terrain: &Terrain, center: Vec2, yaw: Quat) -> (Quat, f32, [Vec3; 4]) {
        let fit = gt_drive::sample(&CAR_BUILD.chassis, center, yaw, |p| {
            terrain.mesh_height_at(p)
        });
        (fit.rotation, fit.height, fit.suspension(&CAR_BUILD.chassis))
    }

    /// The autopilot's input for an order (`order.steer` first, then the rest).
    pub(super) fn pilot(
        order: &mut MoveOrder,
        at: &Transform,
        speed: f32,
        bend_speed: f32,
    ) -> Option<DriveInput> {
        autopilot(order, at, speed, bend_speed)
    }

    pub(super) fn bend_limit(at: Vec2, path: &[[f32; 2]], bend_speed: f32) -> f32 {
        gt_drive::bend_limit(&AutopilotRules::STOCK, at, path, bend_speed)
    }

    pub(super) fn engine_load(vehicle: &Vehicle) -> f32 {
        vehicle.engine_load()
    }

    /// A wheel pivot posed from its rest position.
    pub(super) fn pose_wheel(
        slot: usize,
        steer: f32,
        roll: f32,
        suspension: [Vec3; 4],
        rest: Vec3,
    ) -> Transform {
        let mut transform = Transform::default();
        gt_drive::pose_wheel(&mut transform, slot, rest, (steer, roll, suspension));
        transform
    }
}

use adapter::{DriveInput, Vehicle};

const YARD: Vec2 = Vec2::new(BASE.0, BASE.1);
/// On the drive north from the yard gate.
const ROAD: Vec2 = Vec2::new(BASE.0 - 1.0, BASE.1 + 120.0);
/// The north face of the mountain south of the pass.
const WALL_FACE: Vec2 = Vec2::new(-800.0, -290.0);
/// A player's save: the car wedged on a crater bank (x, z).
const BANK: Vec2 = Vec2::new(-1183.8304, 78.002075);
const BANK_YAW: f32 = -3.0035748;
/// Where the click and boulder scenes start.
const OPEN_GROUND: Vec2 = Vec2::new(40.0, -40.0);

fn yaw(angle: f32) -> Quat {
    Quat::from_rotation_y(black_box(angle))
}

fn hash_of(floats: &[f32]) -> String {
    let bytes: Vec<u8> = floats
        .iter()
        .flat_map(|float| float.to_bits().to_le_bytes())
        .collect();
    format!("{:016x}", fnv1a(&bytes))
}

fn suspension_hash(suspension: &[Vec3; 4]) -> String {
    let floats: Vec<f32> = suspension.iter().flat_map(|s| s.to_array()).collect();
    hash_of(&floats)
}

/// The state columns: the pose, the car's fields and the turn of the step.
fn state(vehicle: &Vehicle, at: &Transform, turn: &str) -> String {
    let (p, q) = (at.translation, at.rotation);
    format!(
        "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
        p.x,
        p.y,
        p.z,
        q.x,
        q.y,
        q.z,
        q.w,
        vehicle.speed,
        vehicle.throttle,
        vehicle.steer,
        vehicle.roll,
        vehicle.slide.x,
        vehicle.slide.y,
        vehicle.vertical_speed,
        u8::from(vehicle.grounded),
        vehicle.road,
        turn,
        suspension_hash(&vehicle.suspension),
    )
}

/// Every frame up to 300, then every `every`th and the last (1-based).
fn recorded(frame: usize, frames: usize, every: usize) -> bool {
    frame <= 300 || frame % every == 0 || frame == frames
}

// ---------------------------------------------------------------- ctrl, engine

fn ctrl_rows() -> Vec<String> {
    let starts = [("rest", 0.0, 0.0), ("fwd", 10.0, 1.0), ("rev", -3.0, -1.0)];
    let inputs = [
        ("coast", (0.0, 0.0, false)),
        ("w", (1.0, 0.0, false)),
        ("wd", (1.0, -1.0, false)),
        ("wa", (1.0, 1.0, false)),
        ("s", (-1.0, 0.0, false)),
        ("d", (0.0, -1.0, false)),
        ("brake", (0.0, 0.0, true)),
    ];
    let mut rows = Vec::new();
    for (start, speed, throttle) in starts {
        for depth in [0.0, 0.2, 0.32, 0.9] {
            for road in [0.0, 1.0] {
                for (name, (pedal, steering, brake)) in inputs {
                    let case = format!("{start}/{depth}/{road}/{name}");
                    let mut vehicle = adapter::car();
                    vehicle.speed = speed;
                    vehicle.throttle = throttle;
                    let input = adapter::input(pedal, steering, brake);
                    for n in 1..=120 {
                        adapter::controls(&mut vehicle, input, depth, road, 0.02);
                        if [1, 2, 10, 120].contains(&n) {
                            rows.push(format!(
                                "ctrl,{case},{n},{},{},{},{}",
                                vehicle.speed, vehicle.throttle, vehicle.steer, vehicle.road
                            ));
                        }
                    }
                }
            }
        }
    }
    rows
}

fn engine_rows() -> Vec<String> {
    let mut rows = Vec::new();
    for speed in [-4.0, -1.0, 0.0, 3.0, 8.0, 12.0, 16.0, 20.0, 24.0, 26.0] {
        for road in [0.0, 1.0] {
            let mut vehicle = adapter::car();
            vehicle.speed = speed;
            vehicle.road = road;
            rows.push(format!(
                "engine,{speed},{road},{}",
                adapter::engine_load(&vehicle)
            ));
        }
    }
    rows
}

// --------------------------------------------------------------------- contact

fn contact_rows(terrain: &Terrain) -> Vec<String> {
    let reach = TERRAIN_HALF_SIZE * 0.9;
    let lattice = (0..10).flat_map(|i| {
        (0..6).map(move |j| {
            Vec2::new(
                -reach + i as f32 * (2.0 * reach / 9.0),
                -reach + j as f32 * (2.0 * reach / 5.0),
            )
        })
    });
    let (pool, start) = shore(terrain);
    let named = [YARD, ROAD, WALL_FACE, BANK, OPEN_GROUND, pool, start];
    let mut rows = Vec::new();
    for center in lattice.chain(named) {
        for angle in [0.0, 1.0, 2.5, -2.0] {
            let (rotation, height, suspension) = adapter::fit(terrain, center, yaw(angle));
            rows.push(format!(
                "contact,{},{},{angle},{height},{},{},{},{},{}",
                center.x,
                center.y,
                rotation.x,
                rotation.y,
                rotation.z,
                rotation.w,
                suspension_hash(&suspension)
            ));
        }
    }
    rows
}

/// The deepest pool of the marsh, and dry land due south of it: the pool, and
/// a start 12 m before the shore.
fn shore(terrain: &Terrain) -> (Vec2, Vec2) {
    let depth = |at: Vec2| terrain.water_depth_at(at.x, at.y);
    let pool = (-30..=30)
        .flat_map(|i| (-30..=30).map(move |j| SWAMP + Vec2::new(i as f32, j as f32) * 6.0))
        .max_by(|a, b| depth(*a).total_cmp(&depth(*b)))
        .expect("the marsh has pools");
    let bank = (1..)
        .map(|step| pool - Vec2::Y * step as f32 * 2.0)
        .find(|&at| (0..8).all(|k| depth(at - Vec2::Y * k as f32 * 2.0) <= 0.0))
        .expect("dry land south of the pool");
    (pool, bank - Vec2::Y * 12.0)
}

// ------------------------------------------------------------------------ step

/// What stops the hull in a scene.
#[derive(Clone, Copy)]
enum Solid {
    /// Nothing.
    Open,
    /// Everything: the wheels spin on the spot.
    Everywhere,
    /// Anything that turns the heading, so the straight retry runs.
    OnTurn,
}

struct StepScene {
    name: &'static str,
    from: Vec2,
    yaw: f32,
    lift: f32,
    dt: f32,
    frames: usize,
    /// Throttle, steering and brake of a frame (0-based).
    drive: fn(usize) -> (f32, f32, bool),
    solid: Solid,
}

fn forward(_: usize) -> (f32, f32, bool) {
    (1.0, 0.0, false)
}

fn forward_braking(_: usize) -> (f32, f32, bool) {
    (1.0, 0.0, true)
}

fn forward_turning(_: usize) -> (f32, f32, bool) {
    (1.0, 1.0, false)
}

fn coast(_: usize) -> (f32, f32, bool) {
    (0.0, 0.0, false)
}

/// Full throttle with steering that sweeps from full right to full left.
fn sweep(frame: usize) -> (f32, f32, bool) {
    (1.0, (frame % 100) as f32 / 50.0 - 1.0, false)
}

/// Ahead, then astern, then ahead with the brake on.
fn to_and_fro(frame: usize) -> (f32, f32, bool) {
    match frame {
        0..30 => (1.0, 0.0, false),
        30..60 => (-1.0, 0.0, false),
        _ => (1.0, 0.0, true),
    }
}

fn step_scene(
    name: &'static str,
    from: Vec2,
    drive: fn(usize) -> (f32, f32, bool),
    frames: usize,
    dt: f32,
) -> StepScene {
    StepScene {
        name,
        from,
        yaw: 0.0,
        lift: 0.0,
        dt,
        frames,
        drive,
        solid: Solid::Open,
    }
}

fn step_scenes(terrain: &Terrain) -> Vec<StepScene> {
    let (_, shore) = shore(terrain);
    let edge = Vec2::new(TERRAIN_HALF_SIZE - HALF_EXTENTS.length() - 25.0, 0.0);
    vec![
        step_scene("launch", YARD, forward, 120, 0.02),
        step_scene("full", YARD, sweep, 400, 0.02),
        step_scene("full50", YARD, sweep, 300, 0.05),
        step_scene("road", ROAD, forward, 300, 0.02),
        StepScene {
            yaw: PI,
            ..step_scene("wall", WALL_FACE, forward, 50, 0.02)
        },
        StepScene {
            yaw: PI,
            ..step_scene("wall-brake", WALL_FACE, forward_braking, 50, 0.02)
        },
        StepScene {
            solid: Solid::Everywhere,
            ..step_scene("blocked", YARD, to_and_fro, 80, 0.02)
        },
        StepScene {
            solid: Solid::OnTurn,
            ..step_scene("turnblock", YARD, forward_turning, 120, 0.02)
        },
        StepScene {
            yaw: BANK_YAW,
            ..step_scene("bank", BANK, forward, 100, 0.02)
        },
        StepScene {
            lift: 8.0,
            ..step_scene("fall", YARD, coast, 80, 0.02)
        },
        step_scene("pool", shore, forward, 200, 0.05),
        StepScene {
            yaw: FRAC_PI_2,
            ..step_scene("edge", edge, forward, 150, 0.02)
        },
    ]
}

fn step_rows(terrain: &Terrain, scene: &StepScene) -> Vec<String> {
    let facing = yaw(scene.yaw);
    let (rotation, height, _) = adapter::fit(terrain, scene.from, facing);
    let mut at = Transform::from_xyz(scene.from.x, height + scene.lift, scene.from.y)
        .with_rotation(rotation);
    let start = (at.rotation * Vec3::Z).xz().normalize_or_zero();
    let collides: Box<dyn Fn(&Transform) -> bool> = match scene.solid {
        Solid::Open => Box::new(|_| false),
        Solid::Everywhere => Box::new(|_| true),
        Solid::OnTurn => Box::new(move |next| {
            (next.rotation * Vec3::Z)
                .xz()
                .normalize_or_zero()
                .distance(start)
                > 1e-3
        }),
    };
    let mut vehicle = adapter::car();
    let mut rows = Vec::new();
    for frame in 0..scene.frames {
        let (throttle, steering, brake) = (scene.drive)(frame);
        let input = adapter::input(throttle, steering, brake);
        let turn = adapter::step(&mut vehicle, &mut at, terrain, input, scene.dt, &*collides);
        if recorded(frame + 1, scene.frames, 4) {
            let text = state(&vehicle, &at, &turn.to_string());
            rows.push(format!("step,{},{},{text}", scene.name, frame + 1));
        }
    }
    rows
}

// ------------------------------------------------------------------ bend, pilot

const BEND_PATHS: [(&str, &[[f32; 2]]); 8] = [
    ("straight", &[[0.0, 20.0], [0.0, 40.0], [0.0, 80.0]]),
    ("right-angle", &[[0.0, 40.0], [40.0, 40.0]]),
    ("s", &[[0.0, 20.0], [15.0, 30.0], [0.0, 45.0], [15.0, 60.0]]),
    ("hairpin", &[[0.0, 40.0], [6.0, 40.0], [6.0, 0.0]]),
    (
        "close",
        &[[0.0, 30.0], [4.0, 34.0], [4.0, 40.0], [10.0, 44.0]],
    ),
    // Twelve legs of 4 m, each turning about 3 degrees more than the last.
    (
        "small-turns",
        &[
            [0.0, 10.0],
            [0.2, 14.0],
            [0.6, 18.0],
            [1.2, 22.0],
            [2.0, 25.9],
            [3.0, 29.8],
            [4.2, 33.7],
            [5.6, 37.5],
            [7.2, 41.3],
            [9.0, 45.0],
            [10.9, 48.7],
            [13.0, 52.3],
        ],
    ),
    ("one-point", &[[0.0, 30.0]]),
    ("empty", &[]),
];

fn bend_rows() -> Vec<String> {
    let mut rows = Vec::new();
    for (name, path) in BEND_PATHS {
        for at in [Vec2::ZERO, Vec2::new(2.0, -5.0), Vec2::new(-6.0, 12.0)] {
            for bend_speed in [5.0, 8.0] {
                rows.push(format!(
                    "bend,{name},{},{},{bend_speed},{}",
                    at.x,
                    at.y,
                    adapter::bend_limit(at, path, bend_speed)
                ));
            }
        }
    }
    rows
}

/// Orders, as offsets from the car: where it is sent.
const PILOT_ORDERS: [(&str, &[(f32, f32)]); 8] = [
    ("ahead", &[(0.0, 100.0)]),
    ("right30", &[(50.0, 86.0)]),
    ("left-sharp", &[(-98.0, 17.0)]),
    ("behind", &[(0.0, -30.0)]),
    ("near", &[(2.0, 5.0)]),
    ("bend", &[(0.0, 30.0), (30.0, 30.0)]),
    ("s", &[(0.0, 20.0), (15.0, 30.0), (0.0, 45.0)]),
    ("arrived", &[(0.5, 0.5)]),
];

fn pilot_row(case: &str, input: Option<DriveInput>) -> String {
    match input {
        Some(DriveInput {
            throttle,
            steering,
            brake,
        }) => format!("pilot,{case},{throttle},{steering},{brake}"),
        None => format!("pilot,{case},none"),
    }
}

/// A car at `OPEN_GROUND` facing `angle`, tilted when `tilted`.
fn pilot_pose(angle: f32, tilted: bool) -> Transform {
    let tilt = if tilted {
        Quat::from_rotation_x(black_box(0.1))
    } else {
        Quat::IDENTITY
    };
    Transform::from_xyz(OPEN_GROUND.x, 0.0, OPEN_GROUND.y).with_rotation(yaw(angle) * tilt)
}

fn pilot_rows() -> Vec<String> {
    let angles = [0.0, 0.7, -1.9];
    let mut rows = Vec::new();
    let mut count = 0;
    for (name, offsets) in PILOT_ORDERS {
        for speed in [0.0, 6.0, 16.0, -3.0, 22.0] {
            let at = pilot_pose(angles[count % 3], count % 2 == 1);
            count += 1;
            let path = offsets.iter().map(|&(x, z)| OPEN_GROUND + Vec2::new(x, z));
            let mut order = MoveOrder::default();
            order.give(path.collect(), OPEN_GROUND, false, VEHICLE_ARRIVAL);
            let input = adapter::pilot(&mut order, &at, speed, CAR_BEND_SPEED);
            rows.push(pilot_row(&format!("{name}/{speed}/{count}"), input));
        }
    }
    // A stalled order backs the car away first, swinging the nose to the leg.
    for (angle, speed) in [(0.0, 0.0), (0.0, -2.0), (1.3, 0.0), (-1.9, -2.0)] {
        let at = pilot_pose(angle, false);
        let mut order = MoveOrder::default();
        let target = OPEN_GROUND + Vec2::new(20.0, 20.0);
        order.give(vec![target], OPEN_GROUND, false, VEHICLE_ARRIVAL);
        order.track_progress(OPEN_GROUND, 0.0, 0.2, 1.0, Turning::Reversing);
        let input = adapter::pilot(&mut order, &at, speed, CAR_BEND_SPEED);
        rows.push(pilot_row(&format!("backing/{angle}/{speed}"), input));
    }
    rows
}

// ------------------------------------------------------------------------ wheel

fn wheel_rows() -> Vec<String> {
    let rest = Vec3::new(0.2, 0.1, 0.3);
    let springs = [
        [Vec3::ZERO; 4],
        [
            Vec3::new(0.0, 0.1, 0.0),
            Vec3::new(0.0, -0.05, 0.0),
            Vec3::new(0.01, 0.2, 0.0),
            Vec3::new(0.0, 0.3, 0.02),
        ],
    ];
    let mut rows = Vec::new();
    for suspension in springs {
        for slot in 0..4 {
            for steer in [0.0, 0.3, -0.48] {
                for roll in [0.0, 1.0, 5.5] {
                    let pose = adapter::pose_wheel(
                        slot,
                        black_box(steer),
                        black_box(roll),
                        suspension,
                        rest,
                    );
                    let (t, q) = (pose.translation, pose.rotation);
                    rows.push(format!(
                        "wheel,{slot},{steer},{roll},{},{},{},{},{},{},{},{}",
                        suspension[slot].y, t.x, t.y, t.z, q.x, q.y, q.z, q.w
                    ));
                }
            }
        }
    }
    rows
}

// -------------------------------------------------------------------------- app

static BOULDER: [Pillar; 1] = [Pillar {
    x: 0.0,
    z: 0.0,
    radius: 2.5,
    bottom: -2.0,
    top: 3.0,
}];

/// Twelve meters of wall across the car's way, posts a meter apart.
static WALL: [Pillar; 13] = {
    let mut posts = [Pillar {
        x: 0.0,
        z: 0.0,
        radius: 0.6,
        bottom: -2.0,
        top: 3.0,
    }; 13];
    let mut i = 0;
    while i < 13 {
        posts[i].x = i as f32 - 6.0;
        i += 1;
    }
    posts
};

/// A key's press or release, in seconds.
type Keys = &'static [(f32, KeyCode, bool)];

/// W, then W and A, release, S, then the brake.
const YARD_KEYS: Keys = &[
    (0.0, KeyCode::KeyW, true),
    (2.5, KeyCode::KeyA, true),
    (5.0, KeyCode::KeyA, false),
    (5.0, KeyCode::KeyW, false),
    (5.5, KeyCode::KeyS, true),
    (8.0, KeyCode::KeyS, false),
    (8.3, KeyCode::Space, true),
];
const HOLD_W: Keys = &[(0.0, KeyCode::KeyW, true)];

struct AppScene {
    name: &'static str,
    start: Vec2,
    lift: f32,
    dt: Duration,
    seconds: f32,
    keys: Keys,
    /// Whether the stalker drives it: the order and the keys need them to.
    occupied: bool,
    order: &'static [(f32, f32)],
    /// Solids, as offsets from `start`.
    solids: Vec<(&'static [Pillar], Vec2)>,
}

fn app_scene(name: &'static str, start: Vec2, dt: Duration, seconds: f32, keys: Keys) -> AppScene {
    AppScene {
        name,
        start,
        lift: 0.0,
        dt,
        seconds,
        keys,
        occupied: true,
        order: &[],
        solids: Vec::new(),
    }
}

fn app_scenes(terrain: &Terrain) -> Vec<AppScene> {
    let sixty = Duration::from_micros(16_667);
    let hundred_forty_four = Duration::from_micros(6_944);
    let (hundred, fifty) = (Duration::from_millis(100), Duration::from_millis(50));
    let half_length = HALF_EXTENTS.y;
    vec![
        AppScene {
            lift: GROUND_CLEARANCE,
            ..app_scene("yard", YARD, sixty, 10.0, YARD_KEYS)
        },
        app_scene("fast100", YARD, hundred, 10.0, YARD_KEYS),
        app_scene("fast144", YARD, hundred_forty_four, 10.0, YARD_KEYS),
        app_scene("road", ROAD, sixty, 8.0, HOLD_W),
        app_scene("marsh", shore(terrain).1, fifty, 25.0, HOLD_W),
        AppScene {
            lift: 8.0,
            occupied: false,
            ..app_scene("fall", YARD, fifty, 2.05, &[])
        },
        // The target lies off to the right, behind a turn.
        AppScene {
            order: &[(30.0, 20.0)],
            ..app_scene("click", OPEN_GROUND, fifty, 20.0, &[])
        },
        // Four waypoints with a right and a left bend.
        AppScene {
            order: &[(0.0, 30.0), (0.0, 60.0), (30.0, 60.0), (30.0, 90.0)],
            ..app_scene("route", OPEN_GROUND, sixty, 10.0, &[])
        },
        // Planned straight through three boulders staggered across the way.
        AppScene {
            order: &[(0.0, 45.0)],
            solids: [(0.0, 10.0), (-5.0, 20.0), (5.0, 30.0)]
                .map(|(x, z)| (&BOULDER[..], Vec2::new(x, z)))
                .into(),
            ..app_scene("boulders", OPEN_GROUND, fifty, 60.0, &[])
        },
        // A boulder 0.3 m off the nose and a wall about a meter behind the tail.
        AppScene {
            order: &[(0.0, 25.0)],
            solids: vec![
                (&BOULDER[..], Vec2::new(0.0, half_length + 0.3 + 2.5)),
                (&WALL[..], Vec2::new(0.0, -(half_length + 1.0 + 0.6))),
            ],
            ..app_scene("boxed", OPEN_GROUND, fifty, 120.0, &[])
        },
    ]
}

fn app_rows(terrain: &Terrain, scene: &AppScene) -> Vec<String> {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(scene.dt))
        .insert_resource(terrain.clone())
        .add_plugins(crate::player::controls::test_actions())
        .add_systems(Update, (replan_order, drive_vehicle).chain());
    let ground = |at: Vec2| terrain.height_at(at.x, at.y);
    let vehicle = app
        .world_mut()
        .spawn((
            adapter::car(),
            Transform::from_xyz(
                scene.start.x,
                ground(scene.start) + scene.lift,
                scene.start.y,
            ),
        ))
        .id();
    for &(pillars, offset) in &scene.solids {
        let at = scene.start + offset;
        let pose = Transform::from_xyz(at.x, ground(at), at.y);
        app.world_mut()
            .spawn((Collider(pillars), pose, GlobalTransform::from(pose)));
    }
    if scene.occupied {
        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::default(), Driving(vehicle)))
            .id();
        let path = scene
            .order
            .iter()
            .map(|&(x, z)| scene.start + Vec2::new(x, z));
        if !scene.order.is_empty() {
            app.world_mut()
                .get_mut::<MoveOrder>(player)
                .expect("the player's order")
                .give(path.collect(), scene.start, false, VEHICLE_ARRIVAL);
        }
    }
    let seconds = scene.dt.as_secs_f32();
    let frames = (scene.seconds / seconds).round() as usize;
    let at_frame = |second: f32| (second / seconds).round() as usize;
    let read = |app: &App| {
        let world = app.world();
        let vehicle_state = world.get::<Vehicle>(vehicle).expect("the car");
        let at = world.get::<Transform>(vehicle).expect("the car's pose");
        state(vehicle_state, at, "-")
    };
    let mut rows = Vec::new();
    for frame in 0..frames {
        for &(_, key, down) in scene.keys.iter().filter(|k| at_frame(k.0) == frame) {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            if down {
                keys.press(key);
            } else {
                keys.release(key);
            }
        }
        app.update();
        if recorded(frame + 1, frames, 5) {
            rows.push(format!("app,{},{},{}", scene.name, frame + 1, read(&app)));
        }
    }
    let end = format!("app,{},end,{}", scene.name, read(&app));
    rows.extend([end.clone(), end]);
    rows
}

// ------------------------------------------------------------------ the fixture

/// Every row of the trace, in the order of the module doc.
fn recording() -> Vec<String> {
    let terrain = Terrain::new();
    let mut rows = ctrl_rows();
    rows.extend(engine_rows());
    rows.extend(contact_rows(&terrain));
    for scene in step_scenes(&terrain) {
        rows.extend(step_rows(&terrain, &scene));
    }
    rows.extend(bend_rows());
    rows.extend(pilot_rows());
    rows.extend(wheel_rows());
    for scene in app_scenes(&terrain) {
        rows.extend(app_rows(&terrain, &scene));
    }
    rows
}

const RECORD_WITH: &str = "pwq test --single \"golden baseline before the gt_drive swap\" \
     --nocapture --ignored record_drive_trace";

/// Prints the fixture, each line marked for the controller's `grep` and `cut`.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_drive_trace() {
    print_recording("drive", recording());
}

/// Today's car against the committed recording, line for line.
#[test]
fn drive_trace_matches_the_fixture() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/drive_trace.csv");
    let recorded = read_fixture(&path, RECORD_WITH);
    assert_lines_match("drive_trace.csv", &recorded, &recording());
}

// ------------------------------------------------------------------ the scenes

/// The rows of one kind and scene, split into columns.
fn columns<'a>(all: &'a [String], kind: &str, scene: &str) -> Vec<Vec<&'a str>> {
    let prefix = format!("{kind},{scene},");
    all.iter()
        .filter(|row| row.starts_with(&prefix))
        .map(|row| row.split(',').collect())
        .collect()
}

/// A state column of a `step` or `app` row: 3 x, 4 y, 5 z, 10 speed, 13 roll,
/// 17 grounded.
fn number(row: &[&str], column: usize) -> f32 {
    row[column].parse().expect("a number")
}

fn last<'a>(rows: &'a [Vec<&'a str>]) -> &'a [&'a str] {
    rows.last().expect("rows")
}

/// The scenes meet what they were laid out to meet: a trace that never drove
/// onto the road, never hit the wall or never fell would compare equal and
/// prove nothing about it.
#[test]
fn the_scenes_meet_what_they_test() {
    let all = recording();
    let terrain = Terrain::new();

    let launch = columns(&all, "step", "launch");
    assert!((0.005..0.08).contains(&number(&launch[0], 10)), "launch");

    let wall = columns(&all, "step", "wall");
    assert!(
        number(&wall[0], 4) - number(last(&wall), 4) > 0.7,
        "the wall"
    );

    let blocked = columns(&all, "step", "blocked");
    assert_eq!(blocked[0][3], last(&blocked)[3], "blocked: x");
    assert_eq!(blocked[0][5], last(&blocked)[5], "blocked: z");
    assert_eq!(number(last(&blocked), 10), 0.0, "blocked: speed");
    assert_ne!(blocked[0][13], blocked[29][13], "the blocked wheels spin");

    let fall = columns(&all, "step", "fall");
    let drop = number(&fall[0], 4) - number(last(&fall), 4);
    assert!(drop > 7.5, "the fall: {drop}");
    assert_eq!(number(last(&fall), 17), 1.0, "it lands");

    let (pool, _) = shore(&terrain);
    let pooled = columns(&all, "step", "pool");
    assert_eq!(number(last(&pooled), 10), 0.0, "the pool stops the car");
    assert!(number(last(&pooled), 5) < pool.y, "short of the pool");

    let turnblock = columns(&all, "step", "turnblock");
    assert!(
        number(last(&turnblock), 10) > 5.0,
        "the straight retry drives"
    );
    // Above 5 m/s the turn alone would hit (a slower one swings under the
    // test's tolerance), so each step goes straight.
    let fast: Vec<_> = turnblock
        .iter()
        .filter(|row| number(row, 10) > 5.0)
        .collect();
    assert!(!fast.is_empty(), "the car drives");
    assert!(fast.iter().all(|row| number(row, 19) == 0.0), "the retry");

    let road = columns(&all, "app", "road");
    let top = road.iter().map(|row| number(row, 10)).fold(0.0, f32::max);
    assert!((23.9..=24.0).contains(&top), "road speed {top}");

    for (scene, target) in [
        ("click", OPEN_GROUND + Vec2::new(30.0, 20.0)),
        ("boulders", OPEN_GROUND + Vec2::new(0.0, 45.0)),
        ("boxed", OPEN_GROUND + Vec2::new(0.0, 25.0)),
    ] {
        let rows = columns(&all, "app", scene);
        let end = Vec2::new(number(last(&rows), 3), number(last(&rows), 5));
        assert!(
            end.distance(target) < VEHICLE_ARRIVAL + 2.0,
            "{scene} ended at {end}"
        );
    }
    let click = columns(&all, "app", "click");
    assert!(
        number(last(&click), 10).abs() < 1.0,
        "the click drive stops"
    );

    assert!(
        all.iter()
            .any(|row| row.starts_with("pilot,arrived/") && row.ends_with(",none"))
    );
    assert!(
        all.iter()
            .any(|row| row.starts_with("pilot,backing/") && !row.ends_with("none"))
    );
}
