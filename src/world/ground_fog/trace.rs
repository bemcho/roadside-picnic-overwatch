//! Golden trace of the ground fog's law and feed, the plants' wind buffer and
//! the indoor clearing, recorded on today's code before the `gt_atmos` fog swap
//! and compared line for line after it.
//!
//! Three kinds of rows, all text:
//!
//! - `law`: the fog's pure rules over their inputs: `night_fog` every 0.05 h
//!   over a day (480), `tendency` for fog 0 to 1 by 0.2 at eleven hours (66),
//!   `cloud` cover from -0.5 to 1.5 by 0.05 (41) and the overview `fade` for
//!   camera heights 0 to 600 m by 10 (61). The fade is read from a run of the
//!   real feed with the camera at that height, since today it is inline in
//!   `update_ground_fog`;
//! - `look`: the 68 floats of `camera_fog()` (the 17 `vec4`s of the uniform in
//!   today's order, see [`adapter::LANES`]) and the falloff of
//!   `camera_distance_fog()`;
//! - `frame`: the real systems (`advance_clock`, `blow_wind`, `light_the_sky`,
//!   `update_ground_fog`, `update_distance_fog`, `bend_plants` and the camera's
//!   indoor observers) at the game's 1/60 s, with the game's gates (the sky and
//!   the fog while `InGamePhase::Running`, the plants' buffer in the whole of
//!   `AppState::InGame`), through [`PHASES`]: dawn on the humid first day, a
//!   clear noon, dusk and the night's gathering, the morning's lifting, rain, a
//!   scripted gust, a climb to the overview and back, dense vapor on and off,
//!   a pause, and the camera indoors and out. A frame row has the clock, the
//!   weather's `fog` and `cloud`, the wind, the 68 floats of the camera's
//!   `GroundFog`, the 8 of the plants' wind buffer and the distance fog's
//!   falloff. Kept: frame 0 (after the start, before any update), every tenth
//!   frame, and the first and last three frames of each phase.
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline before the gt_atmos fog swap" --nocapture --ignored record_fog_trace record_fog_shader_trace
//! grep -h '^TRACE fog ' <job log> | cut -d' ' -f3- > tests/fixtures/fog_trace.csv
//! ```
//!
//! and compares it with `pwq test fog_trace_matches_the_fixture
//! the_fog_script_reaches_what_it_scripts`. The comparison is of strings, exact
//! by design: one ulp anywhere fails it. Only the [`adapter`] module is ported.

use std::sync::OnceLock;
use std::time::Duration;

use bevy::prelude::*;

use super::super::indoors::Indoors;

/// Everything the `gt_atmos` swap rewrites: how the trace builds its app,
/// feeds it, acts on the world and reads today's state, in plain data.
mod adapter {
    use bevy::asset::AssetPlugin;
    use bevy::camera::Exposure;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::light::atmosphere::ScatteringMedium;
    use bevy::pbr::{DistanceFog, FogFalloff};
    use bevy::prelude::*;
    use bevy::render::storage::ShaderBuffer;
    use bevy::shader::Shader;
    use bevy::state::app::StatesPlugin;
    use bevy::time::TimeUpdateStrategy;
    use gt_atmos::{AtmosPlugin, AtmosSystems, SkyCamera, ViewGround, WindBend, WindBuffer};

    use crate::player::PlayerCamera;
    use crate::states::{AppState, InGamePhase};

    use super::super::super::sky::{self, FOG, atmos};
    use super::super::super::terrain::{BASE, Terrain};
    use super::super::super::{ViewFocus, Weather, Wind, WorldClock, indoors};
    use super::super::{
        GroundFog, VaporFog, camera_distance_fog, camera_fog, feed_zone_fog, fog_tendency,
        update_distance_fog,
    };
    use super::{FRAME, Falloff, Snapshot};

    /// The uniform's `vec4`s in the order the trace writes them (today's field
    /// order): each is four floats, the dense vapor's four sources one after
    /// another.
    pub(super) const LANES: [&str; 17] = [
        "field",
        "weather",
        "shape",
        "wind",
        "ambient",
        "clear_box",
        "clouds",
        "shroud",
        "harmont",
        "mist",
        "mist_shown",
        "mist_clear",
        "vapor0",
        "vapor1",
        "vapor2",
        "vapor3",
        "vapor_look",
    ];
    /// The first float of the lanes the script reads.
    pub(super) const WEATHER: usize = 4;
    pub(super) const SHAPE: usize = 8;
    pub(super) const WIND: usize = 12;
    pub(super) const CLOUDS: usize = 24;
    pub(super) const VAPOR_LOOK: usize = 64;
    /// How many floats the uniform has, and the plants' buffer.
    pub(super) const UNIFORM_FLOATS: usize = 68;
    pub(super) const BUFFER_FLOATS: usize = 8;

    /// The player's view: the camera and the point it looks at, and the ground
    /// height under that point.
    #[derive(Clone, Copy)]
    pub(super) struct View {
        camera: Entity,
        focus: Vec3,
    }

    /// A wind the script forces over what the game's own gusts blow: the
    /// velocity and the gust, the seconds staying the real ones.
    #[derive(Resource, Default)]
    struct ScriptedWind(Option<(Vec2, f32)>);

    /// Forces the scripted wind, if any, after the sky has blown the real one.
    fn script_wind(script: Res<ScriptedWind>, mut wind: ResMut<Wind>) {
        if let Some((velocity, gust)) = script.0 {
            wind.velocity = velocity;
            wind.gust = gust;
        }
    }

    /// The weather `hours` into the run, as the clock gives it.
    pub(super) fn weather_at(hours: f32) -> Weather {
        atmos().weather(&WorldClock::at(hours))
    }

    /// The fog tendency every night brings, whatever the weather.
    pub(super) const NIGHT_FOG: f32 = FOG.night;

    /// The fog tendency of the night at `hour`.
    pub(super) fn night(hour: f32) -> f32 {
        FOG.night_fog(hour)
    }

    /// How readily the ground fog gathers at `hour` in a weather of `fog`.
    pub(super) fn tendency(fog: f32, hour: f32) -> f32 {
        fog_tendency(
            &Weather {
                fog,
                ..Weather::default()
            },
            hour,
        )
    }

    /// The cloud cover for the weather's cloudiness.
    pub(super) fn cover(cloud: f32) -> f32 {
        FOG.cloud_cover(cloud)
    }

    /// An app with the game's clock, wind, sky, fog and plant-wind systems, in
    /// the game's order and behind the game's gates, and the camera's indoor
    /// observers.
    pub(super) fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<ScatteringMedium>()
            .init_asset::<Shader>()
            .init_asset::<ShaderBuffer>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<VaporFog>()
            .init_resource::<ViewGround>()
            .init_resource::<ScriptedWind>()
            .insert_resource(Terrain::new())
            .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME))
            .insert_state(AppState::InGame)
            .add_sub_state::<InGamePhase>()
            .add_plugins(AtmosPlugin {
                plant_wind: Some(WindBend::default()),
                ..AtmosPlugin::new(atmos())
            })
            .add_observer(indoors::go_indoors)
            .add_observer(indoors::go_outdoors)
            .configure_sets(
                Update,
                AtmosSystems::Sky.run_if(in_state(InGamePhase::Running)),
            )
            // The fog's feed, after the sky, while the game runs.
            .configure_sets(
                Update,
                AtmosSystems::Fog
                    .after(AtmosSystems::Sky)
                    .run_if(resource_exists::<WorldClock>)
                    .run_if(in_state(InGamePhase::Running)),
            )
            // Paused too: the plants' motion vectors settle with the wind.
            .configure_sets(
                Update,
                AtmosSystems::Bend.run_if(in_state(AppState::InGame)),
            )
            .add_systems(
                Update,
                sky::set_clock_rate
                    .before(AtmosSystems::Sky)
                    .run_if(in_state(InGamePhase::Running)),
            )
            // After the sky, paused too: a load while paused changes the wind.
            .add_systems(
                Update,
                script_wind
                    .after(AtmosSystems::Sky)
                    .before(AtmosSystems::Fog)
                    .before(AtmosSystems::Bend),
            )
            .add_systems(
                Update,
                (
                    feed_zone_fog.before(AtmosSystems::Fog),
                    gt_atmos::feed_ground_fog.in_set(AtmosSystems::Fog),
                    update_distance_fog,
                )
                    .after(AtmosSystems::Sky)
                    .run_if(in_state(InGamePhase::Running)),
            );
        app
    }

    /// Starts the clock and spawns the sky, as entering the game does, then the
    /// view's focus and its camera, and the plants' wind buffer.
    pub(super) fn start(world: &mut World) -> View {
        world
            .run_system_once(gt_atmos::start_clock)
            .expect("the clock starts");
        world
            .run_system_once(sky::spawn_sky)
            .expect("the sky spawns");
        // The crate makes the buffer in `Startup`, which has not run: frame 0 reads this one
        // (zeros), and the first update replaces it with the buffer the bend writes.
        world
            .run_system_once(gt_atmos::prepare_wind_buffer)
            .expect("the wind buffer is made");
        // The focus stands a little off the hangar, on the drawn ground.
        let at = Vec2::new(BASE.0 + 40.0, BASE.1 + 40.0);
        let ground = world.resource::<Terrain>().mesh_height_at(at);
        let focus = Vec3::new(at.x, ground, at.y);
        world.spawn((ViewFocus, Transform::from_translation(focus)));
        let camera = world
            .spawn((
                PlayerCamera,
                SkyCamera,
                Exposure { ev100: 13.0 },
                camera_distance_fog(),
                camera_fog(),
                Transform::from_translation(focus + Vec3::new(0.0, 2.0, 12.0)),
            ))
            .id();
        View { camera, focus }
    }

    /// The camera `height` m above the focus.
    pub(super) fn set_height(world: &mut World, view: View, height: f32) {
        let mut at = world
            .get_mut::<Transform>(view.camera)
            .expect("the camera's pose");
        at.translation = view.focus + Vec3::new(0.0, height, 12.0);
    }

    /// Forces the wind (or, with `None`, gives it back to the sky).
    pub(super) fn script(world: &mut World, wind: Option<(Vec2, f32)>) {
        world.resource_mut::<ScriptedWind>().0 = wind;
    }

    /// Sets the dense vapor's sources, (x, z, radius, strength) each.
    pub(super) fn set_sources(world: &mut World, sources: [Vec4; 4]) {
        world.resource_mut::<VaporFog>().sources = sources;
    }

    /// Four sources round the focus, or none.
    pub(super) fn sources_round(view: View, on: bool) -> [Vec4; 4] {
        let f = view.focus;
        if !on {
            return [Vec4::ZERO; 4];
        }
        [
            Vec4::new(f.x + 10.0, f.z, 6.0, 1.0),
            Vec4::new(f.x - 10.0, f.z + 5.0, 5.0, 0.6),
            Vec4::new(f.x, f.z - 12.0, 8.0, 1.0),
            Vec4::new(f.x + 4.0, f.z + 14.0, 4.0, 0.3),
        ]
    }

    /// Pauses or resumes the game.
    pub(super) fn pause(world: &mut World, paused: bool) {
        let phase = if paused {
            InGamePhase::Paused
        } else {
            InGamePhase::Running
        };
        world.resource_mut::<NextState<InGamePhase>>().set(phase);
    }

    /// Sets the clock to `hours`, as a load does.
    pub(super) fn set_clock(world: &mut World, hours: f32) {
        *world.resource_mut::<WorldClock>() = WorldClock::at(hours);
    }

    /// Puts the camera in an interior set.
    pub(super) fn go_in(world: &mut World, view: View, set: indoors::Indoors) {
        world.entity_mut(view.camera).insert(set);
    }

    /// Takes the camera out of it.
    pub(super) fn go_out(world: &mut World, view: View) {
        world.entity_mut(view.camera).remove::<indoors::Indoors>();
    }

    /// The uniform's floats, in [`LANES`] order (today's names): the crate's `settled` is
    /// `harmont`, its `sources` the vapor and `source_look` the vapor's look, and the game's
    /// four `extra` lanes the shroud and the mist's three.
    fn lanes_of(fog: &GroundFog) -> Vec<f32> {
        let GroundFog {
            field,
            weather,
            shape,
            wind,
            ambient,
            clear_box,
            clouds,
            settled,
            source_look,
            sources,
            extra: [shroud, mist, mist_shown, mist_clear],
        } = fog;
        [
            field, weather, shape, wind, ambient, clear_box, clouds, shroud, settled, mist,
            mist_shown, mist_clear,
        ]
        .into_iter()
        .chain(sources.iter())
        .chain([source_look])
        .flat_map(|lane| lane.to_array())
        .collect()
    }

    /// A distance fog's falloff in plain data.
    fn falloff_of(fog: &DistanceFog) -> Falloff {
        match fog.falloff {
            FogFalloff::ExponentialSquared { density } => Falloff {
                kind: "exp2",
                values: [density, 0.0],
            },
            FogFalloff::Linear { start, end } => Falloff {
                kind: "linear",
                values: [start, end],
            },
            _ => Falloff {
                kind: "other",
                values: [0.0, 0.0],
            },
        }
    }

    /// What a camera starts with: the uniform of `camera_fog()` and the falloff
    /// of `camera_distance_fog()`.
    pub(super) fn look() -> (Vec<f32>, Falloff) {
        (lanes_of(&camera_fog()), falloff_of(&camera_distance_fog()))
    }

    /// The overview fade for a camera each of `heights` m above the focus, read
    /// from the feed's own uniform (`weather.y`).
    pub(super) fn fades(heights: &[f32]) -> Vec<f32> {
        let mut app = app();
        let view = start(app.world_mut());
        // The first update has no time passed.
        app.update();
        heights
            .iter()
            .map(|&height| {
                set_height(app.world_mut(), view, height);
                app.update();
                let fog = app
                    .world()
                    .get::<GroundFog>(view.camera)
                    .expect("the camera's fog");
                lanes_of(fog)[WEATHER + 1]
            })
            .collect()
    }

    /// Everything a frame row says, read from the world.
    pub(super) fn snapshot(world: &World, view: View) -> Snapshot {
        let weather = *world.resource::<Weather>();
        let wind = *world.resource::<Wind>();
        let fog = world
            .get::<GroundFog>(view.camera)
            .expect("the camera's fog");
        let falloff = world
            .get::<DistanceFog>(view.camera)
            .expect("the camera's distance fog");
        let buffer = world
            .resource::<Assets<ShaderBuffer>>()
            .get(&world.resource::<WindBuffer>().0)
            .expect("the wind buffer stays");
        let buffer: Vec<f32> = buffer
            .cast_slice::<Vec4>()
            .expect("vec4s")
            .iter()
            .flat_map(|lane| lane.to_array())
            .collect();
        Snapshot {
            hours: world.resource::<WorldClock>().hours(),
            fog: weather.fog,
            cloud: weather.cloud,
            wind_velocity: [wind.velocity.x, wind.velocity.y],
            gust: wind.gust,
            seconds: wind.seconds,
            uniform: lanes_of(fog),
            buffer,
            falloff: falloff_of(falloff),
        }
    }
}

/// The frame the trace runs at, the game's 1/60 s.
const FRAME: Duration = Duration::from_nanos(16_666_667);
/// Every this many frames a frame row is kept.
const SAMPLE: usize = 10;
/// How many of a phase's first and last frames are kept.
const EDGE: usize = 3;
/// Days the weather is searched over for a clear and a rainy noon.
const DAYS: i32 = 400;
/// The indoor set's layer and exposure, as the Borscht's hall has.
const INDOORS: Indoors = Indoors {
    layer: 5,
    ev100: 7.0,
};

/// A distance fog's falloff, in plain data: its kind and its two numbers.
struct Falloff {
    kind: &'static str,
    values: [f32; 2],
}

/// The world at the end of one frame.
struct Snapshot {
    hours: f32,
    fog: f32,
    cloud: f32,
    wind_velocity: [f32; 2],
    gust: f32,
    seconds: f32,
    /// The camera's `GroundFog`, [`adapter::UNIFORM_FLOATS`] floats.
    uniform: Vec<f32>,
    /// The plants' wind buffer, [`adapter::BUFFER_FLOATS`] floats.
    buffer: Vec<f32>,
    falloff: Falloff,
}

/// One kept frame: the `k`-th of its phase.
struct Frame {
    number: usize,
    phase: &'static str,
    k: usize,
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

    fn falloff(self, falloff: &Falloff) -> Self {
        self.text(falloff.kind).nums(&falloff.values)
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
            .nums(&[now.hours, now.fog, now.cloud])
            .nums(&now.wind_velocity)
            .nums(&[now.gust, now.seconds])
            .nums(&now.uniform)
            .nums(&now.buffer)
            .falloff(&now.falloff)
            .done()
    }
}

/// The law's rows: the fog's pure rules over their inputs.
fn law_rows() -> Vec<String> {
    let nights = (0..480).map(|k| {
        let hour = k as f32 * 0.05;
        Line::new("law")
            .text("night_fog")
            .nums(&[hour, adapter::night(hour)])
            .done()
    });
    let tendencies = (0..=5).flat_map(|f| {
        [0.0, 3.0, 7.5, 8.0, 8.5, 9.5, 12.0, 19.0, 20.0, 21.0, 23.0].map(move |hour| {
            let fog = f as f32 * 0.2;
            Line::new("law")
                .text("tendency")
                .nums(&[fog, hour, adapter::tendency(fog, hour)])
                .done()
        })
    });
    let covers = (0..=40).map(|k| {
        let cloud = -0.5 + k as f32 * 0.05;
        Line::new("law")
            .text("cloud_cover")
            .nums(&[cloud, adapter::cover(cloud)])
            .done()
    });
    let heights: Vec<f32> = (0..=60).map(|k| k as f32 * 10.0).collect();
    let fades = adapter::fades(&heights)
        .into_iter()
        .zip(&heights)
        .map(|(fade, &height)| Line::new("law").text("fade").nums(&[height, fade]).done());
    nights
        .chain(tendencies)
        .chain(covers)
        .chain(fades)
        .collect()
}

/// The look row: what a camera starts with.
fn look_row() -> String {
    let (uniform, falloff) = adapter::look();
    Line::new("look").nums(&uniform).falloff(&falloff).done()
}

/// What a phase does to the world before its first frame.
#[derive(Clone, Copy)]
enum Begin {
    /// A load onto `hour` hours after midnight of the day whose noon is the
    /// clearest of the search.
    Clear(f32),
    /// A load onto `hour` of the first rainy day after a dry one.
    Rain(f32),
    Pause,
    Resume,
    Indoors,
    Outdoors,
}

/// What a phase does to the world before each of its frames.
#[derive(Clone, Copy)]
enum Each {
    Nothing,
    /// The wind is calm, then gusts hard, then veers.
    Gust,
    /// The camera climbs 1 m a frame from 2 m to 600 m above the focus, then
    /// back.
    Climb,
    /// Four dense sources, then none.
    Vapor,
    /// The wind changes half way through the pause (a load).
    Load,
}

/// A stretch of frames with things done at its start and before each frame,
/// T held or not.
struct Phase {
    name: &'static str,
    frames: usize,
    /// T is held: the clock runs fast.
    fast: bool,
    begin: &'static [Begin],
    each: Each,
}

const PHASES: [Phase; 12] = [
    Phase {
        name: "dawn",
        frames: 600,
        fast: false,
        begin: &[],
        each: Each::Nothing,
    },
    Phase {
        name: "noon",
        frames: 300,
        fast: false,
        begin: &[Begin::Clear(12.0)],
        each: Each::Nothing,
    },
    Phase {
        name: "dusk-lapse",
        frames: 270,
        fast: true,
        begin: &[Begin::Clear(19.0)],
        each: Each::Nothing,
    },
    Phase {
        name: "night",
        frames: 300,
        fast: false,
        begin: &[Begin::Clear(23.0)],
        each: Each::Nothing,
    },
    Phase {
        name: "lift",
        frames: 360,
        fast: true,
        begin: &[Begin::Clear(30.0)],
        each: Each::Nothing,
    },
    Phase {
        name: "rain",
        frames: 600,
        fast: false,
        begin: &[Begin::Rain(12.0)],
        each: Each::Nothing,
    },
    Phase {
        name: "gust",
        frames: 300,
        fast: false,
        begin: &[],
        each: Each::Gust,
    },
    Phase {
        name: "climb",
        frames: 1_197,
        fast: false,
        begin: &[],
        each: Each::Climb,
    },
    Phase {
        name: "vapor",
        frames: 240,
        fast: false,
        begin: &[],
        each: Each::Vapor,
    },
    Phase {
        name: "paused",
        frames: 120,
        fast: false,
        begin: &[Begin::Pause],
        each: Each::Load,
    },
    Phase {
        name: "indoors",
        frames: 60,
        fast: false,
        begin: &[Begin::Resume, Begin::Indoors],
        each: Each::Nothing,
    },
    Phase {
        name: "outdoors",
        frames: 60,
        fast: false,
        begin: &[Begin::Outdoors],
        each: Each::Nothing,
    },
];

/// The frames the gust's script changes the wind at.
const GUST_AT: usize = 100;
const VEER_AT: usize = 200;
/// The frame the vapor is let go at, in its phase.
const VAPOR_OFF_AT: usize = 120;
/// The frame the pause's load changes the wind at.
const LOAD_AT: usize = 60;
/// The highest the climb goes above the focus (m).
const CLIMB_TOP: f32 = 600.0;

/// The days the script loads onto.
struct Days {
    /// The day whose noon has the clearest sky.
    clear: i32,
    /// The first rainy day after a dry one.
    rain: i32,
}

impl Days {
    fn find() -> Self {
        let noon = |day: i32| adapter::weather_at(day as f32 * 24.0 + 12.0);
        let clearest = (1..DAYS)
            .filter(|&day| matches!(noon(day).sky, gt_atmos::Sky::Clear))
            .min_by(|&a, &b| noon(a).fog.total_cmp(&noon(b).fog))
            .expect("a clear day");
        let rains = |day: i32| matches!(noon(day).sky, gt_atmos::Sky::Rain);
        let rain = (1..DAYS)
            .find(|&day| rains(day) && !rains(day - 1))
            .expect("a rain day after a dry one");
        Days {
            clear: clearest,
            rain,
        }
    }
}

impl Begin {
    fn apply(self, world: &mut World, view: adapter::View, days: &Days) {
        match self {
            Begin::Clear(hour) => adapter::set_clock(world, days.clear as f32 * 24.0 + hour),
            Begin::Rain(hour) => adapter::set_clock(world, days.rain as f32 * 24.0 + hour),
            Begin::Pause => adapter::pause(world, true),
            Begin::Resume => adapter::pause(world, false),
            Begin::Indoors => adapter::go_in(world, view, INDOORS),
            Begin::Outdoors => adapter::go_out(world, view),
        }
    }
}

impl Each {
    /// The camera's height above the focus at frame `k` of the climb.
    fn climb_height(k: usize) -> f32 {
        let up = (CLIMB_TOP - 2.0) as usize;
        if k <= up {
            2.0 + k as f32
        } else {
            CLIMB_TOP - (k - up) as f32
        }
    }

    fn apply(self, world: &mut World, view: adapter::View, k: usize) {
        match self {
            Each::Nothing => {}
            Each::Gust => {
                let wind = match k {
                    ..GUST_AT => (Vec2::new(1.0, 0.2), 0.0),
                    ..VEER_AT => (Vec2::new(7.0, 1.0), 1.0),
                    _ => (Vec2::new(1.0, 7.0), 0.5),
                };
                adapter::script(world, Some(wind));
            }
            Each::Climb => adapter::set_height(world, view, Self::climb_height(k)),
            Each::Vapor => {
                if k == 0 || k == VAPOR_OFF_AT {
                    let sources = adapter::sources_round(view, k == 0);
                    adapter::set_sources(world, sources);
                }
            }
            Each::Load => {
                if k == LOAD_AT {
                    adapter::script(world, Some((Vec2::new(-4.0, 3.0), 0.8)));
                }
            }
        }
    }
}

/// Everything one scripted run wrote.
struct Trace {
    /// The law's rows, the look's and the frame rows, in the fixture's order.
    lines: Vec<String>,
    frames: Vec<Frame>,
}

impl Trace {
    fn phase(&self, name: &str) -> Vec<&Frame> {
        self.frames
            .iter()
            .filter(|frame| frame.phase == name)
            .collect()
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
    let days = Days::find();
    let mut app = adapter::app();
    let view = adapter::start(app.world_mut());
    let mut frames = vec![Frame {
        number: 0,
        phase: PHASES[0].name,
        k: 0,
        now: adapter::snapshot(app.world(), view),
    }];
    // The first update has no time passed: it is not a frame of the trace.
    app.update();
    let mut number = 0;
    for phase in &PHASES {
        hold_t(&mut app, phase.fast);
        adapter::script(app.world_mut(), None);
        for begin in phase.begin {
            begin.apply(app.world_mut(), view, &days);
        }
        for k in 0..phase.frames {
            phase.each.apply(app.world_mut(), view, k);
            app.update();
            number += 1;
            if is_kept(number, k, phase.frames) {
                frames.push(Frame {
                    number,
                    phase: phase.name,
                    k,
                    now: adapter::snapshot(app.world(), view),
                });
            }
        }
    }
    let lines = law_rows()
        .into_iter()
        .chain([look_row()])
        .chain(frames.iter().map(Frame::line))
        .collect();
    Trace { lines, frames }
}

/// The run every comparing test reads, made once.
fn trace() -> &'static Trace {
    static TRACE: OnceLock<Trace> = OnceLock::new();
    TRACE.get_or_init(run)
}

/// Prints the rows, each marked for the controller's `grep` and `cut`.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_fog_trace() {
    // The harness may have left its own words on the line.
    println!();
    for line in &run().lines {
        println!("TRACE fog {line}");
    }
}

/// Today's fog law, feed, wind buffer and indoor clearing against the
/// committed recording, line for line.
#[test]
fn fog_trace_matches_the_fixture() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fog_trace.csv");
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "no fog trace at {path} ({error}). Record it with:\n\
             pwq test --single \"golden baseline before the gt_atmos fog swap\" --nocapture \
             --ignored record_fog_trace"
        )
    });
    let recorded: Vec<&str> = text.lines().collect();
    let replayed = &trace().lines;
    for (line, (golden, new)) in recorded.iter().zip(replayed).enumerate() {
        assert_eq!(new, golden, "fog_trace.csv, line {}", line + 1);
    }
    assert_eq!(replayed.len(), recorded.len(), "the lines of fog_trace.csv");
}

/// Two runs of the script write the same rows.
#[test]
fn the_fog_trace_replays_the_same_twice() {
    assert_eq!(run().lines, trace().lines);
}

/// The script does what the plan says of it, so a fixture that matches means
/// something.
#[test]
fn the_fog_script_reaches_what_it_scripts() {
    use adapter::{BUFFER_FLOATS, CLOUDS, SHAPE, UNIFORM_FLOATS, VAPOR_LOOK, WEATHER, WIND};

    assert_eq!(adapter::LANES.len() * 4, UNIFORM_FLOATS);
    let trace = trace();
    let count = |kind: &str| trace.lines.iter().filter(|l| l.starts_with(kind)).count();
    assert_eq!(count("law,night_fog,"), 480);
    assert_eq!(count("law,tendency,"), 66);
    assert_eq!(count("law,cloud_cover,"), 41);
    assert_eq!(count("law,fade,"), 61);
    let look = trace
        .lines
        .iter()
        .find(|l| l.starts_with("look,"))
        .expect("the look row");
    // The kind, the 68 floats, the falloff's kind and its two numbers.
    assert_eq!(look.split(',').count(), 1 + UNIFORM_FLOATS + 3);
    assert!(
        trace
            .frames
            .iter()
            .all(|f| f.now.uniform.len() == UNIFORM_FLOATS && f.now.buffer.len() == BUFFER_FLOATS),
        "every frame's uniform and buffer have their floats"
    );

    // Dawn on the humid first day: the night's fog still lingers.
    let dawn = trace.phase("dawn");
    assert!(
        dawn.iter()
            .filter(|f| f.number > 0)
            .all(|f| f.now.uniform[WEATHER] >= super::FOG_OUT),
        "the dawn's fog is out"
    );

    // A clear noon has no night fog: the tendency is the weather's own.
    let noon = trace.phase("noon");
    assert!(
        noon.iter()
            .all(|f| f.now.uniform[WEATHER] == f.now.fog && f.now.fog < super::FOG_OUT),
        "a clear noon's fog is the weather's, and thin"
    );

    // The night holds at least the night's fog.
    let night = trace.phase("night");
    assert!(
        night
            .iter()
            .all(|f| f.now.uniform[WEATHER] == adapter::NIGHT_FOG.max(f.now.fog)),
        "the night's fog"
    );

    // The morning lifts it: by the end only the weather's own is left.
    let lift = trace.phase("lift");
    let (first, last) = (lift[0], lift[lift.len() - 1]);
    assert!(first.now.uniform[WEATHER] >= adapter::NIGHT_FOG);
    assert!(
        last.now.hours.rem_euclid(24.0) > 9.5,
        "the lapse reaches 10:00"
    );
    assert_eq!(last.now.uniform[WEATHER], last.now.fog);

    // The climb thins the fog to nothing at the overview and back.
    let climb = trace.phase("climb");
    let fade = |f: &Frame| f.now.uniform[WEATHER + 1];
    assert_eq!(fade(climb[0]), 1.0, "low, the fog is whole");
    assert!(
        climb.iter().any(|f| fade(f) == 0.0),
        "at the overview it is gone"
    );
    assert_eq!(fade(climb[climb.len() - 1]), 1.0, "and it returns");

    // The dense sources raise the march's ceiling while they stand.
    let vapor = trace.phase("vapor");
    assert!(
        vapor
            .iter()
            .filter(|f| f.k < VAPOR_OFF_AT)
            .all(|f| f.now.uniform[VAPOR_LOOK] == 7.0)
    );
    assert!(
        vapor
            .iter()
            .filter(|f| f.k >= VAPOR_OFF_AT)
            .all(|f| f.now.uniform[VAPOR_LOOK] == 0.0)
    );

    // A gust churns the banks up three times as fast as the calm.
    let gust = trace.phase("gust");
    // The churn the frames from `lo` to just before `hi` add, per frame.
    let churn_per_frame = |lo: usize, hi: usize| -> f32 {
        let rates: Vec<f32> = gust
            .windows(2)
            .filter(|w| w[0].k >= lo && w[1].k < hi)
            .map(|w| {
                (w[1].now.uniform[WIND + 2] - w[0].now.uniform[WIND + 2])
                    / (w[1].number - w[0].number) as f32
            })
            .collect();
        assert!(!rates.is_empty(), "frames kept from {lo} to {hi}");
        rates.iter().sum::<f32>() / rates.len() as f32
    };
    let ratio = churn_per_frame(GUST_AT, VEER_AT) / churn_per_frame(0, GUST_AT);
    assert!(
        (ratio - 3.0).abs() < 0.06,
        "gust churn is {ratio} times the calm's"
    );

    // Paused: the fog stands still, the plants' buffer follows the wind.
    let paused = trace.phase("paused");
    let before = vapor[vapor.len() - 1];
    assert_eq!(paused[0].now.uniform, before.now.uniform, "the fog holds");
    assert!(
        paused
            .iter()
            .all(|f| f.now.uniform == paused[0].now.uniform)
    );
    let (now, then) = paused[0].now.buffer.split_at(4);
    assert_eq!(now, then, "the plants' motion settles when the wind stops");
    let loaded = &paused[paused.len() - 1].now.buffer;
    assert_ne!(
        loaded[..4],
        paused[0].now.buffer[..4],
        "the load bends them"
    );

    // Indoors the fog and the clouds are cleared; outdoors they come back.
    let indoors = trace.phase("indoors");
    assert!(
        indoors.iter().all(|f| f.now.uniform[SHAPE + 2] == 0.0
            && f.now.uniform[SHAPE + 3] == 0.0
            && f.now.uniform[CLOUDS..CLOUDS + 4] == [0.0; 4]),
        "indoors the fog and the clouds are cleared"
    );
    let outdoors = trace.phase("outdoors");
    assert!(
        outdoors
            .iter()
            .all(|f| f.now.uniform[SHAPE + 2] > 0.0 && f.now.uniform[CLOUDS] > 0.0),
        "outdoors they are given back"
    );
}
