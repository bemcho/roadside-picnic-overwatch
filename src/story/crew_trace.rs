//! A golden trace of Kirill on foot, recorded on today's code before the
//! `gt_npc` swap and compared after it.
//!
//! [`trace`] runs the crew's real walk (`walk_systems`) at the game's 1/60 s
//! with a script for Red: in the Briefing Kirill stands; in the Garage Red
//! walks east at 3 m/s (Kirill closes in), stops (Kirill stands off), then
//! walks back into him (Kirill backs off); in Lifting Red stands 1.5 m from the
//! full empty while Kirill walks his way round it, to the cobweb and across,
//! until he has arrived; in Carry Red walks 8 m at 1.6 m/s; then Done. A row
//! says where Kirill stands at the end of a frame, in which stage, in which
//! gait, and whether `Walker::arrived`. Rows are kept every [`SAMPLE`]th frame
//! and on every frame the stage, the gait or `arrived` changes.
//!
//! Red moves between frames, after the crew's systems of the frame before, so
//! old and new code alike read the pose the frame before left.
//!
//! The controller recorded the fixture on the old code with
//! `pwq test --single "golden baseline before the gt_npc step 3 swap" --nocapture --ignored record_crew_trace`
//! and compares it with `pwq test crew_trace_matches_the_fixture`. The
//! comparison allows what the design allows the swap: positions within
//! [`POSITION`], the sequence of gaits (and of `arrived` where the chapter
//! reads it: Lifting, and the stages where he stands for good) the same with
//! each change within [`SLACK`] frames, a stand shorter than that not counting
//! (the old walker stands one frame at each point of a route, the crate none).
//! Only `adapter` is ported by the swap.

use std::iter;
use std::path::Path;
use std::time::Duration;

use bevy::prelude::*;
use gt_playtest::golden::{parse_rows, print_recording, read_fixture};

use super::Stage;
use crate::player::{Gait, Player};
use crate::zone::garage;

/// The frame the walk runs at, the game's 1/60 s.
const FRAME: Duration = Duration::from_nanos(16_666_667);
/// Every this many frames Kirill gets a row.
const SAMPLE: usize = 6;
/// How near a sampled position must be, in metres.
const POSITION: f32 = 0.15;
/// How many frames later or earlier a gait may change.
const SLACK: usize = 2;
/// Frames Lifting runs on after Kirill has arrived, so the flip is recorded.
const AFTER_ARRIVING: usize = 60;
/// The fixture's first line.
const HEADER: &str = "frame,stage,x,z,gait,arrived";
const STAGES: [Stage; 5] = [
    Stage::Briefing,
    Stage::Garage,
    Stage::Lifting,
    Stage::Carry,
    Stage::Done,
];
const GAITS: [Gait; 2] = [Gait::Idle, Gait::Walk];

/// Everything the gt_npc swap rewrites: how the walk is run and read.
mod adapter {
    use bevy::prelude::*;
    use bevy::time::TimeUpdateStrategy;
    use gt_npc::NpcPlugin;

    use super::FRAME;
    use crate::player::{Gait, Stride};
    use crate::story::Chapter;
    use crate::story::crew::{Kirill, Walker, kirill_steering, steer_systems, walk_systems};
    use crate::world::Terrain;

    /// An app with the crew's real systems: the stage's walk given before
    /// `gt_npc` steers, and the step it steered after.
    pub(super) fn crew_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, NpcPlugin::new()))
            .insert_resource(Terrain::new())
            .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME))
            .init_resource::<Chapter>()
            .add_systems(Update, (steer_systems(), walk_systems()));
        app
    }

    /// Kirill on foot at `at`, with what the walk reads and no model.
    pub(super) fn spawn_kirill(app: &mut App, at: Vec2) -> Entity {
        let height = app.world().resource::<Terrain>().mesh_height_at(at);
        let pose = Transform::from_translation(at.extend(height).xzy());
        app.world_mut()
            .spawn((
                Kirill,
                Walker::default(),
                Stride::default(),
                pose,
                GlobalTransform::from(pose),
                kirill_steering(),
            ))
            .id()
    }

    /// The gait the anomalies judge him by.
    pub(super) fn gait(app: &App, kirill: Entity) -> Gait {
        app.world().get::<Stride>(kirill).expect("a stride").0
    }

    /// What the chapter's `kirill_ready` reads.
    pub(super) fn arrived(app: &App, kirill: Entity) -> bool {
        app.world()
            .get::<Walker>(kirill)
            .expect("a walker")
            .arrived()
    }
}

/// Kirill at the end of one frame.
struct Row {
    frame: usize,
    stage: Stage,
    at: Vec2,
    gait: Gait,
    arrived: bool,
}

impl Row {
    /// The row as its CSV line; floats with `{}`, which round-trips.
    fn csv(&self) -> String {
        [
            self.frame.to_string(),
            format!("{:?}", self.stage),
            self.at.x.to_string(),
            self.at.y.to_string(),
            format!("{:?}", self.gait),
            self.arrived.to_string(),
        ]
        .join(",")
    }

    /// The row a CSV line names, or `None` for a malformed one.
    fn from_csv(line: &str) -> Option<Row> {
        let cells: Vec<&str> = line.split(',').collect();
        if cells.len() != 6 {
            return None;
        }
        Some(Row {
            frame: cells[0].parse().ok()?,
            stage: STAGES.into_iter().find(|s| format!("{s:?}") == cells[1])?,
            at: Vec2::new(cells[2].parse().ok()?, cells[3].parse().ok()?),
            gait: GAITS.into_iter().find(|g| format!("{g:?}") == cells[4])?,
            arrived: cells[5].parse().ok()?,
        })
    }

    /// What the swap must keep: the gait, and `arrived` where the game reads
    /// it. Only Lifting waits on it (`kirill_ready`); in the Garage and Carry
    /// it is the old walker's by-product of standing at his point.
    fn seen(&self) -> (Gait, Option<bool>) {
        let read = matches!(self.stage, Stage::Briefing | Stage::Lifting | Stage::Done);
        (self.gait, read.then_some(self.arrived))
    }
}

/// One stretch of the script: the stage and what Red does through it.
struct Phase {
    stage: Stage,
    /// Frames it lasts (at most, when `until_arrived`).
    frames: usize,
    /// Red's velocity, metres a second on the ground.
    red: Vec2,
    /// Where Red is put as it begins.
    red_at: Option<Vec2>,
    /// Runs on until Kirill has arrived, and [`AFTER_ARRIVING`] frames more.
    until_arrived: bool,
}

/// The seconds' frames at the game's 1/60 s.
fn seconds(seconds: f32) -> usize {
    (seconds * 60.0).round() as usize
}

/// Red's start, 28 m west of the full empty, and the script.
fn script(empty: Vec2) -> (Vec2, Vec<Phase>) {
    let phase = |stage, frames, red: Vec2| Phase {
        stage,
        frames,
        red,
        red_at: None,
        until_arrived: false,
    };
    let lifting = Phase {
        red_at: Some(empty + Vec2::X * 1.5),
        until_arrived: true,
        ..phase(Stage::Lifting, seconds(40.0), Vec2::ZERO)
    };
    let script = vec![
        phase(Stage::Briefing, seconds(1.0), Vec2::ZERO),
        phase(Stage::Garage, seconds(10.0), Vec2::new(3.0, 0.0)),
        phase(Stage::Garage, seconds(5.0), Vec2::ZERO),
        phase(Stage::Garage, seconds(4.0), Vec2::new(-1.5, 0.0)),
        lifting,
        phase(Stage::Carry, seconds(5.0), Vec2::new(1.6, 0.0)),
        phase(Stage::Done, seconds(2.0), Vec2::ZERO),
    ];
    (empty - Vec2::X * 28.0, script)
}

/// Where Red stood on every frame, and the rows.
struct Trace {
    rows: Vec<Row>,
    /// Red's place at the end of each frame's walk (what the next frame reads).
    red: Vec<Vec2>,
}

/// Puts Red at `at`: his transform and the global pose the crate reads.
fn put_red(app: &mut App, red: Entity, at: Vec2) {
    let height = app
        .world()
        .get::<Transform>(red)
        .map_or(0.0, |t| t.translation.y);
    let pose = Transform::from_translation(at.extend(height).xzy());
    app.world_mut()
        .entity_mut(red)
        .insert((pose, GlobalTransform::from(pose)));
}

/// The trace: rows every [`SAMPLE`]th frame and on every stage, gait or
/// `arrived` change.
fn trace() -> Trace {
    let mut app = adapter::crew_app();
    let empty = garage::full_empty().xz();
    let (start, phases) = script(empty);
    let height = app
        .world()
        .resource::<crate::world::Terrain>()
        .mesh_height_at(start);
    let pose = Transform::from_translation(start.extend(height).xzy());
    let red = app
        .world_mut()
        .spawn((Player::default(), pose, GlobalTransform::from(pose)))
        .id();
    let kirill = adapter::spawn_kirill(&mut app, start - Vec2::X * 3.0);
    let (mut rows, mut reds) = (Vec::new(), Vec::new());
    let mut before = None;
    let mut at = start;
    for phase in phases {
        app.world_mut().resource_mut::<super::Chapter>().stage = phase.stage;
        if let Some(to) = phase.red_at {
            at = to;
            put_red(&mut app, red, at);
        }
        let mut arrived_for = 0;
        for _ in 0..phase.frames {
            let frame = reds.len();
            app.update();
            let row = Row {
                frame,
                stage: phase.stage,
                at: app
                    .world()
                    .get::<Transform>(kirill)
                    .expect("a pose")
                    .translation
                    .xz(),
                gait: adapter::gait(&app, kirill),
                arrived: adapter::arrived(&app, kirill),
            };
            if frame % SAMPLE == 0 || before != Some((row.stage, row.gait, row.arrived)) {
                before = Some((row.stage, row.gait, row.arrived));
                rows.push(row);
            }
            // Red walks on after the crew's step, as the game's `PlayerMotion` does.
            at += phase.red / 60.0;
            put_red(&mut app, red, at);
            reds.push(at);
            arrived_for = if phase.until_arrived && adapter::arrived(&app, kirill) {
                arrived_for + 1
            } else {
                0
            };
            if arrived_for > AFTER_ARRIVING {
                break;
            }
        }
    }
    Trace { rows, red: reds }
}

/// Where each stretch of one stage, gait and (read) `arrived` began, dropping
/// those shorter than [`SLACK`] frames: the old walker stands one frame at each
/// point of a route, the crate none.
fn stretches(rows: &[Row], last: usize) -> Vec<(usize, Stage, (Gait, Option<bool>))> {
    let mut all: Vec<(usize, Stage, (Gait, Option<bool>))> = Vec::new();
    for row in rows {
        if all
            .last()
            .is_none_or(|&(_, stage, seen)| (stage, seen) != (row.stage, row.seen()))
        {
            all.push((row.frame, row.stage, row.seen()));
        }
    }
    let ends: Vec<usize> = all
        .iter()
        .skip(1)
        .map(|&(frame, ..)| frame)
        .chain([last + 1])
        .collect();
    let mut kept: Vec<(usize, Stage, (Gait, Option<bool>))> = Vec::new();
    for (&(start, stage, seen), end) in all.iter().zip(ends) {
        if end - start <= SLACK {
            continue;
        }
        if kept
            .last()
            .is_none_or(|&(_, was, now)| (was, now) != (stage, seen))
        {
            kept.push((start, stage, seen));
        }
    }
    kept
}

/// Compares a replay with the recording: the same stretches in order, each
/// beginning within [`SLACK`] frames, the same length within [`SLACK`] frames,
/// and every sampled position within [`POSITION`].
fn compare(golden: &[Row], replayed: &[Row]) -> Result<(), String> {
    let last = |rows: &[Row]| rows.last().map_or(0, |row| row.frame);
    let (old, new) = (
        stretches(golden, last(golden)),
        stretches(replayed, last(replayed)),
    );
    let names = |s: &[(usize, Stage, (Gait, Option<bool>))]| {
        s.iter()
            .map(|&(_, stage, seen)| (stage, seen))
            .collect::<Vec<_>>()
    };
    if names(&old) != names(&new) {
        return Err(format!(
            "stretches {:?} where the recording has {:?}",
            names(&new),
            names(&old)
        ));
    }
    for (&(was, stage, seen), &(is, ..)) in old.iter().zip(&new) {
        if was.abs_diff(is) > SLACK {
            return Err(format!(
                "{stage:?} {seen:?} from frame {is} where the recording has {was}"
            ));
        }
    }
    if last(golden).abs_diff(last(replayed)) > SLACK {
        return Err(format!(
            "{} frames where the recording has {}",
            last(replayed),
            last(golden)
        ));
    }
    let by_frame: std::collections::HashMap<usize, &Row> =
        replayed.iter().map(|row| (row.frame, row)).collect();
    for row in golden.iter().filter(|row| row.frame % SAMPLE == 0) {
        let Some(new) = by_frame.get(&row.frame) else {
            continue;
        };
        if new.at.distance(row.at) > POSITION {
            return Err(format!(
                "frame {}: at {:?} where the recording has {:?}",
                row.frame, new.at, row.at
            ));
        }
    }
    Ok(())
}

/// What today's code must show, on a recording and a replay alike: in the
/// Garage, Kirill 2 m from Red once he has caught up and walking back from Red
/// as he walks into him; `arrived` true while he stays in the Briefing and
/// Done, false as Lifting opens and flipping to true once, after at least 8 s.
fn check_the_story(trace: &Trace) {
    let rows = &trace.rows;
    let at = |frame: usize| {
        rows.iter()
            .find(|row| row.frame == frame)
            .expect("a sampled frame")
    };
    let stood = seconds(1.0) + seconds(10.0) + seconds(5.0);
    for frame in (stood - seconds(2.0)..stood).step_by(SAMPLE) {
        let apart = at(frame).at.distance(trace.red[frame]);
        assert!(
            (1.85..=2.15).contains(&apart),
            "Garage: {apart} m from Red at frame {frame}"
        );
    }
    let backed = stood..stood + seconds(4.0);
    assert!(
        rows.iter()
            .any(|r| backed.contains(&r.frame) && r.gait == Gait::Walk),
        "Garage: he never backed away as Red walked into him"
    );
    for row in rows
        .iter()
        .filter(|r| matches!(r.stage, Stage::Briefing | Stage::Done))
    {
        assert!(
            row.arrived,
            "{:?}: not arrived at frame {}",
            row.stage, row.frame
        );
    }
    let lifting: Vec<&Row> = rows.iter().filter(|r| r.stage == Stage::Lifting).collect();
    let (first, flips) = (
        lifting[0],
        lifting.windows(2).filter(|w| w[0].arrived != w[1].arrived),
    );
    assert!(!first.arrived, "Lifting opens with Kirill on his way");
    let flips: Vec<usize> = flips.map(|w| w[1].frame - first.frame).collect();
    assert!(
        matches!(flips[..], [after] if after >= seconds(8.0)),
        "Lifting: arrived flipped after {flips:?} frames, not once and not before 8 s"
    );
}

/// Prints the fixture: the header and every row, each on a `TRACE crew` line
/// for the controller's `grep` and `cut`; the story is checked after, so a
/// failing check still leaves the rows in the log.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_crew_trace() {
    let trace = trace();
    print_recording(
        "crew",
        iter::once(HEADER.to_string()).chain(trace.rows.iter().map(Row::csv)),
    );
    println!(
        "TRACE crew-rows {} frames {}",
        trace.rows.len(),
        trace.red.len()
    );
    check_the_story(&trace);
}

/// Today's Kirill against the committed recording: a second run of the same
/// code must match it, which is what makes the recording a baseline at all.
#[test]
fn crew_trace_matches_the_fixture() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/crew_trace.csv"
    ));
    let recorded = parse_rows(
        "crew_trace.csv",
        &read_fixture(
            path,
            "pwq test --single \"golden baseline before the gt_npc step 3 swap\" --nocapture \
             --ignored record_crew_trace\n\
             grep -h '^TRACE crew ' <job log> | cut -d' ' -f3- > tests/fixtures/crew_trace.csv",
        ),
        HEADER,
        Row::from_csv,
    );
    let replayed = trace();
    check_the_story(&replayed);
    if let Err(difference) = compare(&recorded, &replayed.rows) {
        panic!("crew trace differs from {}: {difference}", path.display());
    }
}
