//! World dumps for the offline analysis tools (the Julia labs): the world's
//! data as the game builds it, written by ignored tests so that a dump reads
//! the same functions and constants the game runs, private ones included,
//! with no window or GPU.
//!
//! ```text
//! cargo test --release dump_ -- --ignored             # every dump
//! cargo test --release dump_turrets -- --ignored      # one of them
//! ```
//!
//! Files land in `target/world-dump/` (or `$WORLD_DUMP_DIR`):
//!
//! - `masks/`: `field.bin` and `meta.json` in TerrainLab's format (rendered
//!   height, water depth, road mask), with the placement masks in
//!   `masks.bin` and the `Wetlands` wetness in `wetlands.bin`
//!   (`world::dump::dump_masks`);
//! - `turrets.csv`: each gun's post and scan (`world::dump::dump_turrets`);
//! - `routes.json`: every driven route and its movers' footprints
//!   (`player::vehicle::dump::dump_routes`);
//! - `alignments.json`: the railway, the frozen pylon line with its
//!   towers' stations, and the Perimeter wall with its two ways in
//!   (`world::dump::dump_alignments`);
//! - `roads.json` and `sites.csv`: every graded path with its surface, and
//!   every site's footprint and entrance (`world::dump::{dump_roads,
//!   dump_sites}`);
//! - `anomalies.csv` and `zone.json`: the anomaly table and the window the
//!   Zone's bakes cover (`zone::dump::dump_anomalies`); `zone_props.csv`:
//!   the Zone model catalogue's files (`zone::dump::dump_zone_props`);
//! - `story_routes.json`: both chapters' complete routes, leg by leg
//!   (`story::dump::dump_story_routes`);
//! - `dressing.csv` and `dressing_pillars.csv`: the baked Zone dressing and
//!   its colliders posed as the game poses them, in the collider dump's
//!   columns (`world::dump::dump_dressing`);
//! - `maze_spots.csv`, `maze_artifacts.csv` and `maze_plugs.csv`: the spots
//!   a maze wall's kinds may lie on and the artifacts its rows keep clear
//!   of, for MazeLab's wall builder, and the committed plugs, for
//!   DressingLab's groves (`zone::maze::{dump_maze_spots,
//!   dump_maze_artifacts, dump_maze_plugs}`).
//!
//! The anomaly scatter's bake writes beside them (`zone::bake`, run as
//! `cargo test --release bake_scatter -- --ignored`): `scatter_lattice.csv`
//! and `scatter_candidates.csv`, for the map overlay. It reads MazeLab's
//! layout back from `maze/` (`maze_rows.csv`, `maze_plugs.csv`) when one
//! waits there.
//!
//! The colliders cannot be dumped this way: much of them stream in by tile
//! in the running game, so `--dump-colliders <FILE>` sweeps the world in game
//! instead (`crate::collider_dump`).
//!
//! Every file names the commit it was dumped from, so an analysis can be tied
//! to a build. Nothing in the game reads a dump back.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use bevy::prelude::*;

/// The directory dumps go to, created if missing.
pub(crate) fn out_dir() -> PathBuf {
    let dir = std::env::var_os("WORLD_DUMP_DIR").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/world-dump"),
        PathBuf::from,
    );
    fs::create_dir_all(&dir).expect("create the dump directory");
    dir
}

/// The commit the checkout is at, with `-dirty` when it has uncommitted
/// changes, or `unknown` without git.
pub(crate) fn source() -> String {
    crate::collider_dump::source(Path::new(env!("CARGO_MANIFEST_DIR")))
}

/// Writes `rows` under a `# source <commit>` line and a header row.
pub(crate) fn write_csv(name: &str, header: &str, rows: &[String]) -> PathBuf {
    let path = out_dir().join(name);
    let mut text = format!("# source {}\n{header}\n", source());
    for row in rows {
        text.push_str(row);
        text.push('\n');
    }
    fs::write(&path, text).expect("write the dump");
    path
}

/// A body that drives a route, and the half extents of its footprint in
/// meters (across, along).
pub(crate) struct Mover {
    pub(crate) name: &'static str,
    pub(crate) half_size: Vec2,
}

/// A route as its movers drive it: the path they follow, in driving order.
pub(crate) struct Route {
    pub(crate) name: &'static str,
    /// Whether the path closes on itself.
    pub(crate) closed: bool,
    pub(crate) movers: Vec<Mover>,
    /// How far right of the route's centerline the path keeps, in meters.
    pub(crate) lane_offset: f32,
    /// The waypoints the route is placed by, before lane keeping and corners
    /// (the patrol's: the centers of its two turns).
    pub(crate) waypoints: Vec<Vec2>,
    /// The path driven, in world meters (x, z).
    pub(crate) points: Vec<Vec2>,
}

/// The routes as JSON, each point with the ground height under it
/// (`height(x, z)`) as `[x, z, y]`.
pub(crate) fn routes_json(routes: &[Route], height: impl Fn(Vec2) -> f32) -> String {
    let xz = |p: &Vec2| format!("[{:.3}, {:.3}]", p.x, p.y);
    let xzy = |p: &Vec2| format!("[{:.3}, {:.3}, {:.3}]", p.x, p.y, height(*p));
    let list = |items: Vec<String>| items.join(", ");
    let mut out = format!(
        "{{\n  \"source\": \"{}\",\n  \"y\": \"Terrain::height_at\",\n  \"routes\": [\n",
        source()
    );
    for (i, route) in routes.iter().enumerate() {
        let movers = route.movers.iter().map(|m| {
            format!(
                "{{\"name\": \"{}\", \"half_width_m\": {:.3}, \"half_length_m\": {:.3}}}",
                m.name, m.half_size.x, m.half_size.y
            )
        });
        let _ = write!(
            out,
            "    {{\n      \"name\": \"{}\",\n      \"closed\": {},\n      \"movers\": [{}],\n      \
             \"lane_offset_m\": {:.3},\n      \"waypoints\": [{}],\n      \"points\": [{}]\n    }}{}\n",
            route.name,
            route.closed,
            list(movers.collect()),
            route.lane_offset,
            list(route.waypoints.iter().map(xz).collect()),
            list(route.points.iter().map(xzy).collect()),
            if i + 1 < routes.len() { "," } else { "" },
        );
    }
    out.push_str("  ]\n}\n");
    out
}

/// `MosquitoBald` as `mosquito_bald`: how the dumps name a Rust variant.
pub(crate) fn snake_case(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

#[test]
fn a_variant_s_dump_name_is_its_snake_case() {
    assert_eq!(snake_case("MosquitoBald"), "mosquito_bald");
    assert_eq!(snake_case("Bend"), "bend");
}
