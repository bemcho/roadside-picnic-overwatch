//! A golden trace of the guards' beats, recorded on today's code before the
//! `gt_npc` swap and compared after it.
//!
//! [`trace`] spawns the real guards through [`spawn_guards`] and runs their
//! walking (`add_guards`: `gt_npc` steering their beats, the motor moving them)
//! for a minute of the game's 1/60 s frames. Guards are
//! numbered by where they stood at frame 0, sorted by (x, z); a row says where
//! one stands at the end of a frame and whether it moved more than a
//! micrometre in it. Rows are kept every tenth frame and on every frame where
//! a guard starts or stops walking, which is what the beat's rests are made of.
//!
//! The controller recorded the fixture on the old code with
//! `pwq test --ignored --nocapture record_guard_trace` and compares it with
//! `pwq test guard_trace_matches_the_fixture`; see the report for the exact
//! commands. The comparison allows what the design allows the `gt_npc` swap:
//! the crate takes a point the frame after a step lands on it, so each end
//! reached may add one standing frame, and the k-th stand may start and end up
//! to k frames later.

use std::time::Duration;

use bevy::asset::AssetPlugin;
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::world_serialization::WorldAsset;

use super::Terrain;
use super::guards::{Beat, Guard, add_guards, guards, spawn_guards};

/// The frames the trace runs: a minute at the game's 1/60 s.
const FRAMES: usize = 3600;
/// The frame the guards patrol at, the game's 1/60 s.
const FRAME: Duration = Duration::from_nanos(16_666_667);
/// A step shorter than this is standing still, in metres.
const MOVED: f32 = 1e-6;
/// Every this many frames every guard gets a row.
const SAMPLE: usize = 10;
/// How near a stand's spot the new code's stand must be, in metres.
const SPOT: f32 = 0.01;
/// How many frames longer or shorter a stand may be, the design's allowance.
const STAND_SLACK: usize = 2;

/// One guard at the end of one frame.
struct Row {
    frame: usize,
    /// The guard's number: its rank by frame-0 position, (x, z).
    guard: usize,
    at: Vec2,
    /// Whether it moved this frame.
    moved: bool,
}

/// The fixture's first line.
const HEADER: &str = "frame,guard,x,z,moved";

impl Row {
    /// The row as its CSV line; floats with `{}`, which round-trips.
    fn csv(&self) -> String {
        [
            self.frame.to_string(),
            self.guard.to_string(),
            self.at.x.to_string(),
            self.at.y.to_string(),
            self.moved.to_string(),
        ]
        .join(",")
    }

    /// The row a CSV line names, or `None` for a malformed one.
    fn from_csv(line: &str) -> Option<Row> {
        let cells: Vec<&str> = line.split(',').collect();
        if cells.len() != 5 {
            return None;
        }
        Some(Row {
            frame: cells[0].parse().ok()?,
            guard: cells[1].parse().ok()?,
            at: Vec2::new(cells[2].parse().ok()?, cells[3].parse().ok()?),
            moved: cells[4].parse().ok()?,
        })
    }
}

/// An app with the real guard systems and the ground they pace.
fn guard_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        // `gt_npc` reads each guard's `GlobalTransform`, which only a
        // transform plugin propagates from where the motor moved it.
        TransformPlugin,
    ))
    // The guards' rigs are loaded, never watched: the trace reads their
    // transforms, not their models.
    .init_asset::<WorldAsset>()
    .insert_resource(Terrain::new())
    .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
    add_guards(&mut app);
    app.world_mut()
        .run_system_once(spawn_guards)
        .expect("the guards spawn");
    app
}

/// The guards' entities, numbered by where they stand: by (x, z).
fn guards_by_position(world: &mut World) -> Vec<Entity> {
    let mut query = world.query_filtered::<Entity, With<Guard>>();
    let entities: Vec<Entity> = query.iter(world).collect();
    let mut ranked: Vec<(Vec2, Entity)> = entities
        .iter()
        .map(|&entity| {
            let pose = world.get::<Transform>(entity).expect("a guard's pose");
            (pose.translation.xz(), entity)
        })
        .collect();
    ranked.sort_by(|(a, _), (b, _)| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    ranked.into_iter().map(|(_, entity)| entity).collect()
}

/// Where every guard in `order` stands, in order.
fn positions(app: &App, order: &[Entity]) -> Vec<Vec2> {
    let world = app.world();
    order
        .iter()
        .map(|&entity| {
            world
                .get::<Transform>(entity)
                .expect("a guard's pose")
                .translation
                .xz()
        })
        .collect()
}

/// The trace: rows for every tenth frame and every frame a guard starts or
/// stops walking.
fn trace() -> Vec<Row> {
    let mut app = guard_app();
    let order = guards_by_position(app.world_mut());
    let mut rows = Vec::new();
    let mut before_moved = vec![false; order.len()];
    for frame in 0..FRAMES {
        let before = positions(&app, &order);
        app.update();
        let after = positions(&app, &order);
        let moved: Vec<bool> = before
            .iter()
            .zip(&after)
            .map(|(was, is)| was.distance(*is) > MOVED)
            .collect();
        for (guard, (&at, &moved)) in after.iter().zip(&moved).enumerate() {
            if frame % SAMPLE == 0 || moved != before_moved[guard] {
                rows.push(Row {
                    frame,
                    guard,
                    at,
                    moved,
                });
            }
        }
        before_moved = moved;
    }
    rows
}

/// One stretch of frames in which a guard stood: the first and last of them,
/// and where it stood.
#[derive(Clone, Copy, Debug)]
struct Stand {
    start: usize,
    end: usize,
    at: Vec2,
}

impl Stand {
    /// How many frames it lasted, at the trace's frame rate.
    fn frames(&self) -> usize {
        self.end - self.start
    }
}

/// The stretches of frames one guard stood through, in order, from rows kept
/// every tenth frame and on every frame its walking changes. A run's first
/// frame is kept, and so is the first step after it, which puts its last frame
/// just before. One still open when the window ends is cut and not compared.
fn stands(rows: &[Row], guard: usize) -> Vec<Stand> {
    let mut stands = Vec::new();
    let mut standing: Option<(usize, Vec2)> = None;
    for row in rows.iter().filter(|row| row.guard == guard) {
        if row.moved {
            if let Some((start, at)) = standing.take() {
                let end = row.frame - 1;
                stands.push(Stand { start, end, at });
            }
        } else {
            let start = standing.map_or(row.frame, |(start, _)| start);
            standing = Some((start, row.at));
        }
    }
    stands
}

/// How far `at` lies from the line through `ends`, in metres.
fn off_beat(ends: [Vec2; 2], at: Vec2) -> f32 {
    let [a, b] = ends;
    let along = b - a;
    let length = along.length_squared();
    if length == 0.0 {
        return at.distance(a);
    }
    let t = ((at - a).dot(along) / length).clamp(0.0, 1.0);
    at.distance(a + along * t)
}

/// Compares a replay with the recording, by the design's allowance for the
/// `gt_npc` swap ("Proof of equality"): the same number of stands, in order;
/// one stand's spot within [`SPOT`]; its length within [`STAND_SLACK`] frames;
/// the k-th stand's first and last frame within k frames (k counts the beat
/// ends reached before it); and every frame's spot within [`SPOT`] of the
/// guard's beat. The crate takes a point the frame after a step lands on it and
/// rests a frame longer, which is exactly this allowance.
fn compare(beats: &[Beat], golden: &[Row], replayed: &[Row]) -> Result<(), String> {
    for (guard, beat) in beats.iter().enumerate() {
        let old = stands(golden, guard);
        let new = stands(replayed, guard);
        if old.len() != new.len() {
            return Err(format!(
                "guard {guard}: {} stands where the recording has {}",
                new.len(),
                old.len()
            ));
        }
        for (k, (before, after)) in old.iter().zip(&new).enumerate() {
            let spot = before.at.distance(after.at);
            if spot > SPOT {
                return Err(format!(
                    "guard {guard} stand {k}: it stands at {:?} where the recording has {:?} ({spot} m)",
                    after.at, before.at
                ));
            }
            if before.frames().abs_diff(after.frames()) > STAND_SLACK {
                return Err(format!(
                    "guard {guard} stand {k}: {} frames where the recording has {}",
                    after.frames(),
                    before.frames()
                ));
            }
            let late = after
                .start
                .abs_diff(before.start)
                .max(after.end.abs_diff(before.end));
            if late > k {
                return Err(format!(
                    "guard {guard} stand {k}: frames {}..{} where the recording has {}..{}",
                    after.start, after.end, before.start, before.end
                ));
            }
        }
        for row in replayed.iter().filter(|row| row.guard == guard) {
            let off = off_beat(beat.ends, row.at);
            if off > SPOT {
                return Err(format!(
                    "guard {guard} at frame {}: {:?} is {off} m off its beat from {:?} to {:?}",
                    row.frame, row.at, beat.ends[0], beat.ends[1]
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn a_stand_ends_the_frame_before_the_first_step() {
    let row = |frame, moved| Row {
        frame,
        guard: 0,
        at: Vec2::ZERO,
        moved,
    };
    // Stood to frame 375, walked from 376, stood again to the window's end.
    let rows = [
        row(0, false),
        row(370, false),
        row(376, true),
        row(677, false),
        row(3590, false),
    ];
    let found: Vec<_> = stands(&rows, 0)
        .iter()
        .map(|stand| (stand.start, stand.end))
        .collect();
    assert_eq!(found, [(0, 375)]);
}

/// Prints the fixture: the header and every row, each on a `TRACE guard` line
/// for the controller's `grep` and `cut`.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_guard_trace() {
    let rows = trace();
    println!("TRACE guard {HEADER}");
    for row in &rows {
        println!("TRACE guard {}", row.csv());
    }
    println!("TRACE guard-rows {}", rows.len());
}

/// Today's guards against the committed recording: a second run of the same
/// code must match it, which is what makes the recording a baseline at all.
#[test]
fn guard_trace_matches_the_fixture() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/guard_trace.csv"
    );
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "no guard trace at {path} ({error}). Record it with:\n\
             pwq test --single \"golden baseline before the gt_npc swap\" --nocapture --ignored \
             record_guard_trace\n\
             grep -h '^TRACE guard ' <job log> | cut -d' ' -f3- > tests/fixtures/guard_trace.csv"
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
            Row::from_csv(line).unwrap_or_else(|| panic!("a malformed guard trace row: {line:?}"))
        })
        .collect();
    let replayed = trace();
    // The guards' beats, numbered as the trace numbers them: by their first
    // end's (x, z), which is where each stood at frame 0.
    let mut beats: Vec<Beat> = guards().collect();
    beats.sort_by(|a, b| {
        a.ends[0]
            .x
            .total_cmp(&b.ends[0].x)
            .then(a.ends[0].y.total_cmp(&b.ends[0].y))
    });
    if let Err(difference) = compare(&beats, &recorded, &replayed) {
        panic!("guard trace differs from {path}: {difference}");
    }
}
