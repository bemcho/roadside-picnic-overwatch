//! A golden trace of New Harmont's townsfolk, recorded on today's code before
//! the `gt_npc` swap and compared after it.
//!
//! [`trace`] spawns the real pedestrians (`spawn_pedestrians`, no models) and
//! runs their real walk (`walk_systems`) at the game's 1/60 s in three runs:
//! `free` (two minutes, nobody in the way), `blocked` (after ten seconds a
//! `Player` stands 1 m ahead of one walker for ten seconds, a bystander 1 m
//! behind another and a helicopter above the path of a third) and `traffic` (a
//! sedan near the ring street's crossing for the first minute). Walkers are
//! numbered by where they stood at frame 0, sorted by (x, z). A row says where
//! one stands at the end of a frame and what it is doing: `walk`, `wait` (held
//! up by a body or a crossing), `pause` (at a corner) or `inside` (the
//! Institute). Rows are kept every [`SAMPLE`]th frame and on every frame a
//! walker's state changes.
//!
//! The controller recorded the fixture on the old code with
//! `pwq test --single "golden baseline before the gt_npc step 3 swap" --nocapture --ignored record_townsfolk_trace`
//! and compares it with `pwq test townsfolk_trace_matches_the_fixture`. The
//! comparison allows what the design allows the swap: each walker's states in
//! the same order, every change within [`SLACK`] frames (the crate answers a
//! `PointReached` one step late, so a pause starts a frame later) and every
//! sampled position within [`POSITION`] (a step past the corner). Not pinned,
//! by design: a body *beside* the path (today's half-plane stops for it, the
//! crate's corridor does not). Only `adapter` is ported by the swap.

use std::collections::HashMap;
use std::iter;
use std::path::Path;
use std::time::Duration;

use bevy::prelude::*;
use gt_playtest::golden::{parse_rows, print_recording, read_fixture};

use super::{Pedestrian, Role};
use crate::player::Player;
use crate::world::{Describe, Place, Terrain};

/// The frame the walk runs at, the game's 1/60 s.
const FRAME: Duration = Duration::from_nanos(16_666_667);
/// Every this many frames every walker gets a row.
const SAMPLE: usize = 30;
/// How near a sampled position must be, in metres.
const POSITION: f32 = 0.05;
/// How many frames later or earlier a state may change.
const SLACK: usize = 2;
/// The frame the blockers appear in `blocked`, and the frame the `Player` goes.
const BLOCKED_AT: usize = 600;
const UNBLOCKED_AT: usize = 1200;
/// The frame the sedan goes in `traffic`.
const TRAFFIC_GONE: usize = 3600;
/// The fixture's first line.
const HEADER: &str = "run,frame,walker,x,z,state";
const STATES: [&str; 4] = ["walk", "wait", "pause", "inside"];

/// Everything the gt_npc swap rewrites: how the walk is run and read.
mod adapter {
    use bevy::ecs::system::RunSystemOnce;
    use bevy::prelude::*;
    use bevy::time::TimeUpdateStrategy;
    use gt_npc::{NpcPlugin, NpcState};

    use super::FRAME;
    use crate::world::Terrain;
    use crate::world::townsfolk::{
        Pedestrian, hold_systems, institute_route, spawn_pedestrians, walk_systems,
    };

    /// An app with the walkers' real systems (after the swap: `gt_npc`'s
    /// steering between the town's holds and its steps), no models.
    pub(super) fn walker_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, NpcPlugin::new()))
            .insert_resource(Terrain::new())
            .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME))
            .add_systems(Update, (hold_systems(), walk_systems()));
        // Bevy's first update passes no time and `gt_npc` takes no point on a
        // frame that passes none (the old walk took the door's on its first),
        // so that update goes before the walkers spawn.
        app.update();
        app
    }

    /// The 15 pedestrians' entities, in `WALKERS` order.
    pub(super) fn spawn(app: &mut App) -> Vec<Entity> {
        app.world_mut()
            .run_system_once(|mut commands: Commands, terrain: Res<Terrain>| {
                spawn_pedestrians(&mut commands, &terrain)
            })
            .expect("the pedestrians spawn")
    }

    /// `walk | wait | pause | inside`.
    pub(super) fn state(app: &App, walker: Entity) -> &'static str {
        let pedestrian = app.world().get::<Pedestrian>(walker).expect("a walker");
        let state = app.world().get::<NpcState>(walker).expect("a state");
        match state {
            // A pause stands from the frame its point is reached.
            _ if pedestrian.inside => "inside",
            _ if pedestrian.pausing => "pause",
            NpcState::Walking => "walk",
            NpcState::Waiting => "wait",
            NpcState::Resting if pedestrian.held => "wait",
            _ => "pause",
        }
    }

    /// The middle of the ring street's crossing: the scientists' route points 1
    /// and 2 averaged.
    pub(super) fn crossing_middle() -> Vec2 {
        let route = institute_route().route;
        let points = route.points();
        Vec2::from_array(points[1]).midpoint(Vec2::from_array(points[2]))
    }
}

/// One walker at the end of one frame.
struct Row {
    run: &'static str,
    frame: usize,
    /// The walker's number: its rank by frame-0 position, (x, z).
    walker: usize,
    at: Vec2,
    state: &'static str,
}

impl Row {
    /// The row as its CSV line; floats with `{}`, which round-trips.
    fn csv(&self) -> String {
        [
            self.run.to_string(),
            self.frame.to_string(),
            self.walker.to_string(),
            self.at.x.to_string(),
            self.at.y.to_string(),
            self.state.to_string(),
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
            run: RUNS.into_iter().find(|run| *run == cells[0])?,
            frame: cells[1].parse().ok()?,
            walker: cells[2].parse().ok()?,
            at: Vec2::new(cells[3].parse().ok()?, cells[4].parse().ok()?),
            state: STATES.into_iter().find(|state| *state == cells[5])?,
        })
    }
}

const RUNS: [&str; 3] = ["free", "blocked", "traffic"];

/// The walkers, numbered by where they stand: by (x, z).
fn ranked(app: &App, walkers: Vec<Entity>) -> Vec<Entity> {
    let mut ranked: Vec<(Vec2, Entity)> = walkers
        .into_iter()
        .map(|walker| {
            let pose = app.world().get::<Transform>(walker).expect("a pose");
            (pose.translation.xz(), walker)
        })
        .collect();
    ranked.sort_by(|(a, _), (b, _)| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    ranked.into_iter().map(|(_, walker)| walker).collect()
}

/// Runs `frames` frames of a fresh app, calling `script` before each, and keeps
/// the rows.
fn run(
    name: &'static str,
    frames: usize,
    mut script: impl FnMut(&mut App, &[Entity], usize),
) -> Vec<Row> {
    let mut app = adapter::walker_app();
    let spawned = adapter::spawn(&mut app);
    let walkers = ranked(&app, spawned);
    let mut rows = Vec::new();
    let mut before = vec![""; walkers.len()];
    for frame in 0..frames {
        script(&mut app, &walkers, frame);
        app.update();
        for (walker, &entity) in walkers.iter().enumerate() {
            let state = adapter::state(&app, entity);
            if frame % SAMPLE == 0 || state != before[walker] {
                let at = app.world().get::<Transform>(entity).expect("a pose");
                rows.push(Row {
                    run: name,
                    frame,
                    walker,
                    at: at.translation.xz(),
                    state,
                });
            }
            before[walker] = state;
        }
    }
    rows
}

/// A thing the walkers see: a `Describe` of `radius` at `at`.
fn spawn_described(app: &mut App, at: Vec3, radius: f32, place: Place) -> Entity {
    let describe = Describe {
        place,
        radius,
        height: 2.0,
    };
    app.world_mut()
        .spawn((
            describe,
            Transform::from_translation(at),
            GlobalTransform::from_translation(at),
        ))
        .id()
}

/// Whether the walker is a worker, who goes round a block, not a scientist.
fn works_a_block(app: &App, walker: Entity) -> bool {
    let pedestrian = app.world().get::<Pedestrian>(walker).expect("a walker");
    pedestrian.role != Role::Scientist
}

/// Where a walker stands and the way it faces on the ground.
fn stand(app: &App, walker: Entity) -> (Vec3, Vec3) {
    let pose = app.world().get::<Transform>(walker).expect("a pose");
    (pose.translation, pose.rotation * Vec3::Z)
}

/// The recording, and the three walkers `blocked` staged: the one with the
/// `Player` ahead, the one with a bystander behind and the one under a helicopter.
struct Trace {
    rows: Vec<Row>,
    staged: [usize; 3],
}

/// The trace: the three runs' rows.
fn trace() -> Trace {
    let mut rows = run("free", 7200, |_, _, _| {});
    let (mut staged, mut player) = ([0; 3], None);
    rows.extend(run("blocked", 2400, |app, walkers, frame| {
        if frame == BLOCKED_AT {
            // The first three walkers on a block's sidewalk that are walking.
            let walking: Vec<usize> = (0..walkers.len())
                .filter(|&i| adapter::state(app, walkers[i]) == "walk")
                .filter(|&i| works_a_block(app, walkers[i]))
                .take(3)
                .collect();
            let [first, second, third] = walking[..] else {
                panic!("three block walkers are walking at frame {BLOCKED_AT}: {walking:?}");
            };
            staged = [first, second, third];
            let [ahead, behind, under] = staged.map(|i| stand(app, walkers[i]));
            let stalker = Transform::from_translation(ahead.0 + ahead.1);
            player = Some(
                app.world_mut()
                    .spawn((Player::default(), GlobalTransform::from(stalker), stalker))
                    .id(),
            );
            spawn_described(app, behind.0 - behind.1, 0.5, Place::Guard);
            spawn_described(app, under.0 + under.1 + Vec3::Y * 20.0, 5.0, Place::Vehicle);
        }
        if frame == UNBLOCKED_AT
            && let Some(player) = player.take()
        {
            app.world_mut().despawn(player);
        }
    }));
    let mut sedan = None;
    rows.extend(run("traffic", 7200, |app, _, frame| {
        if frame == 0 {
            let middle = adapter::crossing_middle();
            let height = app.world().resource::<Terrain>().mesh_height_at(middle);
            let at = Vec3::new(middle.x + 60.0, height, middle.y);
            sedan = Some(spawn_described(app, at, 2.2, Place::Vehicle));
        }
        if frame == TRAFFIC_GONE
            && let Some(sedan) = sedan.take()
        {
            app.world_mut().despawn(sedan);
        }
    }));
    Trace { rows, staged }
}

/// One walker's states in one run: where each began, dropping none.
fn changes(rows: &[Row], run: &str, walker: usize) -> Vec<(usize, &'static str)> {
    let mut changes: Vec<(usize, &'static str)> = Vec::new();
    for row in rows.iter().filter(|r| r.run == run && r.walker == walker) {
        if changes.last().is_none_or(|&(_, state)| state != row.state) {
            changes.push((row.frame, row.state));
        }
    }
    changes
}

/// The state of a walker at the end of `frame`: that of its last row by then.
fn state_at(rows: &[Row], run: &str, walker: usize, frame: usize) -> &'static str {
    let state = rows
        .iter()
        .filter(|r| r.run == run && r.walker == walker && r.frame <= frame)
        .next_back();
    state.map_or("", |row| row.state)
}

/// Compares a replay with the recording: each walker's states in the same
/// order, each change within [`SLACK`] frames, each sampled position within
/// [`POSITION`]. The first difference is the message.
fn compare(golden: &[Row], replayed: &[Row]) -> Result<(), String> {
    let walkers = golden.iter().map(|row| row.walker + 1).max().unwrap_or(0);
    for run in RUNS {
        for walker in 0..walkers {
            let (old, new) = (changes(golden, run, walker), changes(replayed, run, walker));
            let states =
                |c: &[(usize, &'static str)]| c.iter().map(|&(_, s)| s).collect::<Vec<_>>();
            if states(&old) != states(&new) {
                return Err(format!(
                    "{run} walker {walker}: states {:?} where the recording has {:?}",
                    new, old
                ));
            }
            for (&(was, state), &(is, _)) in old.iter().zip(&new) {
                if was.abs_diff(is) > SLACK {
                    return Err(format!(
                        "{run} walker {walker}: {state} from frame {is} where the recording has {was}"
                    ));
                }
            }
        }
    }
    let sampled = |rows: &[Row]| -> HashMap<(&'static str, usize, usize), Vec2> {
        rows.iter()
            .filter(|row| row.frame % SAMPLE == 0)
            .map(|row| ((row.run, row.frame, row.walker), row.at))
            .collect()
    };
    let (old, new) = (sampled(golden), sampled(replayed));
    if old.len() != new.len() {
        return Err(format!(
            "{} sampled rows where the recording has {}",
            new.len(),
            old.len()
        ));
    }
    for row in golden.iter().filter(|row| row.frame % SAMPLE == 0) {
        let key = (row.run, row.frame, row.walker);
        let Some(at) = new.get(&key) else {
            return Err(format!(
                "{} walker {} frame {}: no row",
                row.run, row.walker, row.frame
            ));
        };
        if at.distance(row.at) > POSITION {
            return Err(format!(
                "{} walker {} frame {}: at {at:?} where the recording has {:?}",
                row.run, row.walker, row.frame, row.at
            ));
        }
    }
    Ok(())
}

/// What today's code must show, on a recording and on a replay alike: the
/// pauses and the door in `free`; a wait at the crossing and none once the
/// sedan has gone in `traffic`; the `Player` stopping its walker and the other
/// two staged walkers going on in `blocked`.
fn check_the_story(trace: &Trace) {
    let rows = &trace.rows;
    let in_run = |run: &'static str| rows.iter().filter(move |row| row.run == run);
    let pausers: std::collections::BTreeSet<usize> = in_run("free")
        .filter(|row| row.state == "pause")
        .map(|row| row.walker)
        .collect();
    assert!(!pausers.is_empty(), "free: nobody paused at a corner");
    assert!(
        in_run("free").any(|r| r.state == "inside"),
        "free: nobody went in"
    );
    assert!(
        in_run("free").all(|r| r.state != "wait"),
        "free: waited with nothing there"
    );

    let [stopped, behind, under] = trace.staged;
    let mid = (BLOCKED_AT + UNBLOCKED_AT) / 2;
    assert_eq!(
        state_at(rows, "blocked", stopped, mid),
        "wait",
        "the Player ahead stops it"
    );
    assert_ne!(
        state_at(rows, "blocked", stopped, UNBLOCKED_AT + 900),
        "wait"
    );
    for walker in [behind, under] {
        let waits = in_run("blocked").filter(|r| r.walker == walker && r.state == "wait");
        assert_eq!(
            waits.count(),
            0,
            "blocked: walker {walker} waited for what is no obstacle"
        );
    }

    let waits: Vec<(usize, usize)> = (0..15)
        .flat_map(|walker| {
            let all = changes(rows, "traffic", walker);
            let ends = all.iter().skip(1).map(|&(f, _)| f).chain([usize::MAX]);
            all.iter()
                .zip(ends)
                .filter(|&(&(_, state), _)| state == "wait")
                .map(|(&(start, _), end)| (start, end - start))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(
        waits
            .iter()
            .any(|&(start, length)| start < TRAFFIC_GONE && length > 60),
        "traffic: no walker waited at the kerb: {waits:?}"
    );
    assert!(
        waits.iter().all(|&(start, _)| start <= TRAFFIC_GONE),
        "traffic: a walker began waiting once the sedan had gone: {waits:?}"
    );
}

/// Prints the fixture: the header and every row, each on a `TRACE townsfolk`
/// line for the controller's `grep` and `cut`; the story is checked after, so a
/// failing check still leaves the rows in the log.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_townsfolk_trace() {
    let trace = trace();
    print_recording(
        "townsfolk",
        iter::once(HEADER.to_string()).chain(trace.rows.iter().map(Row::csv)),
    );
    let count = |run| trace.rows.iter().filter(|row| row.run == run).count();
    println!(
        "TRACE townsfolk-rows free {} blocked {} traffic {} staged {:?}",
        count("free"),
        count("blocked"),
        count("traffic"),
        trace.staged
    );
    check_the_story(&trace);
}

/// Today's walkers against the committed recording: a second run of the same
/// code must match it, which is what makes the recording a baseline at all.
#[test]
fn townsfolk_trace_matches_the_fixture() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/townsfolk_trace.csv"
    ));
    let recorded = parse_rows(
        "townsfolk_trace.csv",
        &read_fixture(
            path,
            "pwq test --single \"golden baseline before the gt_npc step 3 swap\" --nocapture \
             --ignored record_townsfolk_trace\n\
             grep -h '^TRACE townsfolk ' <job log> | cut -d' ' -f3- > tests/fixtures/townsfolk_trace.csv",
        ),
        HEADER,
        Row::from_csv,
    );
    let replayed = trace();
    check_the_story(&replayed);
    if let Err(difference) = compare(&recorded, &replayed.rows) {
        panic!(
            "townsfolk trace differs from {}: {difference}",
            path.display()
        );
    }
}
