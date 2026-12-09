//! Golden trace of Roadside's route line, recorded on today's code before the
//! `gt_path` route swap and compared bit for bit after it.
//!
//! [`trace_rows`] keeps every point of the line over the real [`Terrain`], as the
//! bits of its three `f32`s (`case,kind,index,x,y,z`), for:
//!
//! - `hill`: one leg over rising ground, `(40, -40)` to `(70, -10)`;
//! - `water`: a leg of 60 m through the deepest pool of the marsh (found by a scan
//!   of the marsh at 6 m, as the vehicle tests do), so its points ride the water;
//! - `single`: an order with one waypoint, and the head toward it;
//! - `across`: a click across the map, `(-1500, -1500)` to `(1500, 1500)`, which
//!   hits the 64-step cap;
//! - `order`: four waypoints, the line after the first refresh, after a repeated
//!   one (which answers false), after each suffix as waypoints are reached and
//!   after the order ends, with the head from the stalker's place (one point, then
//!   five along the first leg).
//!
//! Each refresh adds a row `case,refresh,step,answer,length`. The line of step `n`
//! has the kind `line{n}`, a head `head{n}`, and the five along the first leg
//! `leg{n}`.
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline before the gt_path route swap" --nocapture --ignored record_route_trace
//! grep -h '^TRACE route ' <job log> | cut -d' ' -f3- > tests/fixtures/route_trace.csv
//! ```
//!
//! (`--ignored record_r` records this trace and the fill's in one job) and compares
//! it with `pwq test route_trace_matches_the_fixture`. The comparison is of strings,
//! exact by design: the crate must give the same `f32`s, to the last bit. Only the
//! [`adapter`] module is ported.

use std::path::Path;

use bevy::prelude::*;
use gt_playtest::golden::{assert_lines_match, print_recording, read_fixture};

use crate::world::{SWAMP, Terrain};

/// Everything the `gt_path` swap changes about laying the line.
mod adapter {
    use bevy::prelude::*;
    use gt_path::RouteLine;

    use crate::world::Terrain;

    use super::super::{ROUTE, surface};

    /// The line through an order's waypoints, and the head from the mover to the
    /// first one.
    pub struct Line(RouteLine);

    impl Line {
        pub fn new() -> Self {
            Self(RouteLine::default())
        }

        /// Rebuilds the line if `waypoints` differ from the last ones; whether it did.
        pub fn refresh(&mut self, terrain: &Terrain, waypoints: &[[f32; 2]]) -> bool {
            self.0.refresh(waypoints, ROUTE, surface(terrain))
        }

        /// The line itself.
        pub fn points(&self) -> Vec<Vec3> {
            self.0.line().iter().copied().map(Vec3::from).collect()
        }

        /// What is drawn: the head from `at` to the first waypoint, then the line
        /// without its first point; nothing without a waypoint.
        pub fn from(&self, terrain: &Terrain, at: Vec2, _waypoints: &[[f32; 2]]) -> Vec<Vec3> {
            self.0
                .from(at.to_array(), ROUTE, surface(terrain))
                .map(Vec3::from)
                .collect()
        }
    }

    /// One leg laid over the ground, or over the water where it wades.
    pub fn leg(terrain: &Terrain, from: Vec2, to: Vec2) -> Vec<Vec3> {
        gt_path::drape(from.to_array(), to.to_array(), ROUTE, surface(terrain))
            .map(Vec3::from)
            .collect()
    }
}

use adapter::{Line, leg};

/// The order's waypoints, world x and z.
const ORDER: [[f32; 2]; 4] = [
    [844.6, -40.0],
    [850.0, -30.0],
    [870.0, -30.0],
    [880.0, -10.0],
];

/// Where the stalker stands for the order's heads.
const STALKER: Vec2 = Vec2::new(840.0, -45.0);

/// The leg through the marsh's deepest pool, 30 m either side of it. The scan
/// is the terrain's own and seed-free: the same pool every run.
fn water_leg(terrain: &Terrain) -> (Vec2, Vec2) {
    let depth = |at: Vec2| terrain.water_depth_at(at.x, at.y);
    let pool = (-30..=30)
        .flat_map(|i| (-30..=30).map(move |j| SWAMP + Vec2::new(i as f32, j as f32) * 6.0))
        .max_by(|a, b| depth(*a).total_cmp(&depth(*b)))
        .expect("the marsh has pools");
    (pool - Vec2::Y * 30.0, pool + Vec2::Y * 30.0)
}

/// A row per point: the bits of its three coordinates.
fn point_rows(case: &str, kind: &str, points: &[Vec3]) -> Vec<String> {
    points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            format!(
                "{case},{kind},{i},{:08x},{:08x},{:08x}",
                p.x.to_bits(),
                p.y.to_bits(),
                p.z.to_bits()
            )
        })
        .collect()
}

fn refresh_row(case: &str, step: usize, answer: bool, line: &Line) -> String {
    format!("{case},refresh,{step},{answer},{}", line.points().len())
}

/// The order: refreshed twice, then with each suffix as waypoints are reached,
/// then empty; each step's line and head.
fn order_rows(terrain: &Terrain) -> Vec<String> {
    let first_leg_start = Vec2::from(ORDER[0]);
    let first_leg_end = Vec2::from(ORDER[1]);
    let steps: [&[[f32; 2]]; 6] = [&ORDER, &ORDER, &ORDER[1..], &ORDER[2..], &ORDER[3..], &[]];
    let mut line = Line::new();
    let mut rows = Vec::new();
    for (step, waypoints) in steps.into_iter().enumerate() {
        let answer = line.refresh(terrain, waypoints);
        rows.push(refresh_row("order", step, answer, &line));
        rows.extend(point_rows("order", &format!("line{step}"), &line.points()));
        let head = line.from(terrain, STALKER, waypoints);
        rows.extend(point_rows("order", &format!("head{step}"), &head));
        if step == 2 {
            // Walking the first leg: the order is down to the rest.
            let along: Vec<Vec3> = (0..5)
                .flat_map(|k| {
                    let at = first_leg_start.lerp(first_leg_end, k as f32 / 4.0);
                    line.from(terrain, at, waypoints)
                })
                .collect();
            rows.extend(point_rows("order", &format!("leg{step}"), &along));
        }
    }
    rows
}

/// The order with one waypoint.
fn single_rows(terrain: &Terrain) -> Vec<String> {
    let waypoints = [[60.0, -20.0]];
    let mut line = Line::new();
    let answer = line.refresh(terrain, &waypoints);
    let mut rows = vec![refresh_row("single", 0, answer, &line)];
    rows.extend(point_rows("single", "line0", &line.points()));
    let head = line.from(terrain, Vec2::new(50.0, -20.0), &waypoints);
    rows.extend(point_rows("single", "head0", &head));
    rows
}

/// Every row of the trace, case by case.
fn trace_rows() -> Vec<String> {
    let terrain = Terrain::new();
    let (water_from, water_to) = water_leg(&terrain);
    let legs = [
        ("hill", Vec2::new(40.0, -40.0), Vec2::new(70.0, -10.0)),
        ("water", water_from, water_to),
        ("across", Vec2::splat(-1500.0), Vec2::splat(1500.0)),
    ];
    let mut rows = Vec::new();
    for (case, from, to) in legs {
        rows.extend(point_rows(case, "leg", &leg(&terrain, from, to)));
    }
    rows.extend(single_rows(&terrain));
    rows.extend(order_rows(&terrain));
    rows
}

const RECORD_WITH: &str = "pwq test --single \"golden baseline before the gt_path route swap\" \
                           --nocapture --ignored record_route_trace";

#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_route_trace() {
    print_recording("route", trace_rows());
}

/// Today's route line against the committed recording, line for line.
#[test]
fn route_trace_matches_the_fixture() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/route_trace.csv");
    let recorded = read_fixture(&path, RECORD_WITH);
    assert_lines_match("route_trace.csv", &recorded, &trace_rows());
}

#[test]
fn a_replay_gives_the_same_route_rows() {
    assert_eq!(trace_rows(), trace_rows());
}

#[test]
fn the_route_trace_reaches_what_it_pins() {
    let rows = trace_rows();
    let count = |prefix: &str| rows.iter().filter(|row| row.starts_with(prefix)).count();
    // A click across the map costs the cap: 64 steps, 65 points.
    assert_eq!(count("across,leg,"), 65);
    // The water leg rides the water: a point lies higher than the bare ground.
    let terrain = Terrain::new();
    let (from, to) = water_leg(&terrain);
    let wet = leg(&terrain, from, to)
        .iter()
        .filter(|p| terrain.water_depth_at(p.x, p.z) > 0.0)
        .count();
    assert!(wet > 0, "the water leg never meets water");
    // One waypoint is one point, and the head runs to it.
    assert_eq!(count("single,line0,"), 1);
    assert!(count("single,head0,") > 1);
    // The refresh answers: built, unchanged, a suffix, a suffix, a suffix, ended.
    let answers = rows
        .iter()
        .filter(|row| row.starts_with("order,refresh,"))
        .map(|row| row.split(',').nth(3).unwrap_or(""))
        .collect::<Vec<_>>();
    assert_eq!(answers, ["true", "false", "true", "true", "true", "true"]);
    assert_eq!(count("order,line5,"), 0, "the order ended: no line");
    assert!(count("order,leg2,") > 5, "five heads along the first leg");
}
