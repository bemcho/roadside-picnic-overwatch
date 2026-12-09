//! Golden traces of Roadside's trip search and waypoint order, recorded on
//! today's code before the `gt_path` swap and compared bit for bit after it.
//!
//! [`trip_rows`] keeps every waypoint of the timed clicks through `route`, of
//! `find_path` on the tests' trips and of seeded trips round four sites.
//! [`order_rows`] keeps each answer and the state of one [`MoveOrder`] under
//! seeded calls, then the car ordered down the crater road and the stalker
//! ordered round a wall into a post that stalls them, one row a frame.
//!
//! The controller records the fixtures:
//!
//! ```text
//! pwq test --single "golden baseline before the gt_path swap" --nocapture --ignored record_path_traces
//! grep -h '^TRACE trip ' <job log> | cut -d' ' -f3- > tests/fixtures/trip_trace.csv
//! grep -h '^TRACE order ' <job log> | cut -d' ' -f3- > tests/fixtures/order_trace.csv
//! ```
//!
//! and compares them with `pwq test path_traces_match_the_fixtures`. The
//! comparison is of strings, exact by design: the crate must give the same
//! `f32`s, to the last bit. Only the [`adapter`] module is ported.

use std::time::Duration;

use bevy::ecs::system::SystemState;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;

use crate::player::camera::stalker_orbit;
use crate::player::path::{Mobility, Reach, find_path};
use crate::player::vehicle::{
    CARRIER_ROUTING, Carrier, Driving, HOVER_ROUTING, Vehicle, drive_vehicle,
};
use crate::player::{Locomotion, Player, STANDING, move_player};
use crate::world::{
    Body, Collider, CutScan, Pillar, Terrain, Unclimbable, crater_ramp, cut_scan, quarry_ramp,
};
use crate::zone::chapter_four::{EXCAVATOR_SHAPE, excavator_pose};

use super::{
    BY_CAR, MoveOrder, ON_FOOT, Routing, STALKER_ARRIVAL, Turning, VEHICLE_ARRIVAL, replan_order,
    route,
};

/// Everything the `gt_path` swap changes about reading an order.
mod adapter {
    use bevy::prelude::*;

    use super::MoveOrder;

    pub fn waypoints(order: &MoveOrder) -> Vec<Vec2> {
        order.waypoints().collect()
    }

    pub fn stops(order: &MoveOrder) -> Vec<Vec2> {
        order.stops().collect()
    }

    pub fn held(order: &MoveOrder) -> bool {
        order.is_held()
    }

    pub fn target(order: &MoveOrder) -> Option<Vec2> {
        order.target()
    }

    pub fn wants_replan(order: &MoveOrder) -> Option<Vec2> {
        order.wants_replan()
    }

    pub fn replace_leg(order: &mut MoveOrder, leg: Vec<Vec2>) {
        order.replace_leg(leg);
    }
}

/// A linear congruential generator: the same trips and calls every run.
struct Lcg(u32);

impl Lcg {
    fn draw(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0
    }

    /// The top bit: the low ones of this generator only alternate.
    fn bit(&mut self) -> bool {
        self.draw() >> 31 == 1
    }

    /// Up to 40 m either way, off any grid's lines.
    fn offset(&mut self) -> f32 {
        (self.draw() % 8000) as f32 * 0.01 - 40.0 + 0.013
    }

    fn offsets(&mut self) -> Vec2 {
        Vec2::new(self.offset(), self.offset())
    }
}

fn point(at: Vec2) -> String {
    format!("{};{}", at.x, at.y)
}

fn spot(at: Option<Vec2>) -> String {
    at.map_or_else(|| "none".into(), point)
}

/// The count, then every point.
fn points(list: &[Vec2]) -> String {
    list.iter()
        .fold(list.len().to_string(), |text, &at| text + " " + &point(at))
}

fn found(path: Option<Vec<Vec2>>) -> String {
    path.map_or_else(|| "none".into(), |path| points(&path))
}

// --- the trips ---

/// The wall of `path.rs`'s tests: seven posts a meter apart.
const WALL: &[Pillar] = &{
    let mut posts = [Pillar {
        x: 0.0,
        z: 0.0,
        radius: 0.6,
        bottom: 0.0,
        top: 3.0,
    }; 7];
    let mut i = 0;
    while i < 7 {
        posts[i].x = i as f32 - 3.0;
        i += 1;
    }
    posts
};
const WALL_AT: Vec2 = Vec2::new(40.0, -60.0);
const RING_AT: Vec2 = Vec2::new(80.0, -60.0);
const YARD: Vec2 = Vec2::new(844.6, -40.0);
const TRIP_SEED: u32 = 0x9E37_79B9;
const TRIPS_PER_SITE: usize = 16;

/// The mobility of `path.rs`'s wall and ring tests.
const TESTED: Mobility = Mobility {
    body: Body {
        radius: 0.35,
        height: 1.8,
    },
    max_depth: 1.0,
    max_grade: 1.0,
};
const ANY_SLOPE: Mobility = Mobility {
    max_grade: f32::INFINITY,
    ..ON_FOOT
};

/// The crater's solids, as `orders`' tests pose them: the stone of the cut
/// scans and the excavator.
fn crater_solids(terrain: &Terrain) -> Vec<(Collider, GlobalTransform)> {
    CutScan::ALL
        .iter()
        .map(|&scan| {
            let (pose, _) = cut_scan(scan);
            (Collider(scan.pillars()), GlobalTransform::from(pose))
        })
        .chain([(
            Collider(EXCAVATOR_SHAPE),
            GlobalTransform::from(excavator_pose(terrain)),
        )])
        .collect()
}

/// A solid standing on the ground at `at`.
fn standing(
    terrain: &Terrain,
    pillars: &'static [Pillar],
    at: Vec2,
) -> (Collider, GlobalTransform) {
    let y = terrain.mesh_height_at(at);
    (Collider(pillars), GlobalTransform::from_xyz(at.x, y, at.y))
}

/// The crater's solids, the wall, and `path.rs`'s closed ring of 48 posts.
fn scene(terrain: &Terrain) -> Vec<(Collider, GlobalTransform)> {
    let ring: Vec<Pillar> = (0..48)
        .map(|i| {
            let at = Vec2::from_angle(i as f32 * std::f32::consts::TAU / 48.0) * 6.0;
            Pillar {
                x: at.x,
                z: at.y,
                radius: 0.6,
                bottom: 0.0,
                top: 3.0,
            }
        })
        .collect();
    let mut solids = crater_solids(terrain);
    solids.push(standing(terrain, WALL, WALL_AT));
    solids.push(standing(
        terrain,
        Box::leak(ring.into_boxed_slice()),
        RING_AT,
    ));
    solids
}

/// The clicks of `time_click_orders`, through the game's own `route`.
fn click_rows(terrain: &Terrain) -> Vec<String> {
    let mut world = World::new();
    let car = world.spawn_empty().id();
    let carrier = world.spawn(Carrier::new()).id();
    world.spawn_batch(crater_solids(terrain));
    let mut state = SystemState::<Routing>::new(&mut world);
    let routing = state.get(&world).expect("valid queries");

    let floor = crater_ramp().last().copied().expect("a road");
    let golden = crater_ramp()[1];
    let quarry = quarry_ramp()[0];
    let hangar_road = Vec2::new(-844.8, 156.0);
    let rim = Vec2::new(-1172.4, 99.3);
    #[rustfmt::skip]
    let clicks = [
        ("stalker golden junction -> floor", None, golden, floor),
        ("stalker quarry junction -> floor", None, quarry, floor),
        ("stalker hangar road -> floor", None, hangar_road, floor),
        ("stalker rim -> floor", None, rim, floor),
        ("car golden junction -> floor", Some(car), golden, floor),
        ("car quarry junction -> floor", Some(car), quarry, floor),
        ("carrier quarry junction -> floor", Some(carrier), quarry, floor),
        ("stalker open field 150 m", None, Vec2::new(-400.0, 100.0), Vec2::new(-550.0, 140.0)),
        ("stalker west hills any slope", None, Vec2::new(-797.0, -550.0), Vec2::new(-837.0, -662.0)),
        ("stalker marsh 120 m", None, Vec2::new(-200.0, -420.0), Vec2::new(-320.0, -420.0)),
    ];
    clicks
        .into_iter()
        .map(|(name, vehicle, from, to)| {
            let path = route(terrain, &routing, vehicle, from, to);
            format!("click,{name},{}", found(path))
        })
        .collect()
}

/// One `find_path` over `solids`, as a row.
fn trip(
    terrain: &Terrain,
    solids: &[(Collider, GlobalTransform)],
    (case, name, mobility): (&str, &str, Mobility),
    (from, to): (Vec2, Vec2),
    reach: Reach,
) -> String {
    let solids = solids.iter().map(|(collider, pose)| (collider, pose));
    let path = find_path(terrain, solids, from, to, mobility, reach);
    let (from, to) = (point(from), point(to));
    format!("trip,{case},{name},{reach:?},{from},{to},{}", found(path))
}

/// The trips the existing tests search.
fn tested_trips(terrain: &Terrain, solids: &[(Collider, GlobalTransform)]) -> Vec<String> {
    let across = (WALL_AT - Vec2::Y * 5.0, WALL_AT + Vec2::Y * 5.0);
    let into_ring = (RING_AT - Vec2::Y * 20.0, RING_AT);
    let ramp = &quarry_ramp()[1..];
    let down = (ramp[0], ramp[ramp.len() - 1]);
    let on_ramp = Mobility {
        body: STANDING,
        ..TESTED
    };
    let mut rows = vec![
        trip(terrain, &[], ("open", "test", TESTED), across, Reach::Goal),
        trip(
            terrain,
            solids,
            ("wall", "test", TESTED),
            across,
            Reach::Goal,
        ),
        trip(
            terrain,
            solids,
            ("ring", "test", TESTED),
            into_ring,
            Reach::Goal,
        ),
        trip(
            terrain,
            solids,
            ("ring", "test", TESTED),
            into_ring,
            Reach::Nearest,
        ),
        trip(
            terrain,
            solids,
            ("ramp", "test-standing", on_ramp),
            down,
            Reach::Goal,
        ),
    ];
    let fallbacks = [
        (Vec2::new(-797.0, -550.0), Vec2::new(-837.0, -662.0)),
        (Vec2::new(-660.0, 434.0), Vec2::new(-547.0, 427.0)),
    ];
    for ends in fallbacks {
        for (name, mobility) in [("foot", ON_FOOT), ("any-slope", ANY_SLOPE)] {
            let case = ("fallback", name, mobility);
            rows.push(trip(terrain, solids, case, ends, Reach::Goal));
        }
    }
    rows
}

/// Sixteen trips round each of four sites, every mobility and both reaches.
fn seeded_trips(terrain: &Terrain, solids: &[(Collider, GlobalTransform)]) -> Vec<String> {
    let sites = [WALL_AT, quarry_ramp()[1], crater_ramp()[1], YARD];
    let movers = [
        ("foot", ON_FOOT),
        ("car", BY_CAR),
        ("carrier", CARRIER_ROUTING.0),
        ("galosh", HOVER_ROUTING),
        ("any-slope", ANY_SLOPE),
    ];
    let mut lcg = Lcg(TRIP_SEED);
    (0..sites.len() * TRIPS_PER_SITE)
        .map(|i| {
            let site = sites[i / TRIPS_PER_SITE];
            let ends = (site + lcg.offsets(), site + lcg.offsets());
            let (name, mobility) = movers[i % movers.len()];
            let reach = [Reach::Goal, Reach::Nearest][i % 2];
            trip(terrain, solids, ("seeded", name, mobility), ends, reach)
        })
        .collect()
}

fn trip_rows() -> Vec<String> {
    let terrain = Terrain::new();
    let solids = scene(&terrain);
    let mut rows = click_rows(&terrain);
    rows.extend(tested_trips(&terrain, &solids));
    rows.extend(seeded_trips(&terrain, &solids));
    rows
}

// --- the order's calls ---

const CALL_SEED: u32 = 0x85EB_CA6B;
const CALLS: usize = 2_500;
/// Seeded points lie this share of [`Lcg::offsets`] from the mover (4 m), near
/// enough for it to reach them between two orders.
const NEAR: f32 = 0.1;
/// How far a `steer` call moves the mover.
const STRIDE: f32 = 0.4;
/// The distance every progress report intends to move.
const INTENDED: f32 = 0.2;

/// One order under seeded calls, and a row for each.
struct Calls {
    order: MoveOrder,
    at: Vec2,
    lcg: Lcg,
    rows: Vec<String>,
}

impl Calls {
    fn row(&mut self, op: &str, args: &str, result: &str) {
        let order = &self.order;
        let state = format!(
            "w={}|s={}|run={}|back={}|held={}|target={}|replan={}|rem={}",
            adapter::waypoints(order).len(),
            adapter::stops(order).len(),
            order.runs(),
            order.backing_off(),
            adapter::held(order),
            spot(adapter::target(order)),
            spot(adapter::wants_replan(order)),
            order.remaining(self.at),
        );
        let i = self.rows.len();
        self.rows
            .push(format!("call,{i},{op},{args},{result},{state}"));
    }

    /// A row that also lists the whole path, for the calls that write it.
    fn path_row(&mut self, op: &str, args: &str) {
        self.row(op, args, "");
        let waypoints = points(&adapter::waypoints(&self.order));
        let stops = points(&adapter::stops(&self.order));
        if let Some(row) = self.rows.last_mut() {
            *row += &format!("|waypoints={waypoints}|stops={stops}");
        }
    }

    /// One to `most` points round the mover.
    fn leg(&mut self, most: u32) -> Vec<Vec2> {
        let count = 1 + self.lcg.draw() % most;
        (0..count)
            .map(|_| self.at + self.lcg.offsets() * NEAR)
            .collect()
    }

    fn steer(&mut self) {
        let args = point(self.at);
        let toward = self.order.steer(self.at);
        if let Some(toward) = toward {
            self.at += toward * STRIDE;
        }
        self.row("steer", &args, &spot(toward));
    }

    fn track(&mut self, moved: f32, dt: f32, turning: Turning) {
        self.order
            .track_progress(self.at, moved, INTENDED, dt, turning);
        let args = format!("{} {moved} {dt} {turning:?}", point(self.at));
        self.row("track", &args, "");
    }

    /// Progress that is nothing half the time, so that stalls happen.
    fn seeded_track(&mut self) {
        let drawn = (self.lcg.draw() % 50) as f32 * 0.01;
        let moved = if self.lcg.bit() { 0.0 } else { drawn };
        let dt = [0.05, 0.5, 0.9][(self.lcg.draw() % 3) as usize];
        let turning = if self.lcg.bit() {
            Turning::Reversing
        } else {
            Turning::InPlace
        };
        self.track(moved, dt, turning);
    }

    fn give(&mut self, path: Vec<Vec2>, run: bool, arrival: f32) {
        let args = format!("{} {run} {arrival} {}", point(self.at), points(&path));
        self.order.give(path, self.at, run, arrival);
        self.path_row("give", &args);
    }

    fn seeded_give(&mut self) {
        let path = self.leg(6);
        let run = self.lcg.bit();
        let arrival = if self.lcg.bit() {
            VEHICLE_ARRIVAL
        } else {
            STALKER_ARRIVAL
        };
        self.give(path, run, arrival);
    }

    fn append(&mut self) {
        let leg = self.leg(3);
        let args = format!("{} {}", point(self.at), points(&leg));
        self.order.append(leg, self.at);
        self.path_row("append", &args);
    }

    /// A new leg ending just beside the stop that wants one.
    fn replace(&mut self) {
        let Some(stop) = adapter::wants_replan(&self.order) else {
            return self.steer();
        };
        let mut leg = self.leg(3);
        if let Some(end) = leg.last_mut() {
            *end = stop + Vec2::X * STRIDE;
        }
        let args = points(&leg);
        adapter::replace_leg(&mut self.order, leg);
        self.path_row("replace_leg", &args);
    }

    fn seeded_call(&mut self) {
        match self.lcg.draw() % 100 {
            0..40 => self.steer(),
            40..70 => self.seeded_track(),
            70..75 => self.seeded_give(),
            75..80 => self.append(),
            80..85 => {
                self.order.hold();
                self.row("hold", "", "");
            }
            85..90 => {
                self.order.release();
                self.row("release", "", "");
            }
            90..95 => self.replace(),
            95..97 => {
                self.order.cancel();
                self.row("cancel", "", "");
            }
            _ => {
                self.at = self.lcg.offsets();
                let args = point(self.at);
                self.row("move", &args, "");
            }
        }
    }

    /// What the seeded calls are too short to reach: a back-off that runs out
    /// of time, then stalls until the order is dropped.
    fn boxed_in(&mut self, turning: Turning) {
        self.give(vec![self.at + Vec2::X * 60.0], false, STALKER_ARRIVAL);
        self.track(0.0, 0.9, turning);
        for _ in 0..5 {
            self.track(INTENDED, 0.9, turning);
        }
        for _ in 0..200 {
            if adapter::target(&self.order).is_none() {
                break;
            }
            self.track(0.0, 0.9, turning);
        }
    }
}

fn call_rows() -> Vec<String> {
    let mut calls = Calls {
        order: MoveOrder::default(),
        at: Vec2::ZERO,
        lcg: Lcg(CALL_SEED),
        rows: Vec::new(),
    };
    for _ in 0..CALLS {
        calls.seeded_call();
    }
    for turning in [Turning::InPlace, Turning::Reversing] {
        calls.boxed_in(turning);
    }
    calls.rows
}

// --- the car down the crater road ---

/// The app of `a_car_ordered_down_the_crater_road_arrives`, the car ordered.
fn car_app() -> (App, Entity, Entity) {
    let terrain = Terrain::new();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            50,
        )))
        .insert_resource(Terrain::new())
        .init_resource::<ButtonInput<KeyCode>>()
        .add_systems(Update, (replan_order, drive_vehicle).chain());
    for scan in CutScan::ALL {
        let (pose, _) = cut_scan(scan);
        app.world_mut()
            .spawn((Collider(scan.pillars()), pose, GlobalTransform::from(pose)));
    }
    let crater = crater_ramp();
    let (from, floor) = (crater[1], crater[crater.len() - 1]);
    let heading = crater[2] - from;
    let car = app
        .world_mut()
        .spawn((
            Vehicle::default(),
            Transform::from_xyz(from.x, terrain.mesh_height_at(from), from.y)
                .with_rotation(Quat::from_rotation_y(heading.x.atan2(heading.y))),
        ))
        .id();
    let mut state = SystemState::<Routing>::new(app.world_mut());
    let routing = state.get(app.world()).expect("valid queries");
    let path = route(&terrain, &routing, Some(car), from, floor).expect("a route down");
    let player = app
        .world_mut()
        .spawn((Player::default(), Transform::default(), Driving(car)))
        .id();
    app.world_mut()
        .get_mut::<MoveOrder>(player)
        .expect("order")
        .give(path, from, false, VEHICLE_ARRIVAL);
    (app, car, player)
}

/// One row a frame until the order is done.
fn car_rows() -> Vec<String> {
    let (mut app, car, player) = car_app();
    let mut rows = Vec::new();
    for frame in 0..3600 {
        app.update();
        let at = app.world().get::<Transform>(car).expect("car");
        let order = app.world().get::<MoveOrder>(player).expect("order");
        let (to, turned) = (at.translation, at.rotation);
        let ahead = adapter::waypoints(order).len();
        rows.push(format!(
            "car,{frame},{},{},{},{},{},{},{},{ahead},{}",
            to.x,
            to.y,
            to.z,
            turned.x,
            turned.y,
            turned.z,
            turned.w,
            order.backing_off(),
        ));
        if ahead == 0 {
            break;
        }
    }
    rows
}

// --- the stalker into a post ---

const STALKER_FRAMES: usize = 400;
const POST_FRAME: usize = 30;
const POST: &[Pillar] = &[Pillar {
    x: 0.0,
    z: 0.0,
    radius: 0.4,
    bottom: 0.0,
    top: 3.0,
}];

/// The world of `moving_app` (no keys held), the wall, and the stalker south
/// of it, ordered to two stops beyond.
fn stalker_app(terrain: &Terrain) -> (App, Entity) {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            50,
        )))
        .insert_resource(Terrain::new())
        .init_resource::<ButtonInput<KeyCode>>()
        .add_systems(Update, (replan_order, move_player).chain());
    app.world_mut()
        .spawn((Transform::default(), stalker_orbit(0.0, Vec3::ZERO)));
    let wall = standing(terrain, WALL, WALL_AT);
    let from = Vec2::new(40.0, -66.0);
    let (first, second) = (Vec2::new(40.0, -52.0), Vec2::new(46.0, -46.0));
    let leg = |start, end| {
        find_path(
            terrain,
            [(&wall.0, &wall.1)],
            start,
            end,
            ON_FOOT,
            Reach::Goal,
        )
        .expect("a way round the wall")
    };
    let (there, on) = (leg(from, first), leg(first, second));
    app.world_mut().spawn(wall);
    let player = app
        .world_mut()
        .spawn((
            Player::default(),
            Locomotion {
                motion: gt_collision::Walker {
                    grounded: true,
                    ..default()
                },
                ..default()
            },
            Transform::from_xyz(from.x, terrain.height_at(from.x, from.y), from.y),
        ))
        .id();
    let mut order = app.world_mut().get_mut::<MoveOrder>(player).expect("order");
    order.give(there, from, false, STALKER_ARRIVAL);
    order.append(on, from);
    (app, player)
}

/// Stands a post on the next waypoint the stalker has not all but reached: its
/// 0.75 m of contact keeps them from the 0.6 m that would pass the waypoint.
fn drop_post(app: &mut App, terrain: &Terrain, player: Entity) {
    let at = app.world().get::<Transform>(player).expect("player");
    let at = at.translation.xz();
    let order = app.world().get::<MoveOrder>(player).expect("order");
    let next = adapter::waypoints(order)
        .into_iter()
        .find(|next| next.distance(at) > 1.5)
        .expect("still on the way");
    app.world_mut()
        .spawn((standing(terrain, POST, next), Unclimbable));
}

fn stalker_rows() -> Vec<String> {
    let terrain = Terrain::new();
    let (mut app, player) = stalker_app(&terrain);
    (0..STALKER_FRAMES)
        .map(|frame| {
            if frame == POST_FRAME {
                drop_post(&mut app, &terrain, player);
            }
            app.update();
            let at = app.world().get::<Transform>(player).expect("player");
            let gait = app.world().get::<Locomotion>(player).expect("gait").gait;
            let order = app.world().get::<MoveOrder>(player).expect("order");
            let to = at.translation;
            format!(
                "stalker,{frame},{},{},{},{gait:?},{},{},{},{}",
                to.x,
                to.y,
                to.z,
                adapter::waypoints(order).len(),
                adapter::stops(order).len(),
                order.backing_off(),
                order.runs(),
            )
        })
        .collect()
}

fn order_rows() -> Vec<String> {
    let mut rows = call_rows();
    rows.extend(car_rows());
    rows.extend(stalker_rows());
    rows
}

/// Prints both fixtures, each line marked for the controller's `grep`.
#[test]
#[ignore = "records the fixtures; the controller runs it"]
fn record_path_traces() {
    let (trips, orders) = (trip_rows(), order_rows());
    // The harness may have left its own words on the line.
    println!();
    for line in trips {
        println!("TRACE trip {line}");
    }
    for line in orders {
        println!("TRACE order {line}");
    }
}

/// Today's paths and orders against the committed recordings, line for line.
#[test]
fn path_traces_match_the_fixtures() {
    for (file, replay) in [
        ("trip_trace.csv", trip_rows as fn() -> Vec<String>),
        ("order_trace.csv", order_rows),
    ] {
        let path = format!("{}/tests/fixtures/{file}", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(&path).unwrap_or_else(|error| {
            panic!(
                "no path trace at {path} ({error}). Record it with:\n\
                 pwq test --single \"golden baseline before the gt_path swap\" --nocapture \
                 --ignored record_path_traces"
            )
        });
        let replayed = replay();
        let recorded: Vec<&str> = text.lines().collect();
        for (line, (golden, new)) in recorded.iter().zip(&replayed).enumerate() {
            assert_eq!(new, golden, "{file}, line {}", line + 1);
        }
        assert_eq!(replayed.len(), recorded.len(), "the lines of {file}");
    }
}
