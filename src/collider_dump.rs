//! `--dump-colliders <FILE>`: every collider the game builds, posed, in one
//! CSV, for sealing audits (ColliderLab in `~/Projects/Hobby/julia-projects`).
//!
//! Much of the world's collision streams in by tile near a `StreamAnchor`
//! (rocks, trees, site and building solids, the wall's posts), so no single
//! frame holds it all. The run enters the Zone on its own, without reading or
//! writing the save, then steps an extra anchor across the map `STRIDE` tiles
//! at a time (scenery streams the tiles next to an anchor's), staying at each
//! stop until no new collider has turned up for `SETTLE_FRAMES`, or for at most
//! `MAX_FRAMES`. Colliders are read in `Last`, after transform propagation,
//! with the same `Collider::posed` the collision queries use. Then it writes
//! the file and quits.
//!
//! After `#` lines saying what the sweep covered (`# complete: no` when a stop
//! timed out), one row per posed pillar:
//! `model,pillar_index,x,z,radius,bottom,top,collider,moving`. `model` is the
//! collider's `Describe` place, else the nearest `Name` or scene file up its
//! parents,
//! prefixed `streamed:` under a `Streamed` group; `collider` numbers each
//! collider; `moving` is 1 for a body that moved during the run (vehicles,
//! guards, creatures), posed where it was first seen. A static collider
//! streamed in more than once is written once. Colliders with no name are
//! written as `unnamed:<n>`, one `<n>` per pillar list, and counted on stderr.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use bevy::diagnostic::FrameCount;
use bevy::prelude::*;
use bevy::world_serialization::WorldAssetRoot;

use crate::launch::LaunchOptions;
use crate::states::{AppState, SplashPhase};
use crate::world::{Collider, Describe, Pillar, StreamAnchor, Streamed, TILE_RADIUS, TILE_SIZE};

/// Frames without a new collider before the sweep moves on, the fewest frames
/// it stays at a stop, and the most.
const SETTLE_FRAMES: u32 = 20;
const MIN_FRAMES: u32 = 30;
const MAX_FRAMES: u32 = 600;
/// Tiles between stops: each stop streams the 3 x 3 tiles round it.
const STRIDE: usize = 3;
/// Frames after a collider first shows in which its pose may still settle
/// (spawned late in a frame, placed the next) without it counting as moving.
const SETTLING: u32 = 2;

/// Sweeps the world and writes the colliders when `--dump-colliders` names a file.
pub struct ColliderDumpPlugin;

impl Plugin for ColliderDumpPlugin {
    fn build(&self, app: &mut App) {
        let Some(path) = app
            .world()
            .get_resource::<LaunchOptions>()
            .and_then(|launch| launch.dump_colliders.clone())
        else {
            return;
        };
        info!("Dumping colliders to {}", path.display());
        app.insert_resource(Sweep::new(path))
            .add_systems(Update, enter_the_zone.run_if(in_state(SplashPhase::Ready)))
            .add_systems(OnEnter(AppState::InGame), spawn_sweep_anchor)
            .add_systems(
                Last,
                (record_colliders, advance_sweep)
                    .chain()
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

/// The anchor the sweep moves.
#[derive(Component)]
struct SweepAnchor;

/// A collider as first seen.
struct Record {
    model: String,
    streamed: bool,
    pillars: Vec<Pillar>,
    seen: u32,
    moving: bool,
}

#[derive(Resource)]
struct Sweep {
    path: PathBuf,
    stops: Vec<Vec2>,
    stop: usize,
    /// Stops left before they settled.
    timed_out: usize,
    /// Frames at this stop, and since a new collider turned up.
    frames: u32,
    quiet: u32,
    records: HashMap<Entity, Record>,
    /// A number for each unnamed pillar list, by its address.
    unnamed: HashMap<usize, usize>,
}

impl Sweep {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            stops: stops(),
            stop: 0,
            timed_out: 0,
            frames: 0,
            quiet: 0,
            records: HashMap::new(),
            unnamed: HashMap::new(),
        }
    }
}

/// Tile centers every `STRIDE` tiles over the playable square, row by row,
/// each row back the way the last came so the anchor never jumps across.
fn stops() -> Vec<Vec2> {
    let tiles: Vec<i32> = (-TILE_RADIUS + 1..=TILE_RADIUS).step_by(STRIDE).collect();
    tiles
        .iter()
        .enumerate()
        .flat_map(|(row, &z)| {
            let mut xs = tiles.clone();
            if row % 2 == 1 {
                xs.reverse();
            }
            xs.into_iter()
                .map(move |x| (Vec2::new(x as f32, z as f32) + 0.5) * TILE_SIZE)
        })
        .collect()
}

fn enter_the_zone(mut next_state: ResMut<NextState<AppState>>) {
    next_state.set(AppState::InGame);
}

fn spawn_sweep_anchor(mut commands: Commands, sweep: Res<Sweep>) {
    let at = sweep.stops[0];
    commands.spawn((
        SweepAnchor,
        StreamAnchor,
        Transform::from_xyz(at.x, 0.0, at.y),
    ));
}

/// The parent chain a collider's model is read from.
type Lineage<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static Name>,
        Option<&'static WorldAssetRoot>,
        Option<&'static ChildOf>,
        Has<Streamed>,
    ),
>;

/// The collider's `Describe` place, else the nearest `Name` or scene file up
/// its parents, and whether it hangs under a `Streamed` group.
fn model(entity: Entity, describe: Option<&Describe>, lineage: &Lineage) -> (Option<String>, bool) {
    let mut name = describe.map(|describe| format!("{:?}", describe.place));
    let mut streamed = false;
    let mut at = Some(entity);
    while let Some(entity) = at {
        let Ok((own, scene, parent, group)) = lineage.get(entity) else {
            break;
        };
        if name.is_none() {
            let scene = scene.and_then(|scene| scene.0.path());
            name = own
                .map(|own| own.as_str().to_owned())
                .or_else(|| scene.map(|scene| scene.path().display().to_string()));
        }
        streamed |= group;
        at = parent.map(ChildOf::parent);
    }
    (name, streamed)
}

fn same(a: &[Pillar], b: &[Pillar]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            (a.x - b.x).abs() < 1e-3
                && (a.z - b.z).abs() < 1e-3
                && (a.bottom - b.bottom).abs() < 1e-3
                && (a.top - b.top).abs() < 1e-3
        })
}

/// Notes every collider not seen before, and every one that moved since.
fn record_colliders(
    frame: Res<FrameCount>,
    colliders: Query<(Entity, &Collider, Ref<GlobalTransform>, Option<&Describe>)>,
    lineage: Lineage,
    mut sweep: ResMut<Sweep>,
) {
    let sweep = &mut *sweep;
    for (entity, collider, transform, describe) in &colliders {
        let known = sweep.records.get_mut(&entity);
        if known.is_some() && !transform.is_changed() {
            continue;
        }
        let pillars: Vec<Pillar> = collider.posed(&transform).collect();
        if let Some(record) = known {
            if !same(&record.pillars, &pillars) {
                if frame.0 - record.seen <= SETTLING {
                    record.pillars = pillars;
                } else {
                    record.moving = true;
                }
            }
            continue;
        }
        let (name, streamed) = model(entity, describe, &lineage);
        let model = name.unwrap_or_else(|| {
            let next = sweep.unnamed.len();
            let n = sweep
                .unnamed
                .entry(collider.0.as_ptr() as usize)
                .or_insert(next);
            format!("unnamed:{n}")
        });
        let record = Record {
            model,
            streamed,
            pillars,
            seen: frame.0,
            moving: false,
        };
        sweep.records.insert(entity, record);
        sweep.quiet = 0;
    }
}

/// Moves the anchor on once its stop has settled; after the last, writes the
/// file and quits.
fn advance_sweep(
    mut sweep: ResMut<Sweep>,
    mut anchors: Query<&mut Transform, With<SweepAnchor>>,
    mut exits: MessageWriter<AppExit>,
) {
    sweep.frames += 1;
    sweep.quiet += 1;
    let settled = sweep.frames >= MIN_FRAMES && sweep.quiet >= SETTLE_FRAMES;
    if !settled && sweep.frames < MAX_FRAMES {
        return;
    }
    if !settled {
        warn!("Collider sweep: stop {} did not settle", sweep.stop);
        sweep.timed_out += 1;
    }
    sweep.stop += 1;
    sweep.frames = 0;
    if let Some(&at) = sweep.stops.get(sweep.stop) {
        for mut anchor in &mut anchors {
            anchor.translation = Vec3::new(at.x, 0.0, at.y);
        }
        if sweep.stop.is_multiple_of(10) {
            info!(
                "Collider sweep: stop {} of {}, {} colliders",
                sweep.stop,
                sweep.stops.len(),
                sweep.records.len()
            );
        }
        return;
    }
    if !sweep.unnamed.is_empty() {
        let count = sweep
            .records
            .values()
            .filter(|record| record.model.starts_with("unnamed:"))
            .count();
        warn!(
            "{count} colliders of {} shapes have no Name or Describe; written as unnamed:<n>",
            sweep.unnamed.len()
        );
    }
    let text = csv(
        &sweep.records.values().collect::<Vec<_>>(),
        &coverage(&sweep),
    );
    match std::fs::write(&sweep.path, text) {
        Ok(()) => info!("Wrote the colliders to {}", sweep.path.display()),
        Err(error) => error!("Could not write {}: {error}", sweep.path.display()),
    }
    exits.write(AppExit::Success);
}

/// The `#` lines saying what the sweep covered.
fn coverage(sweep: &Sweep) -> String {
    let tiles = 2 * TILE_RADIUS;
    let stops = sweep.stops.len();
    format!(
        "# source {}\n\
         # tiles: {tiles} x {tiles} of {TILE_SIZE} m, swept by {stops} stops {STRIDE} tiles apart\n\
         # settled: {} of {stops}, timed out: {}\n\
         # complete: {}\n",
        source(Path::new(".")),
        stops - sweep.timed_out,
        sweep.timed_out,
        if sweep.timed_out == 0 { "yes" } else { "no" },
    )
}

/// The CSV under `header`: statics streamed in more than once written once,
/// ordered by model and place so two runs diff cleanly, with each
/// population counted.
fn csv(records: &[&Record], header: &str) -> String {
    let millimetres = |record: &Record| -> Vec<[i32; 4]> {
        let mm = |v: f32| (v * 1000.0).round() as i32;
        let pillars = record.pillars.iter();
        pillars
            .map(|p| [mm(p.x), mm(p.z), mm(p.bottom), mm(p.top)])
            .collect()
    };
    let mut seen = HashSet::new();
    let mut kept: Vec<&Record> = records
        .iter()
        .copied()
        .filter(|record| record.moving || seen.insert((record.model.clone(), millimetres(record))))
        .collect();
    let first = |record: &Record| record.pillars.first().map_or([0.0; 2], |p| [p.x, p.z]);
    kept.sort_by(|a, b| {
        (&a.model, first(a))
            .partial_cmp(&(&b.model, first(b)))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let streamed = kept.iter().filter(|r| r.streamed && !r.moving).count();
    let moving = kept.iter().filter(|r| r.moving).count();
    let mut out = format!(
        "{header}# colliders: {} static, {streamed} streamed, {moving} moving\n\
         model,pillar_index,x,z,radius,bottom,top,collider,moving\n",
        kept.len() - streamed - moving
    );
    for (id, record) in kept.iter().enumerate() {
        let prefix = if record.streamed { "streamed:" } else { "" };
        let model = record.model.replace(',', ";");
        for (i, p) in record.pillars.iter().enumerate() {
            let _ = writeln!(
                out,
                "{prefix}{model},{i},{:.3},{:.3},{:.3},{:.3},{:.3},{id},{}",
                p.x,
                p.z,
                p.radius,
                p.bottom,
                p.top,
                u8::from(record.moving)
            );
        }
    }
    out
}

/// The commit the checkout at `dir` is at, with `-dirty` for uncommitted
/// changes, or `unknown` without git.
pub(crate) fn source(dir: &Path) -> String {
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    match git(&["rev-parse", "HEAD"]) {
        Some(commit) if git(&["status", "--porcelain"]).is_some_and(|s| !s.is_empty()) => {
            format!("{commit}-dirty")
        }
        Some(commit) => commit,
        None => "unknown".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stops_cover_every_playable_tile() {
        let stops = stops();
        for z in -TILE_RADIUS..TILE_RADIUS {
            for x in -TILE_RADIUS..TILE_RADIUS {
                let tile = IVec2::new(x, z);
                let covered = stops.iter().any(|stop| {
                    let anchor = (*stop / TILE_SIZE).floor().as_ivec2();
                    (tile - anchor).abs().max_element() <= 1
                });
                assert!(covered, "tile {tile} is never streamed");
            }
        }
        for pair in stops.windows(2) {
            assert!(pair[0].distance(pair[1]) <= STRIDE as f32 * TILE_SIZE + 1.0);
        }
    }

    #[test]
    fn a_static_collider_streamed_twice_is_written_once() {
        let record = |moving| Record {
            model: "boulder".to_owned(),
            streamed: true,
            pillars: vec![Pillar::centered(0.5, 2.0)],
            seen: 0,
            moving,
        };
        let records = [record(false), record(false), record(true)];
        let text = csv(&records.iter().collect::<Vec<_>>(), "");
        assert!(text.contains("# colliders: 0 static, 1 streamed, 1 moving"));
        let rows: Vec<_> = text
            .lines()
            .filter(|l| l.starts_with("streamed:"))
            .collect();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().any(|row| row.ends_with(",1")));
    }
}
