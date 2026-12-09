//! Golden trace of the clock, the weather, the wind and the sky's light,
//! recorded on today's code before the `gt_atmos` swap and compared line for
//! line after it.
//!
//! Three kinds of rows, all text:
//!
//! - `sweep`: every 0.1 game hour over eight game days, the weather, the
//!   water on the ground, the daylight and the sun's and moon's directions;
//! - `day`: days 0 to 399 at 00:30, 12:00 and 23:30, the weather and the
//!   water, for the spells and the midnight blend;
//! - `frame`: the real systems (`advance_clock`, `blow_wind`,
//!   `light_the_sky` and the camera's indoor and outdoor observers) at the
//!   game's 1/60 s, through [`PHASES`]: the first ten seconds, eight game
//!   days with T held, a hold and a release, two skips, a load onto a rain
//!   day and onto the morning after it, and the camera indoors and out. A
//!   frame row has the clock, the weather, the wind, the water, the
//!   daylight, both lights and the camera's exposure and fog. Kept: frame 0
//!   (after the start and the camera's spawn, before any update), every tenth
//!   frame, and the first and last three frames of each phase.
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline before the gt_atmos swap" --nocapture --ignored record_atmos_trace
//! grep -h '^TRACE atmos ' <job log> | cut -d' ' -f3- > tests/fixtures/atmos_trace.csv
//! ```
//!
//! and compares it with `pwq test atmos_trace_matches_the_fixture
//! the_atmos_script_reaches_what_it_scripts`. The comparison is of strings,
//! exact by design: one ulp anywhere fails it. Only the [`adapter`] module is
//! ported.

use std::sync::OnceLock;
use std::time::Duration;

use bevy::prelude::*;

use super::indoors::Indoors;

/// Everything the `gt_atmos` swap rewrites: how the trace builds its app,
/// starts the sky, acts on the clock and reads today's state, in plain data.
mod adapter {
    use bevy::asset::AssetPlugin;
    use bevy::camera::Exposure;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::light::atmosphere::ScatteringMedium;
    use bevy::pbr::DistanceFog;
    use bevy::prelude::*;
    use bevy::time::TimeUpdateStrategy;

    use crate::player::PlayerCamera;

    use super::super::ground_fog::camera_distance_fog;
    use super::super::sky::atmos;
    use super::super::weather;
    use super::super::{Moon, Sun, Weather, Wind, WorldClock, indoors, spawn_sky};
    use super::{Conditions, FRAME, LightRow, Snapshot, Water};

    /// The weather a `weather` resource holds, as plain numbers.
    fn conditions_of(weather: &Weather) -> Conditions {
        Conditions {
            sky: format!("{:?}", weather.sky),
            temperature: weather.temperature,
            humidity: weather.humidity,
            fog: weather.fog,
            cloud: weather.cloud,
            wind: [weather.wind.x, weather.wind.y],
        }
    }

    /// The water on the ground and its wetness, for `weather` at `clock`.
    fn water_of(weather: &Weather, clock: WorldClock) -> Water {
        let atmos = atmos();
        let [wet, puddles, raining, spare] = atmos.ground_water(weather, &clock).lanes();
        Water {
            wet,
            puddles,
            raining,
            spare,
            wetness: atmos.ground_wetness(weather, &clock),
        }
    }

    /// The weather `hours` into the run, as the clock gives it.
    pub(super) fn conditions_at(hours: f32) -> Conditions {
        conditions_of(&atmos().weather(&WorldClock::at(hours)))
    }

    /// The water on the ground `hours` into the run.
    pub(super) fn water_at(hours: f32) -> Water {
        let clock = WorldClock::at(hours);
        water_of(&atmos().weather(&clock), clock)
    }

    /// The direction of the sun at `hour`.
    pub(super) fn sun(hour: f32) -> [f32; 3] {
        atmos().sun_direction(hour).to_array()
    }

    /// The direction of the moon at `hour`.
    pub(super) fn moon(hour: f32) -> [f32; 3] {
        atmos().moon_direction(hour).to_array()
    }

    /// The daylight at `hour`.
    pub(super) fn daylight(hour: f32) -> f32 {
        atmos().sun.daylight(hour)
    }

    /// An app with the game's clock, wind and sky systems, in the game's
    /// order, and the camera's indoor observers.
    pub(super) fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<ScatteringMedium>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(atmos())
            .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME))
            .add_observer(indoors::go_indoors)
            .add_observer(indoors::go_outdoors)
            .add_systems(
                Update,
                (
                    weather::advance_clock,
                    weather::blow_wind,
                    weather::light_the_sky,
                )
                    .chain(),
            );
        app
    }

    /// Starts the clock and spawns the sun and the moon, as entering the game does.
    pub(super) fn start(world: &mut World) {
        world
            .run_system_once(weather::start_clock)
            .expect("the clock starts");
        world.run_system_once(spawn_sky).expect("the sky spawns");
    }

    /// The camera the sky lights.
    pub(super) fn camera() -> impl Bundle {
        (
            PlayerCamera,
            Exposure { ev100: 13.0 },
            camera_distance_fog(),
            Transform::default(),
        )
    }

    /// Stops the clock.
    pub(super) fn hold(world: &mut World) {
        world.resource_mut::<WorldClock>().hold();
    }

    /// Starts it again, `skipped` hours later.
    pub(super) fn release(world: &mut World, skipped: f32) {
        world.resource_mut::<WorldClock>().release(skipped);
    }

    /// Moves the clock on to the next `hour`.
    pub(super) fn skip_to(world: &mut World, hour: f32) {
        world.resource_mut::<WorldClock>().skip_to(hour);
    }

    /// Sets the clock to `hours`, as a load does.
    pub(super) fn set_clock(world: &mut World, hours: f32) {
        *world.resource_mut::<WorldClock>() = WorldClock::at(hours);
    }

    /// The clock's hours.
    pub(super) fn hours(world: &World) -> f32 {
        world.resource::<WorldClock>().hours()
    }

    /// One light's pose and settings.
    fn lamp<Of: Component>(world: &mut World) -> LightRow {
        let mut lights = world.query_filtered::<(&Transform, &DirectionalLight), With<Of>>();
        let (transform, light) = lights.single(world).expect("one light of the kind");
        let colour = light.color.to_linear();
        LightRow {
            translation: transform.translation.to_array(),
            rotation: transform.rotation.to_array(),
            lux: light.illuminance,
            shadows: light.shadow_maps_enabled,
            colour: [colour.red, colour.green, colour.blue, colour.alpha],
        }
    }

    /// Everything a frame row says, read from the world.
    pub(super) fn snapshot(world: &mut World, camera: Entity) -> Snapshot {
        let clock = *world.resource::<WorldClock>();
        let weather = *world.resource::<Weather>();
        let wind = *world.resource::<Wind>();
        let exposure = world
            .get::<Exposure>(camera)
            .expect("the camera's exposure");
        let ev100 = exposure.ev100;
        let fog = world.get::<DistanceFog>(camera).expect("the camera's fog");
        let (haze, glow) = (
            fog.color.to_linear(),
            fog.directional_light_color.to_linear(),
        );
        Snapshot {
            hours: clock.hours(),
            held: clock.held(),
            conditions: conditions_of(&weather),
            wind_velocity: [wind.velocity.x, wind.velocity.y],
            gust: wind.gust,
            seconds: wind.seconds,
            water: water_of(&weather, clock),
            daylight: atmos().daylight(&clock),
            sun: lamp::<Sun>(world),
            moon: lamp::<Moon>(world),
            ev100,
            fog: [haze.red, haze.green, haze.blue, haze.alpha],
            glow: [glow.red, glow.green, glow.blue, glow.alpha],
        }
    }
}

/// The frame the trace runs at, the game's 1/60 s.
const FRAME: Duration = Duration::from_nanos(16_666_667);
/// Every this many frames a frame row is kept.
const SAMPLE: usize = 10;
/// How many of a phase's first and last frames are kept.
const EDGE: usize = 3;
/// Game hours the sweep steps by, over eight days.
const SWEEP_STEP: f32 = 0.1;
const SWEEP_ROWS: usize = 1_920;
/// Days the `day` rows cover, and the hours of each.
const DAYS: i32 = 400;
const DAY_HOURS: [f32; 3] = [0.5, 12.0, 23.5];
/// The indoor set's layer and exposure, as the Borscht's hall has.
const INDOORS: Indoors = Indoors {
    layer: 5,
    ev100: 7.0,
};

/// The weather, in plain numbers.
struct Conditions {
    sky: String,
    temperature: f32,
    humidity: f32,
    fog: f32,
    cloud: f32,
    wind: [f32; 2],
}

/// The water on the ground: the surfaces' uniform, then the ground's wetness.
struct Water {
    wet: f32,
    puddles: f32,
    raining: f32,
    spare: f32,
    wetness: f32,
}

/// A directional light.
struct LightRow {
    translation: [f32; 3],
    rotation: [f32; 4],
    lux: f32,
    shadows: bool,
    colour: [f32; 4],
}

/// The world at the end of one frame.
struct Snapshot {
    hours: f32,
    held: bool,
    conditions: Conditions,
    wind_velocity: [f32; 2],
    gust: f32,
    seconds: f32,
    water: Water,
    daylight: f32,
    sun: LightRow,
    moon: LightRow,
    /// The camera's exposure, its haze and its glow (`DistanceFog`'s colours).
    ev100: f32,
    fog: [f32; 4],
    glow: [f32; 4],
}

/// One kept frame.
struct Frame {
    number: usize,
    phase: &'static str,
    now: Snapshot,
}

/// A row being written: cells joined by commas, floats with `{}`, which
/// round-trips.
#[derive(Default)]
struct Line(Vec<String>);

impl Line {
    fn new(kind: &str) -> Self {
        Line::default().text(kind)
    }

    fn text(mut self, cell: impl ToString) -> Self {
        self.0.push(cell.to_string());
        self
    }

    fn nums(mut self, cells: &[f32]) -> Self {
        self.0.extend(cells.iter().map(f32::to_string));
        self
    }

    fn conditions(self, c: &Conditions) -> Self {
        self.text(&c.sky)
            .nums(&[c.temperature, c.humidity, c.fog, c.cloud])
            .nums(&c.wind)
    }

    fn water(self, w: &Water) -> Self {
        self.nums(&[w.wet, w.puddles, w.raining, w.spare, w.wetness])
    }

    fn light(self, l: &LightRow) -> Self {
        self.nums(&l.translation)
            .nums(&l.rotation)
            .nums(&[l.lux])
            .text(l.shadows)
            .nums(&l.colour)
    }

    fn done(self) -> String {
        self.0.join(",")
    }
}

impl Frame {
    fn line(&self) -> String {
        let now = &self.now;
        Line::new("frame")
            .text(self.number)
            .text(self.phase)
            .nums(&[now.hours])
            .text(now.held)
            .conditions(&now.conditions)
            .nums(&now.wind_velocity)
            .nums(&[now.gust, now.seconds])
            .water(&now.water)
            .nums(&[now.daylight])
            .light(&now.sun)
            .light(&now.moon)
            .nums(&[now.ev100])
            .nums(&now.fog)
            .nums(&now.glow)
            .done()
    }
}

/// The sweep's rows: the weather, the water, the daylight and the two
/// bodies' directions every [`SWEEP_STEP`] hours.
fn sweep_rows() -> Vec<String> {
    (0..SWEEP_ROWS)
        .map(|k| {
            let hours = k as f32 * SWEEP_STEP;
            let hour = hours.rem_euclid(24.0);
            Line::new("sweep")
                .nums(&[hours])
                .conditions(&adapter::conditions_at(hours))
                .water(&adapter::water_at(hours))
                .nums(&[adapter::daylight(hour)])
                .nums(&adapter::sun(hour))
                .nums(&adapter::moon(hour))
                .done()
        })
        .collect()
}

/// The day rows: the weather and the water at three hours of every day.
fn day_rows() -> Vec<String> {
    (0..DAYS)
        .flat_map(|day| DAY_HOURS.map(|hour| day as f32 * 24.0 + hour))
        .map(|hours| {
            Line::new("day")
                .nums(&[hours])
                .conditions(&adapter::conditions_at(hours))
                .water(&adapter::water_at(hours))
                .done()
        })
        .collect()
}

/// What a phase does to the world before its first frame.
#[derive(Clone, Copy)]
enum Begin {
    Nothing,
    Hold,
    /// Releases the clock, the hours it skips given.
    Release(f32),
    SkipTo(f32),
    /// A load onto the midnight of the first rain day.
    RainDay,
    /// A load onto the midnight after the rain.
    AfterRain,
    Indoors,
    Outdoors,
}

/// A stretch of frames with one thing done at its start, T held or not.
struct Phase {
    name: &'static str,
    frames: usize,
    /// T is held: the clock runs fast.
    fast: bool,
    begin: Begin,
}

const PHASES: [Phase; 10] = [
    Phase {
        name: "start",
        frames: 600,
        fast: false,
        begin: Begin::Nothing,
    },
    Phase {
        name: "lapse",
        frames: 17_280,
        fast: true,
        begin: Begin::Nothing,
    },
    Phase {
        name: "hold",
        frames: 300,
        fast: false,
        begin: Begin::Hold,
    },
    Phase {
        name: "release",
        frames: 300,
        fast: false,
        begin: Begin::Release(2.5),
    },
    Phase {
        name: "skip",
        frames: 120,
        fast: false,
        begin: Begin::SkipTo(10.0),
    },
    Phase {
        name: "midnight",
        frames: 300,
        fast: true,
        begin: Begin::SkipTo(22.5),
    },
    Phase {
        name: "rain",
        frames: 600,
        fast: true,
        begin: Begin::RainDay,
    },
    Phase {
        name: "after-rain",
        frames: 600,
        fast: true,
        begin: Begin::AfterRain,
    },
    Phase {
        name: "indoors",
        frames: 60,
        fast: false,
        begin: Begin::Indoors,
    },
    Phase {
        name: "outdoors",
        frames: 60,
        fast: false,
        begin: Begin::Outdoors,
    },
];

/// Whether `day`'s noon is rainy.
fn rains_at_noon(day: i32) -> bool {
    adapter::conditions_at(day as f32 * 24.0 + 12.0).sky == "Rain"
}

/// The first rain day after a dry one, and the first day after it that
/// does not rain.
fn rain_days() -> (i32, i32) {
    let rain = (1..DAYS)
        .find(|&day| rains_at_noon(day) && !rains_at_noon(day - 1))
        .expect("a rain day after a dry one");
    let after = (rain + 1..)
        .find(|&day| !rains_at_noon(day))
        .expect("the rain lets up");
    (rain, after)
}

impl Begin {
    fn apply(self, world: &mut World, camera: Entity) {
        match self {
            Begin::Nothing => {}
            Begin::Hold => adapter::hold(world),
            Begin::Release(skipped) => adapter::release(world, skipped),
            Begin::SkipTo(hour) => adapter::skip_to(world, hour),
            Begin::RainDay => adapter::set_clock(world, rain_days().0 as f32 * 24.0),
            Begin::AfterRain => adapter::set_clock(world, rain_days().1 as f32 * 24.0),
            Begin::Indoors => {
                world.entity_mut(camera).insert(INDOORS);
            }
            Begin::Outdoors => {
                world.entity_mut(camera).remove::<Indoors>();
            }
        }
    }
}

/// Everything one scripted run wrote.
struct Trace {
    /// The sweep's rows, the day rows and the frame rows, in the fixture's order.
    lines: Vec<String>,
    frames: Vec<Frame>,
    /// The clock's hours right after each phase's first action, before its first frame.
    landings: Vec<(&'static str, f32)>,
}

impl Trace {
    fn phase(&self, name: &str) -> Vec<&Frame> {
        self.frames
            .iter()
            .filter(|frame| frame.phase == name)
            .collect()
    }

    fn landing(&self, name: &str) -> f32 {
        self.landings
            .iter()
            .find(|(phase, _)| *phase == name)
            .map(|&(_, hours)| hours)
            .expect("a phase's landing")
    }
}

/// Whether the frame numbered `number`, the `k`-th of a phase of `frames`, is kept.
fn is_kept(number: usize, k: usize, frames: usize) -> bool {
    number % SAMPLE == 0 || k < EDGE || k + EDGE >= frames
}

/// Presses or lets go of T in the app's keys.
fn hold_t(app: &mut App, held: bool) {
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    if held {
        keys.press(KeyCode::KeyT);
    } else {
        keys.release(KeyCode::KeyT);
    }
}

/// Runs the script: the game's systems through every phase.
fn run() -> Trace {
    let mut app = adapter::app();
    adapter::start(app.world_mut());
    let camera = app.world_mut().spawn(adapter::camera()).id();
    let mut frames = vec![Frame {
        number: 0,
        phase: PHASES[0].name,
        now: adapter::snapshot(app.world_mut(), camera),
    }];
    // The first update has no time passed: it is not a frame of the trace.
    app.update();
    let mut landings = Vec::new();
    let mut number = 0;
    for phase in &PHASES {
        hold_t(&mut app, phase.fast);
        phase.begin.apply(app.world_mut(), camera);
        landings.push((phase.name, adapter::hours(app.world())));
        for k in 0..phase.frames {
            app.update();
            number += 1;
            if is_kept(number, k, phase.frames) {
                frames.push(Frame {
                    number,
                    phase: phase.name,
                    now: adapter::snapshot(app.world_mut(), camera),
                });
            }
        }
    }
    let lines = sweep_rows()
        .into_iter()
        .chain(day_rows())
        .chain(frames.iter().map(Frame::line))
        .collect();
    Trace {
        lines,
        frames,
        landings,
    }
}

/// The run every comparing test reads, made once.
fn trace() -> &'static Trace {
    static TRACE: OnceLock<Trace> = OnceLock::new();
    TRACE.get_or_init(run)
}

/// Prints the rows, each marked for the controller's `grep` and `cut`.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_atmos_trace() {
    // The harness may have left its own words on the line.
    println!();
    for line in &run().lines {
        println!("TRACE atmos {line}");
    }
}

/// Today's clock, weather, wind and sky light against the committed
/// recording, line for line.
#[test]
fn atmos_trace_matches_the_fixture() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/atmos_trace.csv"
    );
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "no atmos trace at {path} ({error}). Record it with:\n\
             pwq test --single \"golden baseline before the gt_atmos swap\" --nocapture \
             --ignored record_atmos_trace"
        )
    });
    let recorded: Vec<&str> = text.lines().collect();
    let replayed = &trace().lines;
    for (line, (golden, new)) in recorded.iter().zip(replayed).enumerate() {
        assert_eq!(new, golden, "atmos_trace.csv, line {}", line + 1);
    }
    assert_eq!(
        replayed.len(),
        recorded.len(),
        "the lines of atmos_trace.csv"
    );
}

/// Two runs of the script write the same rows.
#[test]
fn the_atmos_trace_replays_the_same_twice() {
    assert_eq!(run().lines, trace().lines);
}

/// The script does what the plan says of it, so a fixture that matches means
/// something.
#[test]
fn the_atmos_script_reaches_what_it_scripts() {
    let trace = trace();
    let sweep = trace
        .lines
        .iter()
        .filter(|l| l.starts_with("sweep,"))
        .count();
    let days = trace.lines.iter().filter(|l| l.starts_with("day,")).count();
    assert_eq!((sweep, days), (SWEEP_ROWS, DAYS as usize * DAY_HOURS.len()));

    let start = trace.phase("start");
    let lapse = trace.phase("lapse");
    let span = lapse.last().map(|f| f.now.hours).unwrap_or_default()
        - start.last().map(|f| f.now.hours).unwrap_or_default();
    assert!((190.0..194.0).contains(&span), "the lapse spans {span} h");
    assert!(lapse.iter().any(|f| f.now.sun.shadows), "the sun's shadows");
    assert!(
        lapse.iter().any(|f| f.now.moon.shadows),
        "the moon's shadows"
    );

    let hold = trace.phase("hold");
    assert!(hold.iter().all(|f| f.now.held));
    assert!(
        hold.iter().all(|f| f.now.hours == hold[0].now.hours),
        "a held clock stands still"
    );

    let release = trace.phase("release");
    let released = trace.landing("release");
    assert_eq!(released, hold[0].now.hours + 2.5, "it skips 2.5 h");
    let step = release[0].now.hours - released;
    assert!(
        (step - 1.0 / 3600.0).abs() < 1.0e-4,
        "then one frame's step, {step}"
    );
    assert!(release.iter().all(|f| !f.now.held));

    let landed = trace.landing("skip");
    assert!(
        (landed.rem_euclid(24.0) - 10.0).abs() < 1.0e-3,
        "the skip lands on 10:00, {landed}"
    );

    let midnight = trace.phase("midnight");
    let day = |hours: f32| (hours / 24.0).floor();
    assert!(
        day(midnight[midnight.len() - 1].now.hours) > day(trace.landing("midnight")),
        "the clock crosses a midnight"
    );

    let rain = trace.phase("rain");
    assert!(
        rain.iter()
            .any(|f| f.now.water.raining == 1.0 && f.now.water.puddles == 1.0),
        "the rain fills the hollows"
    );

    let after = trace.phase("after-rain");
    assert!(after[0].now.water.wetness > 0.0, "the ground starts wet");
    let dried = &after[after.len() - 1].now.water;
    assert_eq!((dried.wetness, dried.puddles), (0.0, 0.0), "and dries");

    let before_indoors = &after[after.len() - 1].now;
    let indoors = trace.phase("indoors");
    assert!(
        indoors
            .iter()
            .all(|f| f.now.ev100 == INDOORS.ev100 && f.now.fog == before_indoors.fog),
        "indoors the exposure is the set's and the fog colour stays"
    );
    let outdoors = trace.phase("outdoors");
    assert!(
        outdoors.iter().all(|f| f.now.ev100 != INDOORS.ev100),
        "outdoors the sky's light takes the exposure again"
    );
}
