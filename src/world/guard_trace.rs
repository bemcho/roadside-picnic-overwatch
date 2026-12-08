//! A golden trace of the guards' beats, recorded on today's code before the
//! `gt_npc` swap and compared after it.
//!
//! [`trace`] spawns the real guards through [`spawn_guards`] and runs
//! [`patrol_guards`] for a minute of the game's 1/60 s frames. Guards are
//! numbered by where they stood at frame 0, sorted by (x, z); a row says where
//! one stands at the end of a frame and whether it moved more than a
//! micrometre in it. Rows are kept every tenth frame and on every frame where
//! a guard starts or stops walking, which is what the beat's rests are made of.
//!
//! The controller records the fixture with
//! `pwq test --ignored --nocapture record_guard_trace` and compares it with
//! `pwq test guard_trace_matches_the_fixture`; see the report for the exact
//! commands. Only [`guard_app`] and [`compare`] change when Task 5 puts the
//! guards on `gt_npc`.

use std::time::Duration;

use bevy::asset::AssetPlugin;
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::world_serialization::WorldAsset;

use super::Terrain;
use super::guards::{Guard, patrol_guards, spawn_guards};

/// The frames the trace runs: a minute at the game's 1/60 s.
const FRAMES: usize = 3600;
/// The frame the guards patrol at, the game's 1/60 s.
const FRAME: Duration = Duration::from_nanos(16_666_667);
/// A step shorter than this is standing still, in metres.
const MOVED: f32 = 1e-6;
/// Every this many frames every guard gets a row.
const SAMPLE: usize = 10;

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
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        // The guards' rigs are loaded, never watched: the trace reads their
        // transforms, not their models.
        .init_asset::<WorldAsset>()
        .insert_resource(Terrain::new())
        .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME))
        .add_systems(Update, patrol_guards);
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

/// Compares a replayed row with the recording; today's code against its own
/// recording is exact, so Task 4's baseline asks for equality.
fn compare(golden: &Row, replayed: &Row) -> Result<(), String> {
    if golden.frame != replayed.frame || golden.guard != replayed.guard {
        return Err(format!(
            "frame {} guard {} where the recording has frame {} guard {}",
            replayed.frame, replayed.guard, golden.frame, golden.guard
        ));
    }
    if golden.at != replayed.at {
        return Err(format!(
            "frame {} guard {}: at {:?} where the recording has {:?}",
            replayed.frame, replayed.guard, replayed.at, golden.at
        ));
    }
    if golden.moved != replayed.moved {
        return Err(format!(
            "frame {} guard {}: moved {} where the recording has {}",
            replayed.frame, replayed.guard, replayed.moved, golden.moved
        ));
    }
    Ok(())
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
    assert_eq!(
        recorded.len(),
        replayed.len(),
        "rows replayed against the recording at {path}"
    );
    for (golden, replayed) in recorded.iter().zip(&replayed) {
        if let Err(difference) = compare(golden, replayed) {
            panic!("guard trace differs from {path}: {difference}");
        }
    }
}
