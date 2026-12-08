//! A golden trace of Arthur on Red's trail, recorded on today's code before the
//! `gt_npc` swap and compared after it.
//!
//! [`trace`] runs the chapter's real systems — `add_arthur`'s orders, hold and
//! pace around `gt_npc`'s steering, and `move_arthur` — with a script that
//! walks Red through every gait, orders Arthur to
//! wait and follow again, comes back to cut the trail, orders him down, and
//! finally walks him to the Ridge's first panic beat and shouts the bolt down
//! inside the heed window. One [`Row`] a frame: Arthur's place and gait.
//!
//! Red's move is the script system after `move_arthur`, in `PlayerMotion`:
//! each frame records where Red stood the frame before, which is where the
//! crate reads his `GlobalTransform` and mark (`NpcSystems` runs before
//! `PlayerMotion`).
//!
//! The controller recorded the fixture on the old code with
//! `pwq test --ignored --nocapture record_arthur_trace` and compares it with
//! `pwq test arthur_trace_matches_the_fixture`; see the report for the exact
//! commands. The comparison allows what the design allows the `gt_npc` swap:
//! Arthur within a centimetre every frame, and the still gait on the frames
//! where the old Arthur's step was under a millimetre (the crate sums the
//! trail's length as it goes, so the two part at the caught-up boundary).

use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;

use gt_npc::{Body, Npc, TrailMark};

use super::arthur::{Arthur, add_arthur, move_arthur, pace};
use super::{Leg, Walk};
use crate::player::{Gait, Locomotion, Player, PlayerMotion, Stride};
use crate::states::{AppState, Expedition};
use crate::world::{TOWNSFOLK_BODY, Terrain};
use crate::zone::chapter_four::PANIC_BEATS;

/// The frame the script runs at, the game's 1/60 s.
const FRAME: Duration = Duration::from_nanos(16_666_667);
/// How far short of the first panic beat Red starts, in metres.
const LEAD_IN: f32 = 45.0;
/// A guard on the script's length: a beat that cannot end fails loudly here
/// rather than filling the fixture.
const MAX_FRAMES: usize = 12_000;

/// Arthur at the end of one frame.
struct Row {
    frame: usize,
    /// Arthur's place on the ground.
    at: Vec2,
    gait: Gait,
}

/// The fixture's first line.
const HEADER: &str = "frame,x,z,gait";

impl Row {
    /// The row as its CSV line; floats with `{}`, which round-trips.
    fn csv(&self) -> String {
        [
            self.frame.to_string(),
            self.at.x.to_string(),
            self.at.y.to_string(),
            format!("{:?}", self.gait),
        ]
        .join(",")
    }

    /// The row a CSV line names, or `None` for a malformed one.
    fn from_csv(line: &str) -> Option<Row> {
        let cells: Vec<&str> = line.split(',').collect();
        if cells.len() != 4 {
            return None;
        }
        Some(Row {
            frame: cells[0].parse().ok()?,
            at: Vec2::new(cells[1].parse().ok()?, cells[2].parse().ok()?),
            gait: match cells[3] {
                "Idle" => Gait::Idle,
                "Walk" => Gait::Walk,
                "Run" => Gait::Run,
                "CrouchIdle" => Gait::CrouchIdle,
                "CrouchWalk" => Gait::CrouchWalk,
                "Jump" => Gait::Jump,
                "Crawl" => Gait::Crawl,
                "Prone" => Gait::Prone,
                "Climb" => Gait::Climb,
                _ => return None,
            },
        })
    }
}

/// When a beat ends early.
#[derive(Clone, Copy, Debug)]
enum Until {
    /// When its frames run out.
    Frames,
    /// Once Red stands within this many metres of Arthur.
    NearArthur(f32),
    /// Once Arthur bolts.
    Bolted,
}

/// One beat of Red's way along his line.
#[derive(Clone, Copy, Debug)]
struct Beat {
    /// What the beat does, for the recording's step list.
    name: &'static str,
    /// Red's gait on every frame of the beat.
    gait: Gait,
    /// Metres a second along his line; negative walks back toward Arthur.
    speed: f32,
    /// How many frames the beat lasts.
    frames: usize,
    /// A key tapped on the beat's first frame.
    tap: Option<KeyCode>,
    /// The condition that ends the beat early.
    until: Until,
}

impl Beat {
    fn new(name: &'static str, gait: Gait, speed: f32, frames: usize) -> Self {
        Self {
            name,
            gait,
            speed,
            frames,
            tap: None,
            until: Until::Frames,
        }
    }

    fn tap(mut self, key: KeyCode) -> Self {
        self.tap = Some(key);
        self
    }

    fn until(mut self, until: Until) -> Self {
        self.until = until;
        self
    }
}

/// The frames of `seconds` at the game's 1/60 s.
fn seconds(seconds: f32) -> usize {
    (seconds * 60.0).round() as usize
}

/// The script, advanced one frame by [`run_script`].
#[derive(Resource)]
struct Script {
    beats: Vec<Beat>,
    /// The beat under way.
    at: usize,
    /// The frames the beat has left.
    left: usize,
    /// The direction of Red's line.
    direction: Vec2,
    /// The keys tapped last frame, let go at the start of this one.
    tapped: Vec<KeyCode>,
    /// The frames run so far.
    frame: usize,
    /// Where each beat began, for the recording's step list.
    starts: Vec<(usize, &'static str)>,
    /// Whether the last beat has run: the trace stops here.
    done: bool,
}

/// Red's start and the direction he walks: on the line through the first panic
/// beat across its run to the hazard, so the beat lies on his way and the
/// hazard to one side.
fn red_line() -> (Vec2, Vec2) {
    let beat = PANIC_BEATS[0];
    let run = (beat.at - beat.toward).normalize();
    let direction = Vec2::new(-run.y, run.x);
    (beat.at - direction * LEAD_IN, direction)
}

/// The script's beats: Red's gaits, Arthur's orders, the cut and the bolt.
fn script() -> Script {
    let beats = vec![
        // 1. Red's gaits along his line.
        Beat::new("walk", Gait::Walk, 1.6, seconds(8.0)),
        Beat::new("run", Gait::Run, 4.5, seconds(3.0)),
        Beat::new("crawl", Gait::Crawl, 0.5, seconds(4.0)),
        Beat::new("prone", Gait::Prone, 0.0, seconds(2.0)),
        Beat::new("idle", Gait::Idle, 0.0, seconds(2.0)),
        // 2. Z holds Arthur where he stands; Red walks on, comes back within
        // 1.5 m of him (which cuts the trail), and Z follows again.
        Beat::new("wait", Gait::Idle, 0.0, 1).tap(KeyCode::KeyZ),
        Beat::new("on while waiting", Gait::Walk, 1.6, seconds(5.0)),
        Beat::new("back to cut", Gait::Walk, -1.6, seconds(60.0)).until(Until::NearArthur(1.5)),
        Beat::new("follow", Gait::Idle, 0.0, 1).tap(KeyCode::KeyZ),
        Beat::new("on again", Gait::Walk, 1.6, seconds(6.0)),
        // 3. X lays him down for four seconds; Red walks on regardless.
        Beat::new("down", Gait::Idle, 0.0, 1).tap(KeyCode::KeyX),
        Beat::new("on while down", Gait::Walk, 1.6, seconds(6.0)),
        // 4. On to the first panic beat, where Arthur bolts; a "Down!" 30
        // frames in is inside the heed window, so it stops him short.
        Beat::new("to the beat", Gait::Walk, 1.6, seconds(60.0)).until(Until::Bolted),
        Beat::new("shout down", Gait::Idle, 0.0, 30).tap(KeyCode::KeyX),
        Beat::new("on past the beat", Gait::Walk, 1.6, seconds(8.0)),
    ];
    let (_, direction) = red_line();
    let left = beats[0].frames;
    let starts = vec![(0, beats[0].name)];
    Script {
        beats,
        at: 0,
        left,
        direction,
        tapped: Vec::new(),
        frame: 0,
        starts,
        done: false,
    }
}

/// An app with the chapter's systems and the ground they walk.
fn arthur_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        // The crate reads each guard's `GlobalTransform`, which only a
        // transform plugin propagates from where the motor moved it.
        bevy::transform::TransformPlugin,
        gt_npc::NpcPlugin::new(),
    ))
    .init_resource::<ButtonInput<KeyCode>>()
    .insert_resource(Walk {
        leg: Leg::Ridge,
        ..Walk::starting()
    })
    .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME))
    .insert_state(AppState::InGame)
    .add_sub_state::<Expedition>()
    .insert_resource(script())
    .add_systems(Update, run_script.after(move_arthur).in_set(PlayerMotion));
    add_arthur(&mut app);

    let terrain = Terrain::new();
    let (start, _) = red_line();
    let spot = start.extend(terrain.mesh_height_at(start)).xzy();
    app.insert_resource(terrain);
    // Red and Arthur start together at the line's beginning. Red's mark is
    // what `mark_red_trail` writes and the crate records with each point.
    let pose = Transform::from_translation(spot);
    app.world_mut().spawn((
        Player::default(),
        TrailMark::default(),
        pose,
        GlobalTransform::from(pose),
    ));
    app.world_mut().spawn((
        Arthur::new(),
        Stride::default(),
        Npc {
            stuck_s: f32::MAX,
            ..Npc::new(pace(Gait::Walk), pace(Gait::Walk))
        },
        Body {
            radius: TOWNSFOLK_BODY[0].radius,
            tags: 0,
        },
        pose,
        GlobalTransform::from(pose),
    ));
    // The walk is under way on the ridge before the first frame, so every
    // traced frame runs `order_arthur` (it stands aside otherwise).
    app.world_mut()
        .resource_mut::<NextState<Expedition>>()
        .set(Expedition::UnderWay);
    app.world_mut().run_schedule(StateTransition);
    app
}

/// The script's own system, after Arthur's: Red's place and gait for the next
/// frame, and the key taps.
fn run_script(
    mut script: ResMut<Script>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut stalkers: Query<(&mut Transform, &mut Locomotion), With<Player>>,
    arthurs: Query<(&Transform, &Arthur), Without<Player>>,
) {
    // The taps of the previous frame were read by this frame's systems (the
    // script runs after them); let them go now, as the input plugin does at a
    // frame's start.
    for key in script.tapped.drain(..) {
        keys.release(key);
    }
    keys.clear();
    if script.done {
        return;
    }
    let (Ok((mut pose, mut locomotion)), Ok((arthur_pose, arthur))) =
        (stalkers.single_mut(), arthurs.single())
    else {
        return;
    };
    let beat = script.beats[script.at];
    let from = pose.translation.xz();
    let next = from + script.direction * beat.speed * time.delta_secs();
    pose.translation = next.extend(terrain.mesh_height_at(next)).xzy();
    locomotion.gait = beat.gait;
    if script.left == beat.frames
        && let Some(key) = beat.tap
    {
        keys.press(key);
        script.tapped.push(key);
    }
    let ended = match beat.until {
        Until::Frames => false,
        Until::NearArthur(reach) => next.distance(arthur_pose.translation.xz()) <= reach,
        Until::Bolted => arthur.panicking(),
    };
    let frame = script.frame;
    script.frame = frame + 1;
    script.left -= 1;
    if ended || script.left == 0 {
        script.at += 1;
        let next = script.beats.get(script.at).copied();
        if let Some(next) = next {
            script.left = next.frames;
            script.starts.push((frame + 1, next.name));
        } else {
            script.done = true;
        }
    }
}

/// The one Arthur an entity query finds.
fn arthur_entity(world: &mut World) -> Entity {
    let mut query = world.query_filtered::<Entity, With<Arthur>>();
    query.single(world).unwrap_or_else(|_| panic!("one Arthur"))
}

/// Arthur's row at the end of `frame`.
fn row(app: &App, arthur: Entity, frame: usize) -> Row {
    let world = app.world();
    let pose = world.get::<Transform>(arthur).expect("Arthur's pose");
    let stride = world.get::<Stride>(arthur).expect("Arthur's gait");
    Row {
        frame,
        at: pose.translation.xz(),
        gait: stride.0,
    }
}

/// Runs the script to its end and returns the rows and where each beat began.
fn recording() -> (Vec<Row>, Vec<(usize, &'static str)>) {
    let mut app = arthur_app();
    let under_way = app
        .world()
        .get_resource::<State<Expedition>>()
        .is_some_and(|state| *state.get() == Expedition::UnderWay);
    assert!(
        under_way,
        "the walk is under way before the first traced frame"
    );
    let arthur = arthur_entity(app.world_mut());
    let mut rows = Vec::new();
    for frame in 0.. {
        assert!(
            frame < MAX_FRAMES,
            "the script did not end within {MAX_FRAMES} frames"
        );
        app.update();
        rows.push(row(&app, arthur, frame));
        if app.world().resource::<Script>().done {
            break;
        }
    }
    let starts = app.world().resource::<Script>().starts.clone();
    (rows, starts)
}

/// The trace: one row a frame.
fn trace() -> Vec<Row> {
    recording().0
}

/// How near Arthur must stand to the recording, in metres.
const NEAR: f32 = 0.01;
/// A step shorter than this is standing still, in metres.
const STILL_STEP: f32 = 0.001;

/// Whether `gait` is one of the standing still poses.
fn still(gait: Gait) -> bool {
    matches!(gait, Gait::Idle | Gait::CrouchIdle | Gait::Prone)
}

/// Compares a replay with the recording, by the design's allowance for the
/// `gt_npc` swap: Arthur within [`NEAR`] every frame, and the same gait, with
/// one exception. Roadside could leave him a rounding error short of the gap,
/// showing a walking gait while his step was under [`STILL_STEP`]; the crate
/// counts that as caught up and he stands `Idle`. Only that way round: where
/// the old Arthur stood still in a still gait, the same gait must show. No
/// frame offset is allowed: the trace already records the frame before.
fn compare(golden: &[Row], replayed: &[Row]) -> Result<(), String> {
    if golden.len() != replayed.len() {
        return Err(format!(
            "{} frames where the recording has {}",
            replayed.len(),
            golden.len()
        ));
    }
    for (i, (before, after)) in golden.iter().zip(replayed).enumerate() {
        if before.frame != after.frame {
            return Err(format!(
                "frame {} where the recording has {}",
                after.frame, before.frame
            ));
        }
        let moved = before.at.distance(after.at);
        if moved > NEAR {
            return Err(format!(
                "frame {}: Arthur is at {:?} where the recording has {:?} ({moved} m)",
                after.frame, after.at, before.at
            ));
        }
        if before.gait != after.gait {
            let step = match i.checked_sub(1).map(|was| &golden[was]) {
                Some(previous) => previous.at.distance(before.at),
                None => 0.0,
            };
            let walked_on_the_spot =
                step < STILL_STEP && !still(before.gait) && after.gait == Gait::Idle;
            if !walked_on_the_spot {
                return Err(format!(
                    "frame {}: Arthur is {:?} where the recording has {:?}",
                    after.frame, after.gait, before.gait
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn only_a_walk_on_the_spot_may_become_idle() {
    let rows = |gait| {
        [0, 1].map(|frame| Row {
            frame,
            at: Vec2::ZERO,
            gait,
        })
    };
    assert!(compare(&rows(Gait::Walk), &rows(Gait::Idle)).is_ok());
    for (old, new) in [
        (Gait::Prone, Gait::Crawl),
        (Gait::Prone, Gait::Walk),
        (Gait::Prone, Gait::Idle),
        (Gait::Idle, Gait::Walk),
        (Gait::Walk, Gait::Prone),
    ] {
        assert!(compare(&rows(old), &rows(new)).is_err(), "{old:?} {new:?}");
    }
}

/// Prints the fixture: the header and every row, each on a `TRACE arthur` line
/// for the controller's `grep` and `cut`, then where each beat began.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_arthur_trace() {
    let (rows, starts) = recording();
    println!("TRACE arthur {HEADER}");
    for row in &rows {
        println!("TRACE arthur {}", row.csv());
    }
    println!("TRACE arthur-frames {}", rows.len());
    for (first, name) in starts {
        println!("TRACE arthur-step {first} {name}");
    }
}

/// Today's Arthur against the committed recording: a second run of the same
/// code must match it, which is what makes the recording a baseline at all.
#[test]
fn arthur_trace_matches_the_fixture() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/arthur_trace.csv"
    );
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "no Arthur trace at {path} ({error}). Record it with:\n\
             pwq test --single \"golden baseline before the gt_npc swap\" --nocapture --ignored \
             record_arthur_trace\n\
             grep -h '^TRACE arthur ' <job log> | cut -d' ' -f3- > tests/fixtures/arthur_trace.csv"
        )
    });
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    assert_eq!(
        lines.next(),
        Some(HEADER),
        "the fixture's header line, at {path}"
    );
    let recorded: Vec<Row> = lines
        .map(|line| {
            Row::from_csv(line).unwrap_or_else(|| panic!("a malformed Arthur trace row: {line:?}"))
        })
        .collect();
    let replayed = trace();
    if let Err(difference) = compare(&recorded, &replayed) {
        panic!("Arthur trace differs from {path}: {difference}");
    }
}
