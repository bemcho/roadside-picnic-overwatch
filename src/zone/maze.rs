//! The Zone as a maze (phase 2): walls of big anomalies across the open
//! fields, each joint between two of them closed by a plug of dead groves,
//! with two or more gaps in every wall, so no way through is the straight
//! one. Nothing here runs in the game.
//!
//! MazeLab's wall builder (`MazeLab/src/walls.jl`) lays them from a layout,
//! on the bake's own lattice spots that suit each kind (`dump_maze_spots`),
//! clear of the baked artifacts (`dump_maze_artifacts`).
//! `bake_scatter` appends its rows after the first batch (rows 87 on,
//! `scatter.rs`, each `.sized` by design and round) and writes the plugs
//! here (`maze/plugs.rs`); DressingLab dresses each plug with groves
//! (`dump_maze_plugs`). The tests pin what the maze must keep: two ways or
//! more between the Perimeter, the Garage and the Quarry, Chapter 4's walk
//! and the car's road open, the marked road's line tripped, no sealed ground.
//!
//! ```text
//! cargo test --release dump_maze_spots -- --ignored          # for MazeLab
//! julia --project=MazeLab MazeLab/bin/mazelab.jl --dump DIR --layout FILE --out DIR/maze
//! cargo test --release bake_scatter -- --ignored --nocapture  # appends the walls
//! ```

use std::fs;

use bevy::prelude::*;

use super::anomalies::AnomalyKind;
use super::artifact_bake::{FOOTPRINT_GAP, LOOSE_FOOTPRINT_GAP};
use super::artifacts::ARTIFACTS;
use super::bake::{Inputs, features, lattice, open_ground, score, snap, zone_window};
use super::scatter::{FIRST_BATCH, MAZE_ROWS, SCATTER, ScatterRow};
use crate::dump::{out_dir, write_csv};

/// One plug: a row of dead groves from one edge to the next, closing the
/// joint behind wall row `row` (or the stretch from a gap's edge to it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Plug {
    pub row: u16,
    pub from: Vec2,
    pub to: Vec2,
}

impl Plug {
    const fn new(row: u16, from: [f32; 2], to: [f32; 2]) -> Self {
        Self {
            row,
            from: Vec2::new(from[0], from[1]),
            to: Vec2::new(to[0], to[1]),
        }
    }
}

/// The plugs, in the order the walls were laid.
pub(crate) const PLUGS: &[Plug] = include!("maze/plugs.rs");

/// A plug's half depth: the groves' solid at body height (a stand is
/// 2.8 m deep, `vegetation_dead_forest` pillars x 13).
pub(crate) const PLUG_HALF: f32 = 1.4;

/// The kinds a wall is built of: big round patches that read from afar.
const WALL_KINDS: [AnomalyKind; 2] = [AnomalyKind::MosquitoBald, AnomalyKind::HeatPatch];

/// Whether `kind` may lie at `at` by the bake's own rule for it, on open
/// ground (`open_ground`). Unlike the scatter's rows a wall may cross a
/// marked route and stand close to another row: that is what it is for.
pub(crate) fn suits(inputs: &Inputs, kind: AnomalyKind, at: Vec2) -> bool {
    open_ground(inputs, at)
        .is_ok_and(|ground| score(kind, &features(inputs, at, &ground)).is_some())
}

/// Where MazeLab's layout lands (`maze_rows.csv`, `maze_plugs.csv`).
fn layout_dir() -> std::path::PathBuf {
    out_dir().join("maze")
}

fn kind_named(name: &str) -> AnomalyKind {
    match name {
        "mosquito_bald" => AnomalyKind::MosquitoBald,
        "heat_patch" => AnomalyKind::HeatPatch,
        other => panic!("a wall of {other}: walls are balds and heat"),
    }
}

/// The CSV's data lines, past `#` notes and the header, split by commas.
fn csv_rows(text: &str) -> Vec<Vec<&str>> {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .skip(1)
        .filter(|line| !line.is_empty())
        .map(|line| line.split(',').collect())
        .collect()
}

fn number(field: &str) -> f32 {
    field
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("a number: {field}"))
}

/// The maze's rows for `bake_scatter`: MazeLab's layout when one waits in
/// the dump (`maze/maze_rows.csv`), its plugs then written to
/// `maze/plugs.rs`; else the committed ones. Each row must suit its kind.
pub(crate) fn batch(inputs: &Inputs) -> Vec<ScatterRow> {
    let rows_csv = layout_dir().join("maze_rows.csv");
    let Ok(text) = fs::read_to_string(&rows_csv) else {
        return SCATTER[FIRST_BATCH..FIRST_BATCH + MAZE_ROWS].to_vec();
    };
    let rows: Vec<ScatterRow> = csv_rows(&text)
        .iter()
        .map(|field| {
            let kind = kind_named(field[1]);
            let at = snap(Vec2::new(number(field[2]), number(field[3])));
            assert!(
                suits(inputs, kind, at),
                "row {}: no {kind:?} ground at {at}",
                field[0]
            );
            ScatterRow::new(kind, at.x, at.y).sized(number(field[4]))
        })
        .collect();
    let plugs_csv = fs::read_to_string(layout_dir().join("maze_plugs.csv"))
        .expect("MazeLab writes the plugs beside the rows");
    let table = concat!(env!("CARGO_MANIFEST_DIR"), "/src/zone/maze/plugs.rs");
    fs::write(table, plugs_source(&csv_rows(&plugs_csv))).expect("write the plug table");
    println!(
        "{} wall rows from {}; wrote {table}",
        rows.len(),
        rows_csv.display()
    );
    rows
}

fn plugs_source(rows: &[Vec<&str>]) -> String {
    let mut text = String::from(
        "// Generated by `bake_scatter` (src/zone/bake.rs) from MazeLab's maze_plugs.csv;\n\
         // do not edit by hand. Each plug: the wall row it closes behind, from, to.\n&[\n",
    );
    for field in rows {
        text.push_str(&format!(
            "    Plug::new({}, [{:.2}, {:.2}], [{:.2}, {:.2}]),\n",
            field[0],
            number(field[1]),
            number(field[2]),
            number(field[3]),
            number(field[4])
        ));
    }
    text.push_str("]\n");
    text
}

/// `maze_spots.csv`: every lattice spot of the bake's window that suits a
/// wall's kind (on the table's 0.1 m grid), for MazeLab's wall builder.
#[test]
#[ignore = "writes a world dump for the offline analysis tools"]
fn dump_maze_spots() {
    let inputs = Inputs::new();
    let (min, max) = zone_window();
    let rows: Vec<String> = lattice(min, max)
        .filter_map(|spot| {
            let at = snap(spot.at);
            let fit = WALL_KINDS.map(|kind| suits(&inputs, kind, at));
            fit.contains(&true).then(|| {
                format!(
                    "{:.1},{:.1},{},{}",
                    at.x,
                    at.y,
                    u8::from(fit[0]),
                    u8::from(fit[1])
                )
            })
        })
        .collect();
    let path = write_csv("maze_spots.csv", "x,z,mosquito_bald,heat_patch", &rows);
    println!("wrote {} spots to {}", rows.len(), path.display());
}

/// `maze_plugs.csv`: the plugs DressingLab closes with groves.
#[test]
#[ignore = "writes a world dump for the offline analysis tools"]
fn dump_maze_plugs() {
    let rows: Vec<String> = PLUGS
        .iter()
        .map(|plug| {
            format!(
                "{},{:.2},{:.2},{:.2},{:.2},{:.2}",
                plug.row,
                plug.from.x,
                plug.from.y,
                plug.to.x,
                plug.to.y,
                plug.from.distance(plug.to)
            )
        })
        .collect();
    let path = write_csv(
        "maze_plugs.csv",
        "row,from_x,from_z,to_x,to_z,length_m",
        &rows,
    );
    println!("wrote {} plugs to {}", rows.len(), path.display());
}

/// `maze_artifacts.csv`: every baked artifact and how far a wall row's
/// footprint must keep from it, as the artifact bake asks (a loose one 25 m,
/// one bred by an anomaly 1 m), so MazeLab's walls cover none.
#[test]
#[ignore = "writes a world dump for the offline analysis tools"]
fn dump_maze_artifacts() {
    let rows: Vec<String> = ARTIFACTS
        .iter()
        .enumerate()
        .map(|(id, row)| {
            let clear = if row.from.is_none() {
                LOOSE_FOOTPRINT_GAP
            } else {
                FOOTPRINT_GAP
            };
            format!("{id},{:.2},{:.2},{clear:.1}", row.at.x, row.at.y)
        })
        .collect();
    let path = write_csv("maze_artifacts.csv", "id,x,z,clear_m", &rows);
    println!("wrote {} artifacts to {}", rows.len(), path.display());
}

/// The maze measured on a 2 m grid of the Zone's window, as MazeLab measures
/// it but from the game's own tables: the terrain (water to wading depth,
/// ground to 45 degrees), every anomaly's baked footprint and the plugs.
/// Rocks, buildings and trees stream with their tiles and are not in it, so
/// it only ever counts more ways than the game has: the pins hold the walls
/// this module adds, and MazeLab's report the whole Zone.
pub(crate) mod pins {
    use std::cmp::Reverse;
    use std::collections::BinaryHeap;

    use bevy::prelude::*;

    use super::super::anomalies::{Placement, placements};
    use super::super::bake::zone_window;
    use super::super::field::footprint_offset;
    use super::super::markers::marked_road;
    use super::super::scatter::MAZE_FIRST;
    use super::{PLUG_HALF, Plug};
    use crate::world::{CRAWL_HOLE, PERIMETER_GATE, Terrain, quarry_ramp};

    const STEP: f32 = 2.0;
    /// One cell's ground, in m².
    pub(super) const CELL_AREA: f32 = STEP * STEP;
    /// The stalker's radius and a margin, as the route tests' rings.
    const BODY: f32 = 0.5;
    const WADE: f32 = 1.05;
    const MAX_GRADE: f32 = 1.0;
    /// MazeLab's `passings`: a band this wide round each way found closes it,
    /// so the next lies genuinely elsewhere; none longer than twice the first.
    const KEEP_APART: f32 = 80.0;
    const MAX_DETOUR: f32 = 2.0;
    /// MazeLab's `legs.open_clearance_m`: a route's line is open this far
    /// from every wall.
    const OPEN_CLEARANCE: f32 = 3.0;

    pub(crate) struct Grid {
        min: Vec2,
        nx: usize,
        nz: usize,
        height: Vec<f32>,
        pub open: Vec<bool>,
    }

    impl Grid {
        /// The Zone with `anomalies` and `plugs` as walls.
        pub fn new(terrain: &Terrain, anomalies: &[Placement], plugs: &[Plug]) -> Self {
            let (min, max) = zone_window();
            let (nx, nz) = (
                ((max.x - min.x) / STEP) as usize,
                ((max.y - min.y) / STEP) as usize,
            );
            let mut grid = Self {
                min,
                nx,
                nz,
                height: Vec::with_capacity(nx * nz),
                open: Vec::with_capacity(nx * nz),
            };
            for iz in 0..nz {
                for ix in 0..nx {
                    let at = grid.at(iz * nx + ix);
                    grid.height.push(terrain.height_at(at.x, at.y));
                    grid.open.push(terrain.water_depth_at(at.x, at.y) <= WADE);
                }
            }
            let all = placements(terrain);
            for row in anomalies {
                let partner = row.link.map(|link| all[usize::from(link)].at.xz());
                let reach = row.footprint().extent()
                    + BODY
                    + partner.map_or(0.0, |p| p.distance(row.at.xz()));
                let center = row.at;
                grid.block(row.at.xz(), reach, |at| {
                    let (offset, _) = footprint_offset(center, partner, at.extend(0.0).xzy());
                    row.footprint().edge(offset) < BODY
                });
            }
            for plug in plugs {
                let reach = plug.from.distance(plug.to) / 2.0 + PLUG_HALF + BODY;
                grid.block(plug.from.midpoint(plug.to), reach, |at| {
                    segment_distance(at, plug.from, plug.to) < PLUG_HALF + BODY
                });
            }
            grid
        }

        fn at(&self, cell: usize) -> Vec2 {
            self.min + (Vec2::new((cell % self.nx) as f32, (cell / self.nx) as f32) + 0.5) * STEP
        }

        /// Closes every cell within `reach` of `center` that `inside` says is in the wall.
        fn block(&mut self, center: Vec2, reach: f32, inside: impl Fn(Vec2) -> bool) {
            for cell in self.disc(center, reach) {
                if inside(self.at(cell)) {
                    self.open[cell] = false;
                }
            }
        }

        fn disc(&self, center: Vec2, reach: f32) -> Vec<usize> {
            let lo = ((center - reach - self.min) / STEP).floor().max(Vec2::ZERO);
            let hi = ((center + reach - self.min) / STEP).ceil();
            let (hx, hz) = ((hi.x as usize).min(self.nx), (hi.y as usize).min(self.nz));
            (lo.y as usize..hz)
                .flat_map(|iz| (lo.x as usize..hx).map(move |ix| iz * self.nx + ix))
                .filter(|&cell| self.at(cell).distance(center) <= reach)
                .collect()
        }

        /// The open cell nearest `at`, within 20 m.
        pub fn snap(&self, at: Vec2) -> usize {
            self.disc(at, 20.0)
                .into_iter()
                .filter(|&cell| self.open[cell])
                .min_by(|&a, &b| self.at(a).distance(at).total_cmp(&self.at(b).distance(at)))
                .unwrap_or_else(|| panic!("open ground near {at}"))
        }

        /// The steps on foot from `cell`, and each one's length.
        fn steps<'a>(
            &'a self,
            cell: usize,
            allowed: &'a [bool],
        ) -> impl Iterator<Item = (usize, f32)> + 'a {
            let (ix, iz) = ((cell % self.nx) as isize, (cell / self.nx) as isize);
            let open = move |x: isize, z: isize| {
                (x >= 0 && z >= 0 && (x as usize) < self.nx && (z as usize) < self.nz)
                    .then(|| z as usize * self.nx + x as usize)
                    .filter(|&c| allowed[c])
            };
            [
                (-1, -1),
                (0, -1),
                (1, -1),
                (-1, 0),
                (1, 0),
                (-1, 1),
                (0, 1),
                (1, 1),
            ]
            .into_iter()
            .filter_map(move |(dx, dz)| {
                let next = open(ix + dx, iz + dz)?;
                // A diagonal never squeezes between two walls' corners.
                if dx != 0 && dz != 0 {
                    open(ix + dx, iz)?;
                    open(ix, iz + dz)?;
                }
                let length = STEP
                    * if dx != 0 && dz != 0 {
                        std::f32::consts::SQRT_2
                    } else {
                        1.0
                    };
                let rise = (self.height[next] - self.height[cell]).abs();
                (rise <= MAX_GRADE * length).then_some((next, length))
            })
        }

        /// The shortest walk from any of `from` to any of `to` through
        /// `allowed`: its cells and length.
        fn shortest(
            &self,
            allowed: &[bool],
            from: &[usize],
            to: &[usize],
        ) -> Option<(Vec<usize>, f32)> {
            let mut target = vec![false; self.open.len()];
            to.iter().for_each(|&cell| target[cell] = true);
            let mut cost = vec![f32::INFINITY; self.open.len()];
            let mut parent = vec![usize::MAX; self.open.len()];
            let mut heap = BinaryHeap::new();
            for &cell in from {
                cost[cell] = 0.0;
                heap.push(Reverse(((0.0f32).to_bits(), cell)));
            }
            while let Some(Reverse((bits, cell))) = heap.pop() {
                let here = f32::from_bits(bits);
                if here > cost[cell] {
                    continue;
                }
                if target[cell] {
                    let mut cells = vec![cell];
                    while parent[cells[cells.len() - 1]] != usize::MAX {
                        cells.push(parent[cells[cells.len() - 1]]);
                    }
                    return Some((cells, here));
                }
                for (next, length) in self.steps(cell, allowed) {
                    let through = here + length;
                    if through < cost[next] {
                        cost[next] = through;
                        parent[next] = cell;
                        heap.push(Reverse((through.to_bits(), next)));
                    }
                }
            }
            None
        }

        /// Every cell within `reach` of any of `cells`.
        fn band(&self, cells: &[usize], reach: f32) -> Vec<bool> {
            let mut band = vec![false; self.open.len()];
            for &cell in cells.iter().step_by(4) {
                for near in self.disc(self.at(cell), reach + 2.0 * STEP) {
                    band[near] = true;
                }
            }
            band
        }

        /// The genuinely distinct ways on foot from `from` to `to` (MazeLab's
        /// `passings`): each found closes an 80 m band round it but at the
        /// shared ends. Their lengths, the shortest first.
        pub fn ways(&self, from: &[usize], to: &[usize]) -> Vec<f32> {
            self.way_paths(from, to)
                .into_iter()
                .map(|(_, length)| length)
                .collect()
        }

        /// The same ways (`ways`) as the cells they run through, each with its
        /// length.
        pub fn way_paths(&self, from: &[usize], to: &[usize]) -> Vec<(Vec<Vec2>, f32)> {
            let straight = self.at(from[0]).distance(self.at(to[0]));
            // Every end cell stays open, not every fourth as along a way.
            let reach = (straight / 4.0).clamp(20.0, KEEP_APART) + 2.0 * STEP;
            let mut ends = vec![false; self.open.len()];
            for &end in from.iter().chain(to) {
                self.disc(self.at(end), reach)
                    .into_iter()
                    .for_each(|cell| ends[cell] = true);
            }
            let mut allowed = self.open.clone();
            let mut found: Vec<(Vec<Vec2>, f32)> = Vec::new();
            while found.len() < 4 {
                let Some((cells, length)) = self.shortest(&allowed, from, to) else {
                    break;
                };
                if found
                    .first()
                    .is_some_and(|&(_, first)| length > MAX_DETOUR * first)
                {
                    break;
                }
                found.push((cells.iter().map(|&cell| self.at(cell)).collect(), length));
                for (cell, near) in self.band(&cells, KEEP_APART).into_iter().enumerate() {
                    allowed[cell] &= !near || ends[cell];
                }
            }
            found
        }

        /// Every open cell a walk from `from` reaches.
        pub fn reached(&self, from: usize) -> Vec<bool> {
            let mut seen = vec![false; self.open.len()];
            let mut stack = vec![from];
            seen[from] = true;
            while let Some(cell) = stack.pop() {
                for (next, _) in self.steps(cell, &self.open) {
                    if !seen[next] {
                        seen[next] = true;
                        stack.push(next);
                    }
                }
            }
            seen
        }
    }

    pub(super) fn segment_distance(at: Vec2, a: Vec2, b: Vec2) -> f32 {
        let d = b - a;
        let t = ((at - a).dot(d) / d.length_squared().max(f32::EPSILON)).clamp(0.0, 1.0);
        at.distance(a + d * t)
    }

    /// The places the pairs join: the Perimeter's two ways in (just inside),
    /// the Garage (the marked road's end) and the Quarry (its haul road's
    /// junction).
    pub(crate) fn places() -> [(&'static str, Vec<Vec2>); 3] {
        let inside = Vec2::new(-8.0, 0.0);
        let garage = *marked_road().last().expect("a road");
        [
            (
                "perimeter",
                vec![PERIMETER_GATE + inside, CRAWL_HOLE + inside],
            ),
            ("garage", vec![garage]),
            ("quarry", vec![quarry_ramp()[0]]),
        ]
    }

    /// The longest stretch of `line` that lies `OPEN_CLEARANCE` from every
    /// anomaly and plug, in 1 m steps.
    pub(super) fn longest_open(
        terrain: &Terrain,
        line: &[Vec2],
        anomalies: &[Placement],
        plugs: &[Plug],
    ) -> f32 {
        let all = placements(terrain);
        let clear = |at: Vec2| {
            anomalies.iter().all(|row| {
                let partner = row.link.map(|link| all[usize::from(link)].at.xz());
                let (offset, _) = footprint_offset(row.at, partner, at.extend(0.0).xzy());
                row.footprint().edge(offset) >= OPEN_CLEARANCE
            }) && plugs
                .iter()
                .all(|plug| segment_distance(at, plug.from, plug.to) >= OPEN_CLEARANCE + PLUG_HALF)
        };
        let (mut longest, mut run) = (0.0f32, 0.0f32);
        for pair in line.windows(2) {
            let steps = pair[0].distance(pair[1]).ceil().max(1.0);
            for i in 1..=steps as usize {
                let at = pair[0].lerp(pair[1], i as f32 / steps);
                run = if clear(at) {
                    run + pair[0].distance(pair[1]) / steps
                } else {
                    0.0
                };
                longest = longest.max(run);
            }
        }
        longest
    }

    /// The anomalies before the maze: rows 0-86.
    pub(super) fn before_maze(all: &[Placement]) -> &[Placement] {
        &all[..usize::from(MAZE_FIRST)]
    }
}

mod tests {
    use bevy::prelude::*;

    use super::super::anomalies::placements;
    use super::super::markers::marked_road;
    use super::super::scatter::{FIRST_BATCH, MAZE_ROWS, SCATTER};
    use super::PLUGS;
    use super::pins::{CELL_AREA, Grid, before_maze, longest_open, places};
    use crate::world::{Terrain, chapter_four_track, in_zone};

    /// The least the best way between two key places may be, as a share of
    /// the straight line (MazeLab measured 1.13, 1.09 and 1.15; before the
    /// walls 1.00-1.02; the game's grid 1.138, 1.091, 1.164).
    const DIRECTNESS: f32 = 1.07;
    /// The longest stretch of the marked road, and of Chapter 4's track, that
    /// no anomaly or plug trips, in metres.
    /// Measured 123.5 m (before the walls 813 m).
    const MARKED_OPEN: f32 = 134.0;
    /// Measured 508.1 m (before the walls 924.9 m).
    const TRACK_OPEN: f32 = 518.0;
    /// Ground the walk from the Perimeter reached before the walls and no
    /// longer does, in m²: the 2 m grid's slivers between a row and its plug.
    /// Measured 8 m².
    const SEALED: f32 = 16.0;

    /// A route's line inside the Zone (Harmont's stretch is safe ground).
    fn in_the_zone(line: &[Vec2]) -> Vec<Vec2> {
        line.iter().copied().filter(|&at| in_zone(at)).collect()
    }

    /// Each pair of key places: its name, the ways' lengths, the straight line.
    fn pairs(grid: &Grid) -> Vec<(String, Vec<f32>, f32)> {
        let places = places();
        let mut pairs = Vec::new();
        for i in 0..places.len() {
            for j in i + 1..places.len() {
                let from: Vec<_> = places[i].1.iter().map(|&at| grid.snap(at)).collect();
                let to: Vec<_> = places[j].1.iter().map(|&at| grid.snap(at)).collect();
                pairs.push((
                    format!("{} - {}", places[i].0, places[j].0),
                    grid.ways(&from, &to),
                    places[i].1[0].distance(places[j].1[0]),
                ));
            }
        }
        pairs
    }

    /// FNV-1a over the maze's rows: kind, place and designed radius.
    fn maze_digest() -> u64 {
        SCATTER[FIRST_BATCH..FIRST_BATCH + MAZE_ROWS].iter().fold(
            0xcbf2_9ce4_8422_2325_u64,
            |hash, row| {
                let words = [
                    row.kind as u32,
                    row.at.x.to_bits(),
                    row.at.y.to_bits(),
                    row.radius.map_or(u32::MAX, f32::to_bits),
                ];
                words
                    .into_iter()
                    .flat_map(u32::to_le_bytes)
                    .fold(hash, |hash, byte| {
                        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
                    })
            },
        )
    }

    #[test]
    fn the_walls_leave_two_ways_between_the_key_places_and_none_straight() {
        let terrain = Terrain::new();
        let grid = Grid::new(&terrain, &placements(&terrain), PLUGS);
        for (pair, ways, straight) in pairs(&grid) {
            assert!(ways.len() >= 2, "{pair}: {} way(s)", ways.len());
            let best = ways[0] / straight;
            assert!(
                best >= DIRECTNESS,
                "{pair}: the best way is {best:.2} of the straight line"
            );
        }
    }

    #[test]
    fn the_marked_road_and_chapter_four_s_track_are_tripped() {
        let terrain = Terrain::new();
        let all = placements(&terrain);
        for (name, line, cap) in [
            ("the marked road", in_the_zone(&marked_road()), MARKED_OPEN),
            (
                "Chapter 4's track",
                in_the_zone(chapter_four_track()),
                TRACK_OPEN,
            ),
        ] {
            let open = longest_open(&terrain, &line, &all, PLUGS);
            assert!(open <= cap, "{name} lies open for {open:.0} m");
        }
    }

    #[test]
    fn the_walls_seal_no_ground() {
        let terrain = Terrain::new();
        let all = placements(&terrain);
        let before = Grid::new(&terrain, before_maze(&all), &[]);
        let after = Grid::new(&terrain, &all, PLUGS);
        let gate = places()[0].1[0];
        let (was, is) = (
            before.reached(before.snap(gate)),
            after.reached(after.snap(gate)),
        );
        let sealed = (0..was.len())
            .filter(|&cell| was[cell] && after.open[cell] && !is[cell])
            .count() as f32
            * CELL_AREA;
        assert!(
            sealed <= SEALED,
            "the walls seal {sealed:.0} m² off the Perimeter"
        );
    }

    #[test]
    // The maze's rows (87 on) keep their kind, place and size: the save's
    // `found` keys. A later bake only appends.
    fn the_maze_rows_never_move() {
        assert_eq!(MAZE_ROWS, 66);
        assert!(SCATTER.len() >= FIRST_BATCH + MAZE_ROWS);
        assert_eq!(
            maze_digest(),
            0xdff5_b21f_e790_7557,
            "the maze's rows changed: append, never edit"
        );
    }

    /// The maze's numbers, printed for the docs and the pins above:
    /// `cargo test --release maze_numbers -- --ignored --nocapture`.
    #[test]
    #[ignore = "prints the maze's measured numbers"]
    fn maze_numbers() {
        let terrain = Terrain::new();
        let all = placements(&terrain);
        for (name, anomalies, plugs) in [
            ("before", before_maze(&all), &[][..]),
            ("after", &all[..], PLUGS),
        ] {
            let grid = Grid::new(&terrain, anomalies, plugs);
            for (pair, ways, straight) in pairs(&grid) {
                println!(
                    "{name} {pair}: {} ways, best {:.3} of the straight line, {ways:.0?}",
                    ways.len(),
                    ways.first().map_or(f32::INFINITY, |w| w / straight)
                );
            }
            for (line_name, line) in [
                ("marked road", in_the_zone(&marked_road())),
                ("Chapter 4 track", in_the_zone(chapter_four_track())),
            ] {
                println!(
                    "{name} {line_name} longest open {:.1} m",
                    longest_open(&terrain, &line, anomalies, plugs)
                );
            }
        }
        let before = Grid::new(&terrain, before_maze(&all), &[]);
        let after = Grid::new(&terrain, &all, PLUGS);
        let gate = places()[0].1[0];
        let (was, is) = (
            before.reached(before.snap(gate)),
            after.reached(after.snap(gate)),
        );
        let sealed = (0..was.len())
            .filter(|&cell| was[cell] && after.open[cell] && !is[cell])
            .count();
        println!("sealed {:.0} m²", sealed as f32 * CELL_AREA);
        println!("maze rows {} digest {:#x}", MAZE_ROWS, maze_digest());
    }
}
