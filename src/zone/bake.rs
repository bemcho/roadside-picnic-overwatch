//! The anomaly scatter's offline bake (design 6 of the anomaly series): a
//! jittered 8 m lattice over the playable Zone, each spot either excluded,
//! for one reason, or scored for each anomaly kind whose rule it meets. It
//! reads the world as the game builds it (`world::Ground`, the marked
//! routes, the existing rows, the railway and the frozen pylon line) and
//! writes two CSVs for the map overlay. Choosing the appended rows from these
//! candidates is the next step; nothing here runs in the game.
//!
//! ```text
//! cargo test --release bake_scatter -- --ignored --nocapture
//! ```
//!
//! Files land beside the world dumps (`crate::dump::out_dir`):
//! `scatter_lattice.csv` (every spot and its verdict) and
//! `scatter_candidates.csv` (every kind a legal spot suits, with its score
//! and, for lightning, the candidate it would pair with).

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use bevy::prelude::*;

use super::anomalies::{AnomalyKind, placements};
use super::markers::marked_road;
use crate::dump::write_csv;
use crate::world::{
    Ground, PYLON_LINE, PylonLine, RAILWAY, TERRAIN_HALF_SIZE, Terrain, chapter_four_track, grade,
    in_yard, in_zone, lattice_hash, metal_distance, near_site, polyline_distance,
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
const OPEN: f32 = 0.3;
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
const HEAT_GRADE: f32 = 0.08;
/// A ghost keeps within this of a site.
const GHOST_REACH: f32 = 40.0;
/// Lightning wants wet ground near the railway or metal.
const LIGHTNING_WET: f32 = 0.5;
const LIGHTNING_REACH: f32 = 25.0;
/// A lightning pair's poles stand this far apart.
const PAIR_SPAN: (f32, f32) = (8.0, 14.0);
/// A heat patch keeps this far from water, on ground no wetter than this.
const HEAT_WATER: f32 = 40.0;
const HEAT_WET: f32 = 0.25;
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
    /// Chapter 1's marked road and Chapter 4's track: the ways kept open.
    routes: [Vec<Vec2>; 2],
    /// Where the rows already placed (0–40) lie.
    rows: Vec<Vec2>,
    pylons: PylonLine,
}

impl Inputs {
    pub(crate) fn new() -> Self {
        let terrain = Terrain::new();
        let rows = placements(&terrain).iter().map(|row| row.at.xz()).collect();
        Self {
            terrain,
            routes: [marked_road(), chapter_four_track().to_vec()],
            rows,
            pylons: PYLON_LINE,
        }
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

fn playable(at: Vec2) -> bool {
    at.abs().max_element() <= TERRAIN_HALF_SIZE - MIST_BAND
        && in_zone(at + Vec2::X * WALL_CLEARANCE)
}

/// The ground at `at`, or why no anomaly may lie there.
pub(crate) fn legal_ground(inputs: &Inputs, at: Vec2) -> Result<Ground, Exclusion> {
    if !playable(at) {
        return Err(Exclusion::Outside);
    }
    let ground = Ground::at(&inputs.terrain, at);
    if in_yard(at) || ground.base_mask > 0.0 {
        Err(Exclusion::Yard)
    } else if ground.water_depth > 0.0 {
        Err(Exclusion::Water)
    } else if inputs
        .routes
        .iter()
        .any(|route| polyline_distance(route, at) < ROUTE_CLEARANCE)
    {
        Err(Exclusion::Route)
    } else if inputs
        .rows
        .iter()
        .any(|row| row.distance(at) < ROW_CLEARANCE)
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
        AnomalyKind::WitchsJelly => {
            (f.dip >= JELLY_DIP).then(|| f.dip + bonus(f.in_site, 1.0) + bonus(f.shoulder, 0.5))
        }
        AnomalyKind::MeatGrinder => f
            .choke
            .filter(|&width| width < GRINDER_GAP)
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

#[cfg(test)]
mod tests {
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
        for route in &inputs.routes {
            let (a, b) = (route[route.len() / 2], route[route.len() / 2 + 1]);
            let across = (b - a).normalize().perp();
            let middle = (a + b) / 2.0;
            assert_eq!(verdict(middle), Some(Exclusion::Route));
            assert_eq!(verdict(middle + across * 12.0), Some(Exclusion::Route));
            assert_ne!(verdict(middle + across * 18.0), Some(Exclusion::Route));
        }
        let lone = inputs
            .rows
            .iter()
            .copied()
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
        assert!(suits(MosquitoBald, ideal()));
        assert!(!suits(MosquitoBald, with(|f| f.grade = 0.06)));
        assert!(!suits(MosquitoBald, with(|f| f.wood = 0.5)));
        assert!(
            score(MosquitoBald, &with(|f| f.saddle = 0.5)) > score(MosquitoBald, &ideal()),
            "a gap between two mounds"
        );
        assert!(!suits(MeatGrinder, ideal()));
        assert!(suits(MeatGrinder, with(|f| f.choke = Some(13.0))));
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
    }
}
