//! A golden trace of the seat, its door spots and the hull test, recorded on
//! today's code before `gt_drive` replaces them and compared bit for bit
//! after.
//!
//! The rows, one kind each:
//!
//! - `seat,<kind>,<pose>,<distance hash>,<enter grounded>,<enter airborne>,
//!   <beside x,y,z>,<half hull x,y,z>`: five seats (the car's, the carrier's,
//!   the galosh's, a small one and the car's with its door shut) at four poses
//!   (the origin, moved and turned, tilted, and scaled 5.2), over an 11 x 7 x
//!   11 grid of points round the hull: the FNV-1a of every `distance`'s bits
//!   and how many points `can_enter` takes with the rider grounded and in the
//!   air.
//! - `exit,<pose>,<clear>,<roof>,<result>`: `exit_position` at the yard, the
//!   steep bank, the marsh's shore, a deep pool's edge, the map's edge and the
//!   mountain wall, with every door spot clear, none, only the left, front or
//!   back one, and with no roof or one 1.4 m up. The result is `none` or
//!   `x,y,z`.
//! - `hull,<hull>/<solid>/<scale>,<blocked>,<hash>`: `hull_blocked` for three
//!   hulls against three solids at scales 1 and 5.2, over a 21 x 13 grid of
//!   offsets at seven heights: how many of the 1911 places block, and the
//!   FNV-1a of every answer.
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline before the gt_drive swap" --nocapture --ignored record_seat_trace
//! grep -h '^TRACE seat ' <job log> | cut -d' ' -f3- > tests/fixtures/seat_trace.csv
//! ```
//!
//! and compares it with `pwq test seat_trace_matches_the_fixture`. The
//! comparison is of strings, exact by design. Only the [`adapter`] module is
//! ported. Staging puts every angle through `black_box`, so the compiler
//! cannot fold a different value in once the adapter changes.

use std::hint::black_box;
use std::path::Path;

use bevy::prelude::*;
use gt_playtest::golden::{assert_lines_match, fnv1a, print_recording, read_fixture};

use super::{COLLISION, HALF_EXTENTS, HULL_HEIGHT};
use crate::player::EDGE_MARGIN;
use crate::world::{BASE, Collider, Pillar, STEP_HEIGHT, SWAMP, TERRAIN_HALF_SIZE, Terrain};

/// Everything the `gt_drive` swap rewrites: the seat and the two functions the
/// door spots and the hull test live in. Today: Roadside's own.
mod adapter {
    use bevy::prelude::*;

    use crate::player::{EDGE_MARGIN, STANDING};
    use crate::world::{Collider, Terrain};

    pub(super) use super::super::Seat;
    use super::super::{CAR_SEAT, DECK, hull_blocked as test_hull, with_car_ground};

    /// A seat by kind: `car`, `carrier`, `galosh`, `small` or `shut` (the car's,
    /// its door shut).
    pub(super) fn seat(kind: &str) -> Seat {
        match kind {
            "car" => CAR_SEAT,
            // The carrier's footprint and height, 7 times its model.
            "carrier" => Seat::new(Vec2::new(0.26 * 7.0, 0.5 * 7.0), 0.56 * 7.0),
            "galosh" => Seat::new(Vec2::new(1.0, 3.5), DECK),
            "small" => Seat::new(Vec2::new(1.0, 1.0), 1.5),
            _ => {
                let mut seat = CAR_SEAT;
                seat.open = false;
                seat
            }
        }
    }

    pub(super) fn distance(seat: &Seat, at: &Transform, point: Vec3) -> f32 {
        seat.distance(at, point)
    }

    pub(super) fn can_enter(seat: &Seat, grounded: bool, at: &Transform, point: Vec3) -> bool {
        seat.can_enter(grounded, at, point)
    }

    pub(super) fn beside(seat: &Seat, at: &Transform) -> Vec3 {
        seat.beside(at)
    }

    pub(super) fn half_hull(seat: &Seat) -> Vec3 {
        seat.half_hull()
    }

    /// The first door spot, the roof or the least rise.
    pub(super) fn exit(
        at: &Transform,
        half_extents: Vec2,
        terrain: &Terrain,
        roof: Option<Vec3>,
        clear: &dyn Fn(Vec3) -> bool,
    ) -> Option<Vec3> {
        with_car_ground(terrain, |ground| {
            gt_drive::exit_position(
                at,
                half_extents,
                ground,
                EDGE_MARGIN,
                STANDING.radius,
                roof,
                clear,
            )
        })
    }

    /// Whether a hull posed at `at` would stand in one of `obstacles`.
    pub(super) fn hull_blocked(
        at: &Transform,
        half_extents: Vec2,
        (step, height): (f32, f32),
        obstacles: &[(Collider, GlobalTransform)],
    ) -> bool {
        let posed = obstacles.iter().map(|(collider, pose)| (collider, pose));
        test_hull(at, half_extents, (step, height), posed)
    }
}

use adapter::Seat;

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

// ------------------------------------------------------------------------- seat

fn poses() -> [(&'static str, Transform); 4] {
    let tilt = Quat::from_rotation_x(black_box(0.3)) * Quat::from_rotation_z(black_box(-0.2));
    [
        ("origin", Transform::IDENTITY),
        (
            "moved",
            Transform::from_xyz(30.5, -4.2, 120.0).with_rotation(yaw(0.9)),
        ),
        (
            "tilted",
            Transform::from_xyz(-410.0, 12.5, 88.0).with_rotation(yaw(-2.2) * tilt),
        ),
        (
            "scaled",
            Transform::from_xyz(5.0, 1.0, -7.0)
                .with_rotation(yaw(2.4))
                .with_scale(Vec3::splat(5.2)),
        ),
    ]
}

fn seat_rows() -> Vec<String> {
    let mut rows = Vec::new();
    for kind in ["car", "carrier", "galosh", "small", "shut"] {
        let seat: Seat = adapter::seat(kind);
        let hull = adapter::half_hull(&seat);
        let height = hull.y * 2.0;
        let heights = [
            -1.5,
            -1.2,
            0.0,
            0.5 * height,
            height,
            height + 0.6,
            height + 1.0,
        ];
        for (pose, at) in poses() {
            let mut distances = Vec::new();
            let (mut grounded, mut airborne) = (0, 0);
            for i in 0..11 {
                for y in heights {
                    for k in 0..11 {
                        let offset = Vec3::new((i as f32 - 5.0) * 0.9, y, (k as f32 - 5.0) * 1.1);
                        let point = at.translation + at.rotation * offset;
                        distances.push(adapter::distance(&seat, &at, point));
                        grounded += usize::from(adapter::can_enter(&seat, true, &at, point));
                        airborne += usize::from(adapter::can_enter(&seat, false, &at, point));
                    }
                }
            }
            let beside = adapter::beside(&seat, &at);
            rows.push(format!(
                "seat,{kind},{pose},{},{grounded},{airborne},{},{},{},{},{},{}",
                hash_of(&distances),
                beside.x,
                beside.y,
                beside.z,
                hull.x,
                hull.y,
                hull.z
            ));
        }
    }
    rows
}

// ------------------------------------------------------------------------- exit

/// The deepest pool of the marsh, and dry land due south of it: the pool, and
/// a start 12 m before the shore.
fn marsh(terrain: &Terrain) -> (Vec2, Vec2) {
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

/// Where the car stands for the exit rows, with the yaw it faces.
fn places(terrain: &Terrain) -> Vec<(&'static str, Transform, f32)> {
    let (pool, shore) = marsh(terrain);
    // The first spot south of the pool where the water is no longer deep.
    let depth = |at: Vec2| terrain.water_depth_at(at.x, at.y);
    let rim = (1..)
        .map(|step| pool - Vec2::Y * step as f32 * 0.5)
        .find(|&at| depth(at) <= 0.75)
        .expect("the pool has a south rim");
    let on_ground = |at: Vec2, angle: f32| {
        let pose = Transform::from_xyz(at.x, terrain.height_at(at.x, at.y), at.y);
        (pose.with_rotation(yaw(angle)), angle)
    };
    let edge = Vec2::new(TERRAIN_HALF_SIZE - EDGE_MARGIN - 2.0, 0.0);
    let bank = (
        Transform::from_xyz(-1183.8304, -51.47224, 78.002075).with_rotation(yaw(-3.0035748)),
        -3.0035748,
    );
    [
        ("yard", on_ground(Vec2::new(BASE.0, BASE.1), 0.0)),
        ("bank", bank),
        ("shore", on_ground(shore, 0.6)),
        ("pool", on_ground(rim, 0.0)),
        ("edge", on_ground(edge, 0.0)),
        ("wall", on_ground(Vec2::new(-800.0, -290.0), 0.4)),
    ]
    .map(|(name, (at, angle))| (name, at, angle))
    .into()
}

/// Which door spots a rider may stand at: every one, none, or one side.
fn clearing(which: &'static str, at: &Transform, angle: f32) -> Box<dyn Fn(Vec3) -> bool> {
    let (origin, to_hull) = (at.translation, yaw(angle).inverse());
    match which {
        "all" => Box::new(|_| true),
        "none" => Box::new(|_| false),
        side => Box::new(move |point| {
            let local = to_hull * (point - origin);
            match side {
                "left" => local.x > HALF_EXTENTS.x,
                "front" => local.z > HALF_EXTENTS.y,
                _ => local.z < -HALF_EXTENTS.y,
            }
        }),
    }
}

fn exit_rows(terrain: &Terrain) -> Vec<String> {
    let mut rows = Vec::new();
    for (place, at, angle) in places(terrain) {
        for which in ["all", "none", "left", "front", "back"] {
            for roof in [None, Some(at.translation + Vec3::Y * 1.4)] {
                let clear = clearing(which, &at, angle);
                let result = match adapter::exit(&at, HALF_EXTENTS, terrain, roof, &*clear) {
                    Some(spot) => format!("{},{},{}", spot.x, spot.y, spot.z),
                    None => "none".to_owned(),
                };
                let roofed = if roof.is_some() { "roof" } else { "open" };
                rows.push(format!("exit,{place},{which},{roofed},{result}"));
            }
        }
    }
    rows
}

// ------------------------------------------------------------------------- hull

const POST: &[Pillar] = &[Pillar {
    top: 1.0,
    ..Pillar::centered(0.35, 0.0)
}];
const BOULDER: &[Pillar] = &[Pillar {
    x: 0.0,
    z: 0.0,
    radius: 2.5,
    bottom: -2.0,
    top: 3.0,
}];

fn hull_rows() -> Vec<String> {
    // The carrier's footprint, its belly and its hull height, 7 times its model.
    let carrier = (Vec2::new(0.26 * 7.0, 0.5 * 7.0), (0.5, 0.56 * 7.0));
    let car = (HALF_EXTENTS, (STEP_HEIGHT, HULL_HEIGHT));
    let tilt = Quat::from_rotation_x(black_box(0.25));
    let hulls = [
        ("car", Transform::from_rotation(yaw(0.5)), car),
        (
            "tilted",
            Transform::from_xyz(0.0, 0.3, 0.0).with_rotation(yaw(0.5) * tilt),
            car,
        ),
        ("carrier", Transform::from_rotation(yaw(0.5)), carrier),
    ];
    let heights = [
        -0.7,
        -0.1,
        0.0,
        0.3,
        1.0,
        0.5 * HULL_HEIGHT,
        HULL_HEIGHT + 0.1,
    ];
    let mut rows = Vec::new();
    for (hull, at, (half_extents, params)) in hulls {
        for (solid, pillars) in [("post", POST), ("boulder", BOULDER), ("car", COLLISION)] {
            for scale in [1.0, 5.2] {
                let mut answers = Vec::new();
                for i in 0..21 {
                    for k in 0..13 {
                        for height in heights {
                            let offset =
                                Vec3::new((i as f32 - 10.0) * 0.8, height, (k as f32 - 6.0) * 1.2);
                            let pose = Transform::from_translation(at.translation + offset)
                                .with_scale(Vec3::splat(scale));
                            let obstacle = [(Collider(pillars), GlobalTransform::from(pose))];
                            let blocked =
                                adapter::hull_blocked(&at, half_extents, params, &obstacle);
                            answers.push(u8::from(blocked));
                        }
                    }
                }
                let count = answers.iter().filter(|&&answer| answer == 1).count();
                rows.push(format!(
                    "hull,{hull}/{solid}/{scale},{count},{:016x}",
                    fnv1a(&answers)
                ));
            }
        }
    }
    rows
}

// ------------------------------------------------------------------ the fixture

/// Every row of the trace, in the order of the module doc.
fn recording() -> Vec<String> {
    let terrain = Terrain::new();
    let mut rows = seat_rows();
    rows.extend(exit_rows(&terrain));
    rows.extend(hull_rows());
    rows
}

const RECORD_WITH: &str = "pwq test --single \"golden baseline before the gt_drive swap\" \
     --nocapture --ignored record_seat_trace";

/// Prints the fixture, each line marked for the controller's `grep` and `cut`.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_seat_trace() {
    print_recording("seat", recording());
}

/// Today's seat and hull test against the committed recording, line for line.
#[test]
fn seat_trace_matches_the_fixture() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/seat_trace.csv");
    let recorded = read_fixture(&path, RECORD_WITH);
    assert_lines_match("seat_trace.csv", &recorded, &recording());
}

/// The scenes meet what they were laid out to meet: a trace in which no door
/// shut, no spot was refused or no post blocked would compare equal and prove
/// nothing about it.
#[test]
fn the_scenes_meet_what_they_test() {
    let all = recording();
    let rows = |prefix: &str| -> Vec<Vec<&str>> {
        all.iter()
            .filter(|row| row.starts_with(prefix))
            .map(|row| row.split(',').collect())
            .collect()
    };
    let count = |row: &[&str], column: usize| -> usize { row[column].parse().expect("a count") };

    let seats = rows("seat,");
    assert_eq!(seats.len(), 20);
    for row in &seats {
        assert_eq!(count(row, 5), 0, "{row:?}: nobody climbs in from the air");
        let shut = row[1] == "shut";
        assert_eq!(
            count(row, 4) == 0,
            shut,
            "{row:?}: only a shut door refuses"
        );
    }

    let exits = rows("exit,");
    assert_eq!(exits.len(), 60);
    for row in exits.iter().filter(|row| row[2] == "none") {
        assert_eq!(row[4], "none", "{row:?}: no clear spot, no exit");
    }
    assert!(exits.iter().any(|row| row[2] == "all" && row[4] != "none"));

    let hulls = rows("hull,");
    assert_eq!(hulls.len(), 18);
    for row in &hulls {
        let blocked = count(row, 2);
        assert!((1..=1911).contains(&blocked), "{row:?}: blocks");
    }
}
