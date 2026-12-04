//! The anomaly scatter's offline bake (design 6 of the anomaly series): a
//! jittered 8 m lattice over the playable Zone, each spot either excluded,
//! for one reason, or scored for each anomaly kind whose rule it meets. It
//! reads the world as the game builds it (`world::Ground`, the marked
//! routes, the existing rows, the railway and the frozen pylon line), then
//! chooses the appended rows from the candidates (`select`) and writes them
//! as the game's table, `scatter/rows.rs`. Nothing here runs in the game.
//!
//! ```text
//! cargo test --release bake_scatter -- --ignored --nocapture
//! python3 tools/plot_scatter_overlay.py --scale 2
//! ```
//!
//! Files land beside the world dumps (`crate::dump::out_dir`):
//! `scatter_lattice.csv` (every spot and its verdict),
//! `scatter_candidates.csv` (every kind a legal spot suits, with its score
//! and, for lightning, the candidate it would pair with) and `scatter.json`
//! (every row, the routes and the sites, for the overlay). The table is only
//! ever appended to: the bake refuses to write rows that do not begin with
//! the committed ones.

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use bevy::prelude::*;

use super::anomalies::{AnomalyKind, placements};
use super::footprint::Footprint;
use super::markers::marked_road;
use super::scatter::{FIRST, ScatterRow};
use crate::dump::write_csv;
use crate::world::{
    Ground, PYLON_LINE, PylonLine, RAILWAY, TERRAIN_HALF_SIZE, Terrain, chapter_four_track,
    crater_ramp, grade, in_yard, in_zone, lattice_hash, metal_distance, near_site,
    polyline_distance, quarry_ramp, zone_footprints,
};

/// The lattice's cell, and how far a spot strays from its cell's middle, as
/// a fraction of the cell either way.
const CELL: f32 = 8.0;
const JITTER: f32 = 0.4;
const SEED: u32 = 0x5CA7_7E12;

/// Hard exclusions, in meters: either side of the marked routes, around the
/// rows already placed, off the Perimeter wall's foot, and out of the
/// mist's thick band along the map's edges (its last ~200 m).
const ROUTE_CLEARANCE: f32 = 15.0;
const ROW_CLEARANCE: f32 = 30.0;
const WALL_CLEARANCE: f32 = 10.0;
const MIST_BAND: f32 = 200.0;

/// Wood shallower than this is open ground.
pub(crate) const OPEN: f32 = 0.3;
/// The ring of samples a dip or a saddle is judged by, in meters out.
const RING: f32 = 6.0;
/// A jelly's spot lies this far below the ring's mean, at least.
const JELLY_DIP: f32 = 0.4;
/// A grinder's choke: within this of a road's middle line, and free across
/// it less than `GRINDER_GAP` between footprints and steeper banks.
const GRINDER_ROAD: f32 = 6.0;
const GRINDER_GAP: f32 = 14.0;
const STEEP: f32 = 0.35;
/// Flat enough for a bald or a ghost, and for a heat patch.
const BALD_GRADE: f32 = 0.05;
pub(crate) const HEAT_GRADE: f32 = 0.08;
/// A ghost keeps within this of a site.
const GHOST_REACH: f32 = 40.0;
/// Lightning wants wet ground near the railway or metal.
const LIGHTNING_WET: f32 = 0.5;
pub(crate) const LIGHTNING_REACH: f32 = 25.0;
/// A lightning pair's poles stand this far apart.
const PAIR_SPAN: (f32, f32) = (8.0, 14.0);
/// A heat patch keeps this far from water, on ground no wetter than this.
const HEAT_WATER: f32 = 40.0;
pub(crate) const HEAT_WET: f32 = 0.25;
/// Fluff drifts this far either side of the railway or the pylon line,
/// best at `FLUFF_BEST`.
const FLUFF_BAND: (f32, f32) = (4.0, 20.0);
const FLUFF_BEST: f32 = 10.0;

/// The kinds the lattice places. Cobwebs keep to dim interiors, which no
/// ground rule sees: they are picked by hand.
pub(crate) const LATTICE_KINDS: [AnomalyKind; 7] = [
    AnomalyKind::WitchsJelly,
    AnomalyKind::MeatGrinder,
    AnomalyKind::MosquitoBald,
    AnomalyKind::MerryGhost,
    AnomalyKind::Lightning,
    AnomalyKind::HeatPatch,
    AnomalyKind::BurningFluff,
];

/// What the bake reads of the world, built as the game builds it.
pub(crate) struct Inputs {
    pub terrain: Terrain,
    /// Chapter 1's marked road, Chapter 4's track and its quarry and crater
    /// ramps: the ways kept open.
    routes: [Vec<Vec2>; 4],
    /// The rows placed by hand (0–40), what and where.
    rows: Vec<(AnomalyKind, Vec2)>,
    pylons: PylonLine,
}

impl Inputs {
    pub(crate) fn new() -> Self {
        let terrain = Terrain::new();
        let rows = placements(&terrain)
            .iter()
            .take(usize::from(FIRST))
            .map(|row| (row.kind, row.at.xz()))
            .collect();
        Self {
            terrain,
            routes: [
                marked_road(),
                chapter_four_track().to_vec(),
                quarry_ramp(),
                crater_ramp(),
            ],
            rows,
            pylons: PYLON_LINE,
        }
    }

    /// The rows placed by hand, what and where.
    pub(crate) fn rows(&self) -> &[(AnomalyKind, Vec2)] {
        &self.rows
    }

    /// The ways kept open: the marked road, Chapter 4's track and its ramps.
    pub(crate) fn routes(&self) -> &[Vec<Vec2>] {
        &self.routes
    }
}

/// One spot of the lattice: its cell and where in it the spot strayed to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Spot {
    pub cell: IVec2,
    pub at: Vec2,
}

fn spot(cell: IVec2) -> Spot {
    let stray = |salt| (lattice_hash(cell.x, cell.y, SEED + salt) - 0.5) * 2.0 * JITTER * CELL;
    Spot {
        cell,
        at: (cell.as_vec2() + 0.5) * CELL + Vec2::new(stray(0), stray(1)),
    }
}

/// The spots of every cell overlapping `[min, max]`, row by row: the same
/// spot for a cell whatever the window.
pub(crate) fn lattice(min: Vec2, max: Vec2) -> impl Iterator<Item = Spot> {
    let (low, high) = (
        (min / CELL).floor().as_ivec2(),
        (max / CELL).ceil().as_ivec2(),
    );
    (low.y..high.y).flat_map(move |z| (low.x..high.x).map(move |x| spot(IVec2::new(x, z))))
}

/// The window the whole bake covers: the Zone inside the mist band.
pub(crate) fn zone_window() -> (Vec2, Vec2) {
    let edge = TERRAIN_HALF_SIZE - MIST_BAND;
    (
        Vec2::splat(-edge),
        Vec2::new(crate::world::PERIMETER_X, edge),
    )
}

/// Why no anomaly may lie on a spot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Exclusion {
    /// Harmont's side of the Perimeter, the wall's foot or the edge mist.
    Outside,
    Yard,
    Water,
    /// Within `ROUTE_CLEARANCE` of a marked route.
    Route,
    /// Within `ROW_CLEARANCE` of a row already placed.
    Row,
}

impl Exclusion {
    fn name(self) -> &'static str {
        match self {
            Self::Outside => "outside",
            Self::Yard => "yard",
            Self::Water => "water",
            Self::Route => "route",
            Self::Row => "row",
        }
    }
}

pub(crate) fn playable(at: Vec2) -> bool {
    at.abs().max_element() <= TERRAIN_HALF_SIZE - MIST_BAND
        && in_zone(at + Vec2::X * WALL_CLEARANCE)
}

/// The ground at `at`, or why no anomaly may lie there at all: off the
/// playable Zone, in the yard or in water.
pub(crate) fn open_ground(inputs: &Inputs, at: Vec2) -> Result<Ground, Exclusion> {
    if !playable(at) {
        return Err(Exclusion::Outside);
    }
    let ground = Ground::at(&inputs.terrain, at);
    if in_yard(at) || ground.base_mask > 0.0 {
        Err(Exclusion::Yard)
    } else if ground.water_depth > 0.0 {
        Err(Exclusion::Water)
    } else {
        Ok(ground)
    }
}

/// The ground at `at`, or why no anomaly of the scatter may lie there: open
/// ground (`open_ground`) off the marked routes and the hand-placed rows.
pub(crate) fn legal_ground(inputs: &Inputs, at: Vec2) -> Result<Ground, Exclusion> {
    let ground = open_ground(inputs, at)?;
    if inputs
        .routes
        .iter()
        .any(|route| polyline_distance(route, at) < ROUTE_CLEARANCE)
    {
        Err(Exclusion::Route)
    } else if inputs
        .rows
        .iter()
        .any(|(_, row)| row.distance(at) < ROW_CLEARANCE)
    {
        Err(Exclusion::Row)
    } else {
        Ok(ground)
    }
}

/// What the kind rules read of a legal spot.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Features {
    /// Rise over run of the rendered ground.
    pub grade: f32,
    /// How far the spot lies below the mean of the ring around it.
    pub dip: f32,
    /// How far the lower of two opposite ring points stands above the higher
    /// of the two across from them, on the axis where that is most: a gap
    /// between two mounds when positive.
    pub saddle: f32,
    pub wood: f32,
    pub wetness: f32,
    pub in_site: bool,
    /// Within `GHOST_REACH` of a site's footprint.
    pub near_site: bool,
    /// A site's footprint lies just south: shade at noon.
    pub shaded: bool,
    /// On a road's shoulder, off its carriageway.
    pub shoulder: bool,
    /// The narrowest free width across the spot, measured only within
    /// `GRINDER_ROAD` of a road's middle line.
    pub choke: Option<f32>,
    /// No water within `HEAT_WATER`, measured only where a heat patch could
    /// otherwise lie.
    pub far_from_water: bool,
    /// From the railway's and the pylon line's middle, and from metal.
    pub rail: f32,
    pub pylons: f32,
    pub metal: f32,
}

fn ring(radius: f32, count: usize) -> impl Iterator<Item = Vec2> {
    (0..count).map(move |i| Vec2::from_angle(TAU * i as f32 / count as f32) * radius)
}

/// The free width across `at` along `axis`, out to `GRINDER_GAP`.
fn free_width(terrain: &Terrain, at: Vec2, axis: Vec2) -> f32 {
    let free_side = |side: f32| {
        (1..GRINDER_GAP as i32)
            .map(|step| step as f32)
            .find(|&out| {
                let probe = at + axis * side * out;
                near_site(probe, 0.0) || grade(terrain, probe) > STEEP
            })
            .unwrap_or(GRINDER_GAP)
    };
    free_side(1.0) + free_side(-1.0)
}

fn far_from_water(terrain: &Terrain, at: Vec2) -> bool {
    (1..=4)
        .flat_map(|step| ring(HEAT_WATER * step as f32 / 4.0, 16))
        .all(|offset| terrain.water_depth_at(at.x + offset.x, at.y + offset.y) <= 0.0)
}

/// Measures a legal spot for the rules.
pub(crate) fn features(inputs: &Inputs, at: Vec2, ground: &Ground) -> Features {
    let terrain = &inputs.terrain;
    let rise: Vec<f32> = ring(RING, 8)
        .map(|offset| terrain.mesh_height_at(at + offset) - ground.height)
        .collect();
    let saddle = (0..4)
        .map(|k| rise[k].min(rise[k + 4]) - rise[(k + 2) % 8].max(rise[(k + 6) % 8]))
        .fold(f32::NEG_INFINITY, f32::max);
    let grade = grade(terrain, at);
    let wood = ground.wood;
    let choke = ground
        .road_distance
        .filter(|&distance| distance <= GRINDER_ROAD)
        .map(|_| {
            ring(1.0, 8)
                .take(4)
                .map(|axis| free_width(terrain, at, axis))
                .fold(f32::INFINITY, f32::min)
        });
    let heat_ground = grade < HEAT_GRADE && wood < OPEN && ground.wetness < HEAT_WET;
    Features {
        grade,
        dip: -rise.iter().sum::<f32>() / rise.len() as f32,
        saddle,
        wood,
        wetness: ground.wetness,
        in_site: ground.in_site,
        near_site: near_site(at, GHOST_REACH),
        shaded: near_site(at - Vec2::Y * RING, 0.0),
        shoulder: ground.road_distance.is_some() && ground.road_mask < 0.9,
        choke,
        far_from_water: heat_ground && far_from_water(terrain, at),
        rail: polyline_distance(&RAILWAY, at),
        pylons: inputs.pylons.distance(at),
        metal: metal_distance(at),
    }
}

fn bonus(yes: bool, weight: f32) -> f32 {
    if yes { weight } else { 0.0 }
}

/// How well a spot suits `kind`, higher better; `None` where its rule is not
/// met. Only a jelly lies in a site's footprint (a cellar, a pit).
pub(crate) fn score(kind: AnomalyKind, f: &Features) -> Option<f32> {
    if f.in_site && kind != AnomalyKind::WitchsJelly {
        return None;
    }
    let open = f.wood < OPEN;
    let flat = |limit: f32| (f.grade < limit).then(|| 1.0 - f.grade / limit);
    match kind {
        // A pit's floor and a choke's passage are walked, not a cliff's foot
        // or a bank.
        AnomalyKind::WitchsJelly => (f.dip >= JELLY_DIP && f.grade < STEEP)
            .then(|| f.dip + bonus(f.in_site, 1.0) + bonus(f.shoulder, 0.5)),
        AnomalyKind::MeatGrinder => f
            .choke
            .filter(|&width| width < GRINDER_GAP && f.grade < STEEP)
            .map(|width| 1.0 - width / GRINDER_GAP + bonus(f.shaded, 0.5)),
        AnomalyKind::MosquitoBald => flat(BALD_GRADE)
            .filter(|_| open)
            .map(|flat| flat + f.saddle.clamp(0.0, 1.0) + bonus(f.shoulder, 0.5)),
        AnomalyKind::MerryGhost => flat(BALD_GRADE).filter(|_| open && !f.shaded && f.near_site),
        AnomalyKind::Lightning => {
            let near = f.rail.min(f.metal);
            (f.wetness > LIGHTNING_WET && near <= LIGHTNING_REACH)
                .then(|| f.wetness + 1.0 - near / LIGHTNING_REACH)
        }
        AnomalyKind::HeatPatch => {
            flat(HEAT_GRADE).filter(|_| open && f.wetness < HEAT_WET && f.far_from_water)
        }
        AnomalyKind::BurningFluff => {
            let off = f.rail.min(f.pylons);
            (FLUFF_BAND.0..=FLUFF_BAND.1)
                .contains(&off)
                .then(|| 1.0 - (off - FLUFF_BEST).abs() / FLUFF_BEST)
        }
        _ => None,
    }
}

/// A spot a kind may take, how well it suits, and for lightning the
/// candidate (by its place in the list) it would pair with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Candidate {
    pub kind: AnomalyKind,
    pub at: Vec2,
    pub score: f32,
    pub partner: Option<usize>,
}

/// Gives each lightning candidate its best-scoring partner among the others
/// `PAIR_SPAN` away. The pairs chosen later are made reciprocal there.
pub(crate) fn pair_lightning(candidates: &mut [Candidate]) {
    let bolts: Vec<usize> = (0..candidates.len())
        .filter(|&i| candidates[i].kind == AnomalyKind::Lightning)
        .collect();
    for &i in &bolts {
        let at = candidates[i].at;
        candidates[i].partner = bolts
            .iter()
            .copied()
            .filter(|&j| {
                let span = at.distance(candidates[j].at);
                j != i && (PAIR_SPAN.0..=PAIR_SPAN.1).contains(&span)
            })
            .max_by(|&a, &b| candidates[a].score.total_cmp(&candidates[b].score));
    }
}

/// The lattice over `[min, max]`: each spot with its exclusion or, when
/// legal, what was measured of it (for a fallback ranking where a kind's rule
/// finds too few spots, and for the overlay); and the candidates of the
/// legal ones. Lightning without a partner is dropped: a bolt needs two poles.
pub(crate) struct Bake {
    pub spots: Vec<(Spot, Result<Features, Exclusion>)>,
    pub candidates: Vec<Candidate>,
}

pub(crate) fn bake(inputs: &Inputs, min: Vec2, max: Vec2) -> Bake {
    let mut spots = Vec::new();
    let mut candidates = Vec::new();
    for spot in lattice(min, max) {
        let verdict =
            legal_ground(inputs, spot.at).map(|ground| features(inputs, spot.at, &ground));
        if let Ok(measured) = &verdict {
            candidates.extend(LATTICE_KINDS.into_iter().filter_map(|kind| {
                score(kind, measured).map(|score| Candidate {
                    kind,
                    at: spot.at,
                    score,
                    partner: None,
                })
            }));
        }
        spots.push((spot, verdict));
    }
    pair_lightning(&mut candidates);
    let unpaired = |c: &Candidate| c.kind == AnomalyKind::Lightning && c.partner.is_none();
    if candidates.iter().any(unpaired) {
        candidates.retain(|c| !unpaired(c));
        pair_lightning(&mut candidates);
    }
    Bake { spots, candidates }
}

/// How many rows of each kind the first batch appends (design 6): 46, in
/// the order the kinds choose, the scarcest ground first.
pub(crate) const QUOTA: [(AnomalyKind, usize); 8] = [
    (AnomalyKind::SilverCobweb, 3),
    (AnomalyKind::Lightning, 6),
    (AnomalyKind::MeatGrinder, 4),
    (AnomalyKind::MerryGhost, 4),
    (AnomalyKind::BurningFluff, 6),
    (AnomalyKind::WitchsJelly, 8),
    (AnomalyKind::HeatPatch, 5),
    (AnomalyKind::MosquitoBald, 10),
];
/// Rows of one kind lie this far apart at least, and any two rows this far,
/// but for a lightning pair's two poles.
pub(crate) const SAME_KIND: f32 = 60.0;
pub(crate) const ANY_KIND: f32 = 20.0;
/// The batch spreads each kind's rows this far apart, so no one stretch of
/// ground takes a kind's whole quota; but lightning (its best pairs, by the
/// fallback) and the hand-picked cobwebs keep only `SAME_KIND`.
const SPREAD: f32 = 200.0;
/// A row's reach keeps this far from a marked route's middle line: the
/// road's bed (4.5 m either side) and a pace.
pub(crate) const ROUTE_BED: f32 = 5.0;
/// The corridor kept round every site's footprint, and the share of it the
/// batch may cover: the rest stays open, so no row shuts the only way in.
pub(crate) const CORRIDOR: f32 = 3.0;
pub(crate) const CORRIDOR_SHUT: f32 = 0.25;
/// The corridor is sampled every this many meters round a footprint.
const CORRIDOR_STEP: f32 = 2.0;

/// The cobwebs' dim interiors, picked by hand: walkable cells under a roof,
/// reached on foot from outside, in the colliders dump (`--dump-colliders`,
/// 2026-11-30; a pillar over 2 m above the ground overhead, none at body
/// height), each the most roofed such cell of its building: the old
/// factory's hall (30 m and more from the fluff by it), the plague
/// quarter's house and the brick factory's shed. Chapter 1's Garage keeps
/// its own.
const COBWEBS: [Vec2; 3] = [
    Vec2::new(150.5, 236.5),
    Vec2::new(415.7, 78.7),
    Vec2::new(29.1, 305.0),
];

/// How far `kind`'s reach at `at` stays from the nearest marked route's
/// middle line.
pub(crate) fn route_clearance(inputs: &Inputs, kind: AnomalyKind, at: Vec2) -> f32 {
    inputs
        .routes
        .iter()
        .map(|route| polyline_distance(route, at))
        .fold(f32::INFINITY, f32::min)
        - kind.radius()
}

/// How far `at` lies from `row`'s footprint middle: its centre, or for a
/// linked bolt the segment to its partner (`rows[0]` is placement `FIRST`).
fn from_footprint(rows: &[ScatterRow], row: &ScatterRow, at: Vec2) -> f32 {
    let partner = row
        .partner
        .and_then(|index| index.checked_sub(FIRST))
        .and_then(|i| rows.get(usize::from(i)));
    match partner {
        Some(other) => polyline_distance(&[row.at, other.at], at),
        None => row.at.distance(at),
    }
}

/// For every site, its middle and the share of the corridor round its
/// footprint that `rows` cover (`rows[0]` is placement `FIRST`).
pub(crate) fn corridor_shut(rows: &[ScatterRow]) -> Vec<(Vec2, f32)> {
    let half = CORRIDOR / 2.0;
    zone_footprints()
        .map(|(center, footprint)| {
            let radius = footprint + half;
            let count = ((TAU * radius / CORRIDOR_STEP).ceil() as usize).max(16);
            let shut = ring(radius, count)
                .filter(|&offset| {
                    rows.iter().any(|row| {
                        from_footprint(rows, row, center + offset) < row.kind.radius() + half
                    })
                })
                .count();
            (center, shut as f32 / count as f32)
        })
        .collect()
}

/// A kind the legal ground could not hold `wanted` rows of.
#[derive(Debug, PartialEq)]
pub(crate) struct Shortage {
    pub kind: AnomalyKind,
    pub wanted: usize,
    pub placed: usize,
}

/// Where a kind's rule finds too few spots, how well a legal spot still
/// suits it by the same features (design 6: "falls back to the
/// best-scoring legal candidates"). Lightning's wet ground lies 63 m and more
/// from the railway in this world: it ranks the wet ground by nearness to
/// the railway or metal, however far. The other kinds have no fallback.
pub(crate) fn fallback_score(kind: AnomalyKind, f: &Features) -> Option<f32> {
    let near = f.rail.min(f.metal);
    (kind == AnomalyKind::Lightning && !f.in_site && f.wetness > LIGHTNING_WET)
        .then(|| f.wetness + 1.0 - near / LIGHTNING_REACH)
}

/// A spot on the table's 0.1 m grid, so the rules judge what is written.
pub(crate) fn snap(at: Vec2) -> Vec2 {
    (at * 10.0).round() / 10.0
}

/// The spots `kind` may take, best first: its rule's candidates, then the
/// fallback's (cobwebs: the hand-picked interiors).
fn pool(baked: &Bake, kind: AnomalyKind) -> Vec<Vec2> {
    if kind == AnomalyKind::SilverCobweb {
        return COBWEBS.to_vec();
    }
    // Ties go by a hash of the spot, not by where it lies, so no side of
    // the map is favoured.
    let tie = |at: Vec2| lattice_hash(at.x.to_bits() as i32, at.y.to_bits() as i32, SEED + 2);
    let best_first = |mut spots: Vec<(Vec2, f32)>| {
        spots.sort_by(|a, b| (b.1.total_cmp(&a.1)).then(tie(a.0).total_cmp(&tie(b.0))));
        spots.into_iter().map(|(at, _)| snap(at))
    };
    let ruled = baked
        .candidates
        .iter()
        .filter(|c| c.kind == kind)
        .map(|c| (c.at, c.score));
    let fallback = baked.spots.iter().filter_map(|(spot, verdict)| {
        let features = verdict.as_ref().ok()?;
        fallback_score(kind, features).map(|score| (spot.at, score))
    });
    best_first(ruled.collect())
        .chain(best_first(fallback.collect()))
        .collect()
}

/// Whether `row` may join `chosen` (whose first is placement `FIRST`): on
/// legal ground, its reach off the routes' beds, spaced from every row but
/// its own partner, and every site's corridor left open.
fn fits(inputs: &Inputs, chosen: &[ScatterRow], row: ScatterRow) -> bool {
    let partner = row.partner.and_then(|index| index.checked_sub(FIRST));
    let spread = match row.kind {
        AnomalyKind::Lightning | AnomalyKind::SilverCobweb => SAME_KIND,
        _ => SPREAD,
    };
    let spaced = |kind: AnomalyKind, at: Vec2| {
        let least = if kind == row.kind {
            SAME_KIND
        } else {
            ANY_KIND
        };
        row.at.distance(at) >= least
    };
    let spread_from =
        |other: &ScatterRow| other.kind != row.kind || row.at.distance(other.at) >= spread;
    let corridor_reach = row.kind.radius() + CORRIDOR + PAIR_SPAN.1;
    inputs.rows.iter().all(|&(kind, at)| spaced(kind, at))
        && chosen.iter().enumerate().all(|(i, other)| {
            partner == Some(i as u16) || (spaced(other.kind, other.at) && spread_from(other))
        })
        && route_clearance(inputs, row.kind, row.at) >= ROUTE_BED
        && legal_ground(inputs, row.at).is_ok()
        && (!near_site(row.at, corridor_reach) || {
            let with: Vec<_> = chosen.iter().copied().chain([row]).collect();
            corridor_shut(&with)
                .iter()
                .all(|&(_, shut)| shut <= CORRIDOR_SHUT)
        })
}

/// The partner for a bolt's pole at `at`: the best spot of `spots`
/// `PAIR_SPAN` away that fits beside it, the bolt between them off the
/// routes' beds.
fn pair_for(
    inputs: &Inputs,
    chosen: &[ScatterRow],
    spots: &[Vec2],
    at: Vec2,
) -> Option<ScatterRow> {
    let (first, second) = (FIRST + chosen.len() as u16, FIRST + chosen.len() as u16 + 1);
    let pole = ScatterRow {
        kind: AnomalyKind::Lightning,
        at,
        partner: Some(second),
        radius: None,
    };
    let mut with = chosen.to_vec();
    with.push(pole);
    spots
        .iter()
        .filter(|other| (PAIR_SPAN.0..=PAIR_SPAN.1).contains(&at.distance(**other)))
        .map(|&other| ScatterRow {
            partner: Some(first),
            at: other,
            ..pole
        })
        .find(|other| {
            route_clearance(inputs, AnomalyKind::Lightning, (at + other.at) / 2.0) >= ROUTE_BED
                && fits(inputs, &with, *other)
        })
}

/// Chooses the batch from the bake: each kind its quota, in `quota`'s
/// order, best score first, keeping the spacing, the routes' beds and the
/// sites' corridors; lightning in linked pairs. Sorted by kind, then west to
/// east, its partners as placement indices from `FIRST`.
pub(crate) fn select(
    inputs: &Inputs,
    baked: &Bake,
    quota: &[(AnomalyKind, usize)],
) -> Result<Vec<ScatterRow>, Shortage> {
    let mut chosen: Vec<ScatterRow> = Vec::new();
    for &(kind, wanted) in quota {
        let spots = pool(baked, kind);
        let mut placed = 0;
        for &at in &spots {
            if placed >= wanted {
                break;
            }
            let lone = ScatterRow {
                kind,
                at,
                partner: None,
                radius: None,
            };
            if kind != AnomalyKind::Lightning {
                if fits(inputs, &chosen, lone) {
                    chosen.push(lone);
                    placed += 1;
                }
                continue;
            }
            let pole = ScatterRow {
                partner: Some(FIRST + chosen.len() as u16 + 1),
                ..lone
            };
            if !fits(inputs, &chosen, pole) {
                continue;
            }
            if let Some(other) = pair_for(inputs, &chosen, &spots, at) {
                chosen.extend([pole, other]);
                placed += 2;
            }
        }
        if placed < wanted {
            return Err(Shortage {
                kind,
                wanted,
                placed,
            });
        }
    }
    Ok(sorted(chosen))
}

/// The batch by kind, then west to east, its partners renumbered to match.
fn sorted(chosen: Vec<ScatterRow>) -> Vec<ScatterRow> {
    let mut order: Vec<usize> = (0..chosen.len()).collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (chosen[a], chosen[b]);
        (a.kind as u32)
            .cmp(&(b.kind as u32))
            .then(a.at.x.total_cmp(&b.at.x))
            .then(a.at.y.total_cmp(&b.at.y))
    });
    let mut place = vec![0; chosen.len()];
    for (new, &old) in order.iter().enumerate() {
        place[old] = new;
    }
    order
        .iter()
        .map(|&old| ScatterRow {
            partner: chosen[old]
                .partner
                .map(|index| FIRST + place[usize::from(index - FIRST)] as u16),
            ..chosen[old]
        })
        .collect()
}

/// A digest of the spots' cells and places, to see a lattice never moves.
pub(crate) fn digest(spots: impl IntoIterator<Item = Spot>) -> u64 {
    spots.into_iter().fold(0xcbf2_9ce4_8422_2325, |hash, spot| {
        [
            spot.cell.x as u32,
            spot.cell.y as u32,
            spot.at.x.to_bits(),
            spot.at.y.to_bits(),
        ]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .fold(hash, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
    })
}

/// Every row (hand-placed and appended) with its footprint (`footprints`,
/// in save order; a row past them a disc of its kind's radius) and outline,
/// the marked routes and the sites' footprints, for
/// `tools/plot_scatter_overlay.py`.
pub(crate) fn overlay_json(
    inputs: &Inputs,
    rows: &[ScatterRow],
    footprints: &[Footprint],
) -> String {
    let points = |line: &[Vec2]| {
        let pairs: Vec<_> = line
            .iter()
            .map(|at| format!("[{:.1},{:.1}]", at.x, at.y))
            .collect();
        format!("[{}]", pairs.join(","))
    };
    let row = |index: usize, kind: AnomalyKind, at: Vec2, partner: Option<u16>| {
        let footprint = footprints
            .get(index)
            .copied()
            .unwrap_or(Footprint::round(kind.radius()));
        let outline: Vec<Vec2> = footprint
            .outline(OVERLAY_OUTLINE)
            .into_iter()
            .map(|point| at + point)
            .collect();
        let partner = partner.map_or("null".into(), |p| p.to_string());
        format!(
            "{{\"index\":{index},\"kind\":\"{kind:?}\",\"x\":{:.1},\"z\":{:.1},\
             \"radius\":{:.2},\"extent\":{:.2},\"outline\":{},\"partner\":{partner},\
             \"batch\":{}}}",
            at.x,
            at.y,
            footprint.radius,
            footprint.extent(),
            points(&outline),
            u8::from(index >= usize::from(FIRST)),
        )
    };
    let hand = inputs
        .rows
        .iter()
        .enumerate()
        .map(|(i, &(kind, at))| row(i, kind, at, None));
    let appended = rows
        .iter()
        .enumerate()
        .map(|(i, r)| row(usize::from(FIRST) + i, r.kind, r.at, r.partner));
    let all: Vec<_> = hand.chain(appended).collect();
    let names = ["marked_road", "chapter_four", "quarry_ramp", "crater_ramp"];
    let routes: Vec<_> = names
        .iter()
        .zip(&inputs.routes)
        .map(|(name, route)| format!("\"{name}\":{}", points(route)))
        .collect();
    let sites: Vec<_> = zone_footprints()
        .map(|(at, radius)| format!("[{:.1},{:.1},{:.1}]", at.x, at.y, radius))
        .collect();
    let (min, max) = zone_window();
    format!(
        "{{\"source\":\"{}\",\"window\":[{},{},{},{}],\"rows\":[{}],\
         \"routes\":{{{}}},\"sites\":[{}]}}\n",
        crate::dump::source(),
        min.x,
        min.y,
        max.x,
        max.y,
        all.join(","),
        routes.join(","),
        sites.join(",")
    )
}

/// Points each row's outline is drawn with on the overlay.
const OVERLAY_OUTLINE: usize = 48;

#[cfg(test)]
mod tests {
    use super::super::footprint::FOOTPRINTS;
    use super::super::scatter::SCATTER;
    use super::*;
    use crate::world::SWAMP;

    fn ideal() -> Features {
        Features {
            grade: 0.01,
            dip: 0.0,
            saddle: 0.0,
            wood: 0.0,
            wetness: 0.0,
            in_site: false,
            near_site: false,
            shaded: false,
            shoulder: false,
            choke: None,
            far_from_water: true,
            rail: 500.0,
            pylons: 500.0,
            metal: 500.0,
        }
    }

    fn suits(kind: AnomalyKind, features: Features) -> bool {
        score(kind, &features).is_some()
    }

    const FEATURE_COLUMNS: &str = "grade,dip,saddle,wood,wetness,in_site,near_site,shaded,\
                                   shoulder,choke,far_from_water,rail,pylons,metal";

    /// A legal spot's features as CSV columns, in `FEATURE_COLUMNS` order;
    /// a measure not taken is left empty.
    fn feature_columns(f: &Features) -> String {
        let flag = |b: bool| u8::from(b).to_string();
        let choke = f.choke.map_or(String::new(), |w| format!("{w:.2}"));
        format!(
            "{:.4},{:.3},{:.3},{:.3},{:.3},{},{},{},{},{choke},{},{:.2},{:.2},{:.2}",
            f.grade,
            f.dip,
            f.saddle,
            f.wood,
            f.wetness,
            flag(f.in_site),
            flag(f.near_site),
            flag(f.shaded),
            flag(f.shoulder),
            flag(f.far_from_water),
            f.rail,
            f.pylons,
            f.metal,
        )
    }

    #[test]
    fn the_csv_names_every_feature_column() {
        let columns = FEATURE_COLUMNS.split(',').count();
        assert_eq!(feature_columns(&ideal()).split(',').count(), columns);
        assert_eq!(columns, 14);
    }

    #[test]
    fn the_lattice_strays_within_its_cells_and_never_moves() {
        let window = (Vec2::new(-104.0, -40.0), Vec2::new(-40.0, 24.0));
        let spots: Vec<_> = lattice(window.0, window.1).collect();
        assert_eq!(spots.len(), 64);
        for spot in &spots {
            let middle = (spot.cell.as_vec2() + 0.5) * CELL;
            assert!((spot.at - middle).abs().max_element() <= JITTER * CELL);
        }
        let again: Vec<_> = lattice(window.0 - CELL, window.1).collect();
        assert!(spots.iter().all(|spot| again.contains(spot)));
        assert_eq!(digest(spots), 0x2d45_68d0_f761_a933);
    }

    #[test]
    fn only_dry_playable_zone_ground_is_legal() {
        let inputs = Inputs::new();
        let verdict = |at: Vec2| legal_ground(&inputs, at).err();
        let wall = crate::world::PERIMETER_X;
        assert_eq!(
            verdict(Vec2::new(wall + 20.0, 300.0)),
            Some(Exclusion::Outside)
        );
        assert_eq!(
            verdict(Vec2::new(wall - 5.0, 300.0)),
            Some(Exclusion::Outside)
        );
        let edge = TERRAIN_HALF_SIZE - 50.0;
        assert_eq!(verdict(Vec2::new(-edge, 0.0)), Some(Exclusion::Outside));
        let base = Vec2::from(crate::world::BASE);
        assert!(verdict(base).is_some());
        let pool = lattice(SWAMP - 60.0, SWAMP + 60.0)
            .map(|spot| spot.at)
            .find(|at| inputs.terrain.water_depth_at(at.x, at.y) > 0.0)
            .expect("the marsh holds pools");
        assert_eq!(verdict(pool), Some(Exclusion::Water));
    }

    #[test]
    fn the_marked_routes_and_the_existing_rows_keep_clear() {
        let inputs = Inputs::new();
        let verdict = |at: Vec2| legal_ground(&inputs, at).err();
        let off_every_route = |at: Vec2| {
            inputs
                .routes
                .iter()
                .all(|route| polyline_distance(route, at) > ROUTE_CLEARANCE)
        };
        for route in &inputs.routes {
            // From the middle on, the first leg whose 18 m side is clear of
            // every route (the crater road's laps lie close together).
            let (middle, across) = route[route.len() / 2..]
                .windows(2)
                .map(|pair| {
                    (
                        (pair[0] + pair[1]) / 2.0,
                        (pair[1] - pair[0]).normalize().perp(),
                    )
                })
                .find(|&(middle, across)| off_every_route(middle + across * 18.0))
                .expect("a leg with open ground beside it");
            assert_eq!(verdict(middle), Some(Exclusion::Route));
            assert_eq!(verdict(middle + across * 12.0), Some(Exclusion::Route));
            assert_ne!(verdict(middle + across * 18.0), Some(Exclusion::Route));
        }
        let lone = inputs
            .rows
            .iter()
            .map(|&(_, row)| row)
            .filter(|&row| {
                inputs
                    .routes
                    .iter()
                    .all(|route| polyline_distance(route, row) > ROUTE_CLEARANCE + 5.0)
            })
            .find(|&row| legal_ground(&inputs, row + Vec2::X * 40.0).is_ok())
            .expect("a row off the routes, on legal ground");
        assert_eq!(verdict(lone + Vec2::X * 20.0), Some(Exclusion::Row));
        assert!(verdict(lone + Vec2::X * 40.0).is_none());
    }

    #[test]
    fn a_site_footprint_suits_only_a_jelly() {
        let cellar = Features {
            in_site: true,
            dip: 1.0,
            near_site: true,
            ..ideal()
        };
        let suited: Vec<_> = LATTICE_KINDS
            .into_iter()
            .filter(|&kind| suits(kind, cellar))
            .collect();
        assert_eq!(suited, [AnomalyKind::WitchsJelly]);
    }

    #[test]
    fn each_rule_reads_its_own_ground() {
        use AnomalyKind::*;
        let with = |change: fn(&mut Features)| {
            let mut features = ideal();
            change(&mut features);
            features
        };
        assert!(!suits(WitchsJelly, with(|f| f.dip = 0.39)));
        assert!(suits(WitchsJelly, with(|f| f.dip = 0.41)));
        assert!(!suits(
            WitchsJelly,
            with(|f| (f.dip, f.grade) = (0.41, 0.4))
        ));
        assert!(suits(MosquitoBald, ideal()));
        assert!(!suits(MosquitoBald, with(|f| f.grade = 0.06)));
        assert!(!suits(MosquitoBald, with(|f| f.wood = 0.5)));
        assert!(
            score(MosquitoBald, &with(|f| f.saddle = 0.5)) > score(MosquitoBald, &ideal()),
            "a gap between two mounds"
        );
        assert!(!suits(MeatGrinder, ideal()));
        assert!(suits(MeatGrinder, with(|f| f.choke = Some(13.0))));
        assert!(!suits(
            MeatGrinder,
            with(|f| (f.choke, f.grade) = (Some(13.0), 0.4))
        ));
        assert!(!suits(MeatGrinder, with(|f| f.choke = Some(15.0))));
        assert!(!suits(MerryGhost, ideal()));
        assert!(suits(MerryGhost, with(|f| f.near_site = true)));
        assert!(!suits(Lightning, with(|f| f.wetness = 0.9)));
        assert!(suits(
            Lightning,
            with(|f| (f.wetness, f.rail) = (0.9, 20.0))
        ));
        assert!(suits(
            Lightning,
            with(|f| (f.wetness, f.metal) = (0.9, 20.0))
        ));
        assert!(!suits(
            Lightning,
            with(|f| (f.wetness, f.rail) = (0.4, 20.0))
        ));
        assert!(suits(HeatPatch, with(|f| f.grade = 0.07)));
        assert!(!suits(HeatPatch, with(|f| f.far_from_water = false)));
        assert!(!suits(BurningFluff, ideal()));
        assert!(suits(BurningFluff, with(|f| f.rail = 10.0)));
        assert!(suits(BurningFluff, with(|f| f.pylons = 6.0)));
        assert!(!suits(BurningFluff, with(|f| f.pylons = 2.0)));
        assert!(!suits(SilverCobweb, ideal()), "cobwebs are picked by hand");
    }

    #[test]
    fn lightning_pairs_with_the_best_candidate_8_to_14_m_away() {
        let bolt = |x: f32, score: f32| Candidate {
            kind: AnomalyKind::Lightning,
            at: Vec2::new(x, 0.0),
            score,
            partner: None,
        };
        let mut candidates = [
            bolt(0.0, 1.0),
            bolt(4.0, 2.0),
            bolt(10.0, 0.5),
            bolt(13.0, 0.9),
            bolt(30.0, 1.0),
            Candidate {
                kind: AnomalyKind::MosquitoBald,
                ..bolt(11.0, 5.0)
            },
        ];
        pair_lightning(&mut candidates);
        assert_eq!(candidates[0].partner, Some(3));
        assert_eq!(candidates[4].partner, None);
        assert_eq!(candidates[5].partner, None);
    }

    #[test]
    fn a_bake_scores_only_legal_spots_and_pairs_every_bolt() {
        let inputs = Inputs::new();
        let (min, max) = (Vec2::new(-264.0, -104.0), Vec2::new(-200.0, -40.0));
        let baked = bake(&inputs, min, max);
        assert_eq!(baked.spots.len(), 64);
        let legal: Vec<_> = baked
            .spots
            .iter()
            .filter(|(_, verdict)| verdict.is_ok())
            .map(|(spot, _)| spot.at)
            .collect();
        for candidate in &baked.candidates {
            assert!(legal.contains(&candidate.at), "{candidate:?}");
            if candidate.kind == AnomalyKind::Lightning {
                let partner = baked.candidates[candidate.partner.expect("paired")];
                let span = candidate.at.distance(partner.at);
                assert!((PAIR_SPAN.0..=PAIR_SPAN.1).contains(&span));
            }
        }
    }

    /// A bake of the window round `at`, `half` metres either way.
    fn bake_round(inputs: &Inputs, at: Vec2, half: f32) -> Bake {
        bake(inputs, at - half, at + half)
    }

    #[test]
    fn a_kind_short_of_legal_ground_fails_the_batch() {
        let inputs = Inputs::new();
        // 64 m square holds at most one grinder 60 m from another, if any.
        let baked = bake_round(&inputs, Vec2::new(-232.0, -72.0), 32.0);
        let shortage = select(&inputs, &baked, &[(AnomalyKind::MeatGrinder, 4)])
            .expect_err("four grinders cannot fit");
        assert_eq!(shortage.kind, AnomalyKind::MeatGrinder);
        assert_eq!(shortage.wanted, 4);
        assert!(shortage.placed < 4);
    }

    #[test]
    fn a_selection_keeps_its_spacing_and_the_best_spots() {
        let inputs = Inputs::new();
        let baked = bake_round(&inputs, Vec2::new(-232.0, -72.0), 160.0);
        let quota = [(AnomalyKind::HeatPatch, 2), (AnomalyKind::MosquitoBald, 3)];
        let rows = select(&inputs, &baked, &quota).expect("room for five");
        assert_eq!(rows.len(), 5);
        for (i, a) in rows.iter().enumerate() {
            assert!(legal_ground(&inputs, a.at).is_ok());
            for b in &rows[i + 1..] {
                let least = if a.kind == b.kind { SPREAD } else { ANY_KIND };
                assert!(a.at.distance(b.at) >= least, "{a:?} {b:?}");
            }
        }
        let best_heat = baked
            .candidates
            .iter()
            .filter(|c| c.kind == AnomalyKind::HeatPatch)
            .filter(|c| route_clearance(&inputs, c.kind, c.at) >= ROUTE_BED)
            .max_by(|a, b| a.score.total_cmp(&b.score))
            .expect("heat ground");
        let rounded = (best_heat.at * 10.0).round() / 10.0;
        assert!(
            rows.iter().any(|row| row.at == rounded),
            "the best heat spot"
        );
    }

    #[test]
    fn lightning_falls_back_to_the_wet_ground_nearest_metal_in_linked_pairs() {
        let inputs = Inputs::new();
        // The marsh: wet, far from the railway, so no candidate by the rule.
        let baked = bake_round(&inputs, crate::world::SWAMP, 120.0);
        assert!(
            !baked
                .candidates
                .iter()
                .any(|c| c.kind == AnomalyKind::Lightning)
        );
        let rows = select(&inputs, &baked, &[(AnomalyKind::Lightning, 2)])
            .expect("a pair by the fallback");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].partner, Some(FIRST + 1));
        assert_eq!(rows[1].partner, Some(FIRST));
        let span = rows[0].at.distance(rows[1].at);
        assert!((PAIR_SPAN.0..=PAIR_SPAN.1).contains(&span), "{span}");
        for row in &rows {
            let ground = legal_ground(&inputs, row.at).expect("legal");
            assert!(ground.wetness > LIGHTNING_WET, "{row:?} is wet");
        }
    }

    #[test]
    fn a_row_s_reach_keeps_off_the_routes_bed() {
        let inputs = Inputs::new();
        let road = &inputs.routes[0];
        let (a, b) = (road[road.len() / 2], road[road.len() / 2 + 1]);
        let across = (b - a).normalize().perp();
        let beside = (a + b) / 2.0 + across * 16.0;
        let heat = route_clearance(&inputs, AnomalyKind::HeatPatch, beside);
        let jelly = route_clearance(&inputs, AnomalyKind::WitchsJelly, beside);
        assert!((heat - (16.0 - 12.0)).abs() < 0.5, "{heat}");
        assert!((jelly - (16.0 - 1.6)).abs() < 0.5, "{jelly}");
    }

    #[test]
    fn a_row_across_a_site_s_corridor_shuts_part_of_it() {
        let (center, radius) = zone_footprints()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .expect("a site");
        let edge = center + Vec2::X * (radius + CORRIDOR / 2.0);
        let shut = |rows: &[ScatterRow]| {
            corridor_shut(rows)
                .into_iter()
                .find(|(at, _)| *at == center)
                .map(|(_, shut)| shut)
                .expect("the site")
        };
        assert_eq!(shut(&[]), 0.0);
        let bald = ScatterRow {
            kind: AnomalyKind::MosquitoBald,
            at: edge,
            partner: None,
            radius: None,
        };
        let one = shut(&[bald]);
        assert!(one > 0.0 && one < CORRIDOR_SHUT, "{one}");
        let heat = ScatterRow {
            kind: AnomalyKind::HeatPatch,
            ..bald
        };
        assert!(shut(&[heat]) > one, "a wider reach shuts more");
    }

    /// The full bake: `cargo test --release bake_scatter -- --ignored --nocapture`.
    #[test]
    #[ignore = "bakes the anomaly scatter's candidates for the map overlay"]
    fn bake_scatter() {
        let inputs = Inputs::new();
        // The fluff follows the alignment DressingLab reads: refuse to bake
        // on a frozen line its own rule would no longer choose.
        assert_eq!(PylonLine::choose(&inputs.terrain), inputs.pylons);
        let (min, max) = zone_window();
        let baked = bake(&inputs, min, max);

        let lattice_rows: Vec<_> = baked
            .spots
            .iter()
            .map(|(spot, verdict)| {
                let (cell, at) = (spot.cell, spot.at);
                let measured = verdict.as_ref().map_or_else(
                    |exclusion| format!("{}{}", exclusion.name(), ",".repeat(14)),
                    |f| format!("legal,{}", feature_columns(f)),
                );
                format!("{},{},{:.3},{:.3},{measured}", cell.x, cell.y, at.x, at.y)
            })
            .collect();
        let lattice_path = write_csv(
            "scatter_lattice.csv",
            &format!("ix,iz,x,z,verdict,{FEATURE_COLUMNS}"),
            &lattice_rows,
        );
        let candidate_rows: Vec<_> = baked
            .candidates
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let partner = c.partner.map_or(String::new(), |p| p.to_string());
                format!(
                    "{i},{:?},{:.3},{:.3},{:.4},{partner}",
                    c.kind, c.at.x, c.at.y, c.score
                )
            })
            .collect();
        let candidate_path = write_csv(
            "scatter_candidates.csv",
            "candidate,kind,x,z,score,partner",
            &candidate_rows,
        );

        let mut verdicts = BTreeMap::new();
        for (_, verdict) in &baked.spots {
            let name = verdict.as_ref().map_or_else(|e| e.name(), |_| "legal");
            *verdicts.entry(name).or_insert(0) += 1;
        }
        println!("spots by verdict: {verdicts:?}");
        for kind in LATTICE_KINDS {
            let count = baked.candidates.iter().filter(|c| c.kind == kind).count();
            println!("{kind:?}: {count} candidates");
        }
        println!(
            "lattice digest {:016x}; pylon line {:?}",
            digest(baked.spots.iter().map(|(spot, _)| *spot)),
            inputs.pylons
        );
        println!(
            "wrote {} and {}",
            lattice_path.display(),
            candidate_path.display()
        );

        let mut rows = select(&inputs, &baked, &QUOTA).unwrap_or_else(|shortage| {
            panic!("the legal ground cannot hold the batch: {shortage:?}")
        });
        // The maze's walls follow the first batch (`maze.rs`).
        rows.extend(super::super::maze::batch(&inputs));
        // The saturation follows the walls (`saturation.rs`).
        rows.extend(super::super::saturation::batch(&inputs, &baked));
        // The save keys anomalies by index: a bake may only append.
        // The saturation's block (`saturation.rs`) is the one part still free.
        let kept = usize::from(super::super::scatter::SATURATION_FIRST - FIRST);
        assert!(
            rows.starts_with(&SCATTER[..kept]),
            "this bake would move committed rows: append a new batch or migrate the save"
        );
        let table = concat!(env!("CARGO_MANIFEST_DIR"), "/src/zone/scatter/rows.rs");
        std::fs::write(table, rows_source(&inputs, &rows)).expect("write the scatter table");
        let overlay = crate::dump::out_dir().join("scatter.json");
        std::fs::write(&overlay, overlay_json(&inputs, &rows, FOOTPRINTS))
            .expect("write the overlay");
        println!("wrote {table} and {}", overlay.display());
    }

    /// The generated table: one row a line, each under a note of its ground.
    fn rows_source(inputs: &Inputs, rows: &[ScatterRow]) -> String {
        let mut text = String::from(
            "// Generated by `bake_scatter` (src/zone/bake.rs); do not edit by hand.\n\
             // The save keys anomalies by index: a later bake may only append.\n&[\n",
        );
        for (i, row) in rows.iter().enumerate() {
            // Open ground: a maze wall's row may cross a route (`maze.rs`).
            let note = match open_ground(inputs, row.at) {
                Ok(ground) => {
                    let f = features(inputs, row.at, &ground);
                    format!(
                        "grade {:.3}, wetness {:.2}, {:.0} m from the railway, {:.0} m from metal{}",
                        f.grade,
                        f.wetness,
                        f.rail,
                        f.metal,
                        if f.in_site { ", in a site" } else { "" }
                    )
                }
                Err(exclusion) => exclusion.name().to_string(),
            };
            let link = row
                .partner
                .map_or(String::new(), |partner| format!(".linked({partner})"));
            let sized = row
                .radius
                .map_or(String::new(), |radius| format!(".sized({radius:.2})"));
            text.push_str(&format!(
                "    // {}: {note}\n    ScatterRow::new({:?}, {:.1}, {:.1}){link}{sized},\n",
                usize::from(FIRST) + i,
                row.kind,
                row.at.x,
                row.at.y
            ));
        }
        text.push_str("]\n");
        text
    }
}
