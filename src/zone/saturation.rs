//! The Zone's saturation (todo "Saturate the whole Zone", with the merry
//! ghosts, lightnings and shimmers that ride on it): a wide, even wave of rows
//! over the whole Zone off the way to the Sphere, appended after the maze's
//! walls (rows 153 on). Nothing here runs in the game.
//!
//! The bake's lattice (`bake.rs`) says which kinds each spot suits; this
//! module fills it in random-sequential order, one kind after another from the
//! scarcest ground, each row `.sized` by design (so the footprint bake only
//! wobbles and checks it, `footprint_bake.rs`):
//!
//! - **Ghosts** in four classes, round-robin: 0.5, 1, 2 and 4 times the usual
//!   3.5 m, each whirling the slower the bigger (`whirl_pace`). Unlike the
//!   first batch's ghosts they need no site nearby, only flat, sunlit, open
//!   ground.
//! - **Shimmers** 0.5 to 2.5 times the usual 6 m, log-uniform (`drift_pace`
//!   gives the speed from the size), on dry open flat ground, their swing
//!   (`shimmer_line`) kept off every marked route.
//! - **Lightning** in linked pairs on a road's shoulder (the railway's bed
//!   counts) and close to metal (user ruling 2026-12-04, replacing the wet
//!   ground of the first batch's fallback): both poles within
//!   `LIGHTNING_REACH` of metal, the bolt's middle nearest it, off the marked
//!   routes. Such ground is scarce: five pairs fit.
//! - **Jellies, heat patches and balds** by their own rules, sized like the
//!   first batch's (balds 3-7 times 4.5 m, heat and jellies 0.6-1.6).
//!   Grinders (on the railway's bed), fluff (by the rails and pylons) and
//!   cobwebs (dim interiors) keep to the first batch: their ground is road.
//!
//! A row joins only if its footprint (worst-case outline) keeps `GAP` m from
//! every other, `ROUTE_BED` and more off every marked route, clear of every
//! site and its corridor, off water, roads, the yard and the edge mist, off
//! the baked artifacts as the artifact bake asks, and off the **lanes**: the
//! ways the maze's pins found between the Perimeter, the Garage and the
//! Quarry (`pins::Grid::way_paths`), widened `LANE_HALF` either side, so the
//! saturation leaves every passing the walls left.
//!
//! ```text
//! cargo test --release bake_scatter -- --ignored --nocapture
//! ```

use std::f32::consts::TAU;

use bevy::prelude::*;

use super::anomalies::{AnomalyKind, Placement, placements};
use super::artifact_bake::{FOOTPRINT_GAP, LOOSE_FOOTPRINT_GAP};
use super::artifacts::ARTIFACTS;
use super::bake::{
    Bake, CORRIDOR, Features, Inputs, LIGHTNING_REACH, ROUTE_BED, playable, score, snap,
};
use super::footprint_bake::round;
use super::maze::PLUGS;
use super::maze::pins::{Grid, places};
use super::scatter::{SATURATION_FIRST, ScatterRow};
use super::tells::{DRIFT_REACH, shimmer_line};
use crate::world::{Ground, lattice_hash, near_site, polyline_distance};

const SEED: u32 = 0x5A70_2A7E;
/// Bare ground between two footprints at least, worst-case outlines: wide
/// enough to walk (the maze's grid reads 2 m and a body), and a kind's
/// neighbours of its own kind farther.
const GAP: f32 = 6.0;
const SAME_KIND_GAP: f32 = 12.0;
/// A footprint's outline wobbles to this share more than its mean radius.
const WOBBLE: f32 = 1.35;
/// A footprint keeps this much past `ROUTE_BED` off a marked route, and a
/// shimmer's swing this far off it.
const ROUTE_MARGIN: f32 = 4.0;
const SHIMMER_KEEP: f32 = 30.0;
/// A lane is kept clear this far either side of the way, in meters, on a
/// grid of `LANE_CELL`.
const LANE_HALF: f32 = 10.0;
const LANE_CELL: f32 = 4.0;
/// Ground is sampled this far apart over a footprint for water, roads and
/// the yard.
const SAMPLE: f32 = 4.0;
/// A lightning pair's poles keep this far from any other bolt.
const BOLT_SPREAD: f32 = 30.0;
/// The wave's rows, by their digest (`the_wave_never_moves`).
#[cfg(test)]
const WAVE_DIGEST: u64 = 10_097_906_852_005_434_977;
/// A bolt's footprint, worst case: its largest factor and the wobble.
const BOLT_REACH: f32 = 4.0 * 1.25 * WOBBLE;

/// The ghost classes, as multiples of the usual 3.5 m: small and quick to big
/// and slow.
pub(crate) const GHOST_CLASSES: [f32; 4] = [0.5, 1.0, 2.0, 4.0];

/// How many rows of each kind the wave appends, in the order the kinds
/// choose (the scarcest ground first); lightning counts pairs. A kind
/// short of room places what fits.
pub(crate) const WAVE: [(AnomalyKind, usize); 6] = [
    (AnomalyKind::Lightning, 5),
    (AnomalyKind::MerryGhost, 120),
    (AnomalyKind::CrawlingShimmer, 70),
    (AnomalyKind::WitchsJelly, 60),
    (AnomalyKind::HeatPatch, 100),
    (AnomalyKind::MosquitoBald, 260),
];

/// A row taken: where, how far its worst-case outline reaches, and for a
/// bolt the other pole.
#[derive(Clone, Copy)]
struct Taken {
    kind: AnomalyKind,
    at: Vec2,
    to: Option<Vec2>,
    reach: f32,
}

/// The kept-clear ways, on a coarse grid.
struct Lanes {
    min: Vec2,
    nx: usize,
    blocked: Vec<bool>,
}

impl Lanes {
    fn new(ways: &[Vec<Vec2>], min: Vec2, max: Vec2) -> Self {
        let size = ((max - min) / LANE_CELL).ceil().as_ivec2();
        let mut lanes = Self {
            min,
            nx: size.x as usize,
            blocked: vec![false; (size.x * size.y) as usize],
        };
        let steps = (LANE_HALF / LANE_CELL).ceil() as i32;
        for &point in ways.iter().flatten() {
            let cell = ((point - min) / LANE_CELL).floor().as_ivec2();
            for dz in -steps..=steps {
                for dx in -steps..=steps {
                    if ((dx * dx + dz * dz) as f32).sqrt() * LANE_CELL > LANE_HALF {
                        continue;
                    }
                    let at = cell + IVec2::new(dx, dz);
                    let index = (at.x >= 0 && at.y >= 0 && (at.x as usize) < lanes.nx)
                        .then(|| at.y as usize * lanes.nx + at.x as usize);
                    if let Some(slot) = index.and_then(|i| lanes.blocked.get_mut(i)) {
                        *slot = true;
                    }
                }
            }
        }
        lanes
    }

    fn holds(&self, at: Vec2) -> bool {
        let cell = ((at - self.min) / LANE_CELL).floor().as_ivec2();
        cell.x >= 0
            && cell.y >= 0
            && (cell.x as usize) < self.nx
            && self
                .blocked
                .get(cell.y as usize * self.nx + cell.x as usize)
                .copied()
                .unwrap_or(false)
    }
}

/// The ways between the Perimeter, the Garage and the Quarry on the game's
/// own grid with `rows` as walls, widened into lanes.
fn lanes(inputs: &Inputs, rows: &[Placement], min: Vec2, max: Vec2) -> Lanes {
    let grid = Grid::new(&inputs.terrain, rows, PLUGS);
    let places = places();
    let mut ways = Vec::new();
    for i in 0..places.len() {
        for j in i + 1..places.len() {
            let from: Vec<_> = places[i].1.iter().map(|&at| grid.snap(at)).collect();
            let to: Vec<_> = places[j].1.iter().map(|&at| grid.snap(at)).collect();
            ways.extend(
                grid.way_paths(&from, &to)
                    .into_iter()
                    .map(|(cells, _)| cells),
            );
        }
    }
    Lanes::new(&ways, min, max)
}

/// The spots `rows` may be taken from, and the world's say on each row.
struct Wave<'a> {
    inputs: &'a Inputs,
    lanes: Lanes,
    taken: Vec<Taken>,
}

/// A row's footprint at its worst: what its mean radius reaches.
fn reach(kind: AnomalyKind, radius: f32) -> f32 {
    radius * if round(kind) { 1.0 } else { WOBBLE }
}

/// Whether `kind` may lie on a spot of these features by the bake's own rule
/// for it; a ghost needs no site by (`GHOST_REACH` is the first batch's), a
/// shimmer dry, open, flat ground.
fn suits(kind: AnomalyKind, f: &Features) -> bool {
    if f.in_site {
        return false;
    }
    match kind {
        AnomalyKind::MerryGhost => score(
            kind,
            &Features {
                near_site: true,
                ..*f
            },
        )
        .is_some(),
        AnomalyKind::CrawlingShimmer => {
            f.grade < super::bake::HEAT_GRADE
                && f.wood < super::bake::OPEN
                && f.wetness < super::bake::HEAT_WET
        }
        AnomalyKind::Lightning => f.metal <= LIGHTNING_REACH,
        _ => score(kind, f).is_some(),
    }
}

/// The mean radius of the `n`th row of `kind`, `u` in [0, 1) a seeded roll.
/// Ghosts go by class, shimmers log-uniform in size, the others as the
/// first batch's kinds are sized.
fn radius(kind: AnomalyKind, n: usize, u: f32) -> Option<f32> {
    let usual = kind.radius();
    Some(match kind {
        AnomalyKind::MosquitoBald => usual * (3.0 + 4.0 * u),
        AnomalyKind::MerryGhost => usual * GHOST_CLASSES[n % GHOST_CLASSES.len()],
        AnomalyKind::CrawlingShimmer => {
            let (small, large) = (0.5_f32, 2.5_f32);
            usual * small * (large / small).powf(u)
        }
        AnomalyKind::HeatPatch | AnomalyKind::WitchsJelly => usual * (0.6 + u),
        _ => return None,
    })
}

impl Wave<'_> {
    /// Ground sampled over a disc of `reach` at `at`, and its rim: nothing
    /// there may be water, road, yard or outside the playable Zone.
    fn ground_ok(&self, at: Vec2, reach: f32, roads: bool) -> bool {
        let steps = (reach / SAMPLE).ceil() as i32;
        let spot = |p: Vec2| {
            playable(p) && {
                let ground = Ground::at(&self.inputs.terrain, p);
                ground.water_depth <= 0.0
                    && ground.base_mask <= 0.0
                    && (roads || ground.road_mask < 0.5)
            }
        };
        let rim = (0..16).all(|i| spot(at + Vec2::from_angle(TAU * i as f32 / 16.0) * reach));
        rim && (-steps..=steps).all(|dz| {
            (-steps..=steps).all(|dx| {
                let offset = Vec2::new(dx as f32, dz as f32) * SAMPLE;
                offset.length() >= reach || spot(at + offset)
            })
        })
    }

    /// The artifacts' room: a loose one 25 m, one a anomaly bred 1 m.
    fn artifacts_ok(at: Vec2, reach: f32) -> bool {
        ARTIFACTS.iter().all(|artifact| {
            let clear = if artifact.from.is_none() {
                LOOSE_FOOTPRINT_GAP
            } else {
                FOOTPRINT_GAP
            };
            artifact.at.distance(at) >= reach + clear
        })
    }

    /// Whether the lanes leave a footprint of `reach` at `at` alone.
    fn lanes_ok(&self, at: Vec2, reach: f32) -> bool {
        !self.lanes.holds(at)
            && [reach, reach / 2.0].iter().all(|&ring| {
                (0..12).all(|i| {
                    !self
                        .lanes
                        .holds(at + Vec2::from_angle(TAU * i as f32 / 12.0) * ring)
                })
            })
    }

    fn routes_ok(&self, at: Vec2, reach: f32, keep: f32) -> bool {
        self.inputs
            .routes()
            .iter()
            .all(|route| polyline_distance(route, at) >= reach + keep)
    }

    fn spaced(&self, kind: AnomalyKind, at: Vec2, to: Option<Vec2>, reach: f32) -> bool {
        let segment = |a: Vec2, b: Option<Vec2>, p: Vec2| match b {
            Some(b) => polyline_distance(&[a, b], p),
            None => a.distance(p),
        };
        self.taken.iter().all(|other| {
            let gap = if other.kind == kind {
                SAME_KIND_GAP
            } else {
                GAP
            };
            let apart = [at, to.unwrap_or(at)]
                .iter()
                .map(|&p| segment(other.at, other.to, p))
                .fold(f32::INFINITY, f32::min);
            apart >= other.reach + reach + gap
        })
    }

    /// A shimmer's swing, along its line, kept off every route.
    fn swing_ok(&self, at: Vec2, reach: f32) -> bool {
        let line = shimmer_line(SATURATION_FIRST, at);
        (-4..=4).all(|i| {
            let p = at + line * DRIFT_REACH * (i as f32 / 4.0);
            playable(p) && self.routes_ok(p, reach, SHIMMER_KEEP)
        })
    }

    /// Whether a footprint of `reach` may lie at `at` (a bolt's second pole
    /// at `to`).
    fn fits(&self, kind: AnomalyKind, at: Vec2, to: Option<Vec2>, reach: f32) -> bool {
        self.spaced(kind, at, to, reach)
            && self.routes_ok(at, reach, ROUTE_BED + ROUTE_MARGIN)
            && !near_site(
                at,
                if kind == AnomalyKind::Lightning {
                    // A bolt stands close by its metal; the site's corridor stays.
                    reach
                } else {
                    reach + CORRIDOR + GAP
                },
            )
            // A bolt stands on its road, which the lanes follow: the pins judge it.
            && (kind == AnomalyKind::Lightning || self.lanes_ok(at, reach))
            && Self::artifacts_ok(at, reach)
            && self.ground_ok(at, reach, kind == AnomalyKind::Lightning)
    }
}

/// The spots in a seeded order for `kind`.
fn shuffled(spots: &[(Vec2, Features)], kind: AnomalyKind) -> Vec<usize> {
    let key = |at: Vec2| {
        lattice_hash(
            at.x.to_bits() as i32,
            at.y.to_bits() as i32,
            SEED + kind as u32,
        )
    };
    let mut order: Vec<usize> = (0..spots.len()).collect();
    order.sort_by(|&a, &b| key(spots[a].0).total_cmp(&key(spots[b].0)));
    order
}

/// The wave's rows after the committed ones (rows 0-152, whatever the table
/// holds past them is regenerated), sorted by kind then west to east, a bolt's
/// partner as its placement index.
pub(crate) fn batch(inputs: &Inputs, baked: &Bake) -> Vec<ScatterRow> {
    let (min, max) = super::bake::zone_window();
    let before: Vec<_> = placements(&inputs.terrain)
        .into_iter()
        .take(usize::from(SATURATION_FIRST))
        .collect();
    let mut wave = Wave {
        inputs,
        lanes: lanes(inputs, &before, min, max),
        taken: before
            .iter()
            .map(|row| {
                let partner = row
                    .link
                    .and_then(|link| before.get(usize::from(link)))
                    .map(|other| other.at.xz());
                Taken {
                    kind: row.kind,
                    at: row.at.xz(),
                    to: partner,
                    reach: row.footprint().bound(),
                }
            })
            .collect(),
    };
    let spots: Vec<(Vec2, Features)> = baked
        .spots
        .iter()
        .filter_map(|(spot, verdict)| Some((snap(spot.at), *verdict.as_ref().ok()?)))
        .collect();
    let mut rows: Vec<ScatterRow> = Vec::new();
    for &(kind, wanted) in &WAVE {
        if kind == AnomalyKind::Lightning {
            pairs(&mut wave, &spots, wanted, &mut rows);
            continue;
        }
        let mut placed = 0;
        for i in shuffled(&spots, kind) {
            if placed >= wanted {
                break;
            }
            let (at, features) = &spots[i];
            let u = lattice_hash(at.x.to_bits() as i32, at.y.to_bits() as i32, SEED ^ 0xA5);
            let Some(mean) = radius(kind, placed, u) else {
                continue;
            };
            let row = ScatterRow::new(kind, at.x, at.y).sized((mean * 100.0).round() / 100.0);
            let reach = reach(kind, mean);
            let swings = kind != AnomalyKind::CrawlingShimmer || wave.swing_ok(*at, reach);
            if suits(kind, features) && swings && wave.fits(kind, *at, None, reach) {
                wave.taken.push(Taken {
                    kind,
                    at: *at,
                    to: None,
                    reach,
                });
                rows.push(row);
                placed += 1;
            }
        }
        println!("saturation: {kind:?} {placed} of {wanted}");
    }
    sorted(rows)
}

/// Lightning pairs (user ruling 2026-12-04: on a road, between or close to
/// metal): both poles within `LIGHTNING_REACH` of metal and in a road's
/// shoulder reach (`Ground::road_distance`), 8-14 m apart, a footprint may
/// cover a road (a bolt arcs over it). Poles nearest metal first, each
/// pair's partner the one that puts the bolt's middle nearest metal and
/// over a road; each pair `BOLT_SPREAD` from any other bolt.
fn pairs(wave: &mut Wave, spots: &[(Vec2, Features)], wanted: usize, rows: &mut Vec<ScatterRow>) {
    let kind = AnomalyKind::Lightning;
    let terrain = &wave.inputs.terrain;
    let mut ranked: Vec<usize> = (0..spots.len())
        .filter(|&i| suits(kind, &spots[i].1))
        .filter(|&i| Ground::at(terrain, spots[i].0).road_distance.is_some())
        .collect();
    let rank = |i: usize| spots[i].1.metal;
    ranked.sort_by(|&a, &b| rank(a).total_cmp(&rank(b)));
    // The bolt's middle: close to metal, best over the road.
    let between = |a: Vec2, b: Vec2| {
        let middle = a.midpoint(b);
        crate::world::metal_distance(middle) - 20.0 * terrain.road_mask(middle.x, middle.y)
    };
    let far = |wave: &Wave, at: Vec2| {
        wave.taken
            .iter()
            .filter(|other| other.kind == kind)
            .all(|other| other.at.distance(at) >= BOLT_SPREAD)
    };
    println!("saturation: {} spots by metal and road", ranked.len());
    let (mut crowded, mut lone) = (0, 0);
    let mut placed = 0;
    for &i in &ranked {
        if placed >= wanted {
            break;
        }
        let a = spots[i].0;
        if !far(wave, a) {
            crowded += 1;
            continue;
        }
        let partner = ranked
            .iter()
            .map(|&j| spots[j].0)
            .filter(|&b| {
                (8.0..=14.0).contains(&a.distance(b))
                    && wave.fits(kind, a, Some(b), BOLT_REACH)
                    && wave.fits(kind, b, Some(a), BOLT_REACH)
            })
            .min_by(|&x, &y| between(a, x).total_cmp(&between(a, y)));
        let Some(b) = partner else {
            lone += 1;
            continue;
        };
        let first = SATURATION_FIRST + rows.len() as u16;
        wave.taken.push(Taken {
            kind,
            at: a,
            to: Some(b),
            reach: BOLT_REACH,
        });
        rows.extend([
            ScatterRow {
                partner: Some(first + 1),
                ..ScatterRow::new(kind, a.x, a.y)
            },
            ScatterRow {
                partner: Some(first),
                ..ScatterRow::new(kind, b.x, b.y)
            },
        ]);
        placed += 1;
        println!(
            "saturation: bolt {placed}: poles ({:.1}, {:.1}) and ({:.1}, {:.1}); metal {:.1} / {:.1} m, middle {:.1} m; road {:?} / {:?} m",
            a.x,
            a.y,
            b.x,
            b.y,
            crate::world::metal_distance(a),
            crate::world::metal_distance(b),
            crate::world::metal_distance(a.midpoint(b)),
            Ground::at(terrain, a).road_distance,
            Ground::at(terrain, b).road_distance
        );
    }
    println!(
        "saturation: Lightning {placed} pairs of {wanted} ({crowded} spots near a pair, {lone} without a partner)"
    );
}

/// The wave by kind, then west to east, its partners renumbered to match.
fn sorted(rows: Vec<ScatterRow>) -> Vec<ScatterRow> {
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (rows[a], rows[b]);
        (a.kind as u32)
            .cmp(&(b.kind as u32))
            .then(a.at.x.total_cmp(&b.at.x))
            .then(a.at.y.total_cmp(&b.at.y))
    });
    let mut place = vec![0; rows.len()];
    for (new, &old) in order.iter().enumerate() {
        place[old] = new;
    }
    order
        .iter()
        .map(|&old| ScatterRow {
            partner: rows[old].partner.map(|index| {
                SATURATION_FIRST + place[usize::from(index - SATURATION_FIRST)] as u16
            }),
            ..rows[old]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::super::anomalies::{drift_pace, whirl_pace};
    use super::super::bake::zone_window;
    use super::super::markers::marked_road;
    use super::super::scatter::{FIRST, SCATTER};
    use super::*;
    use crate::world::{Terrain, in_yard};

    /// The wave's rows, as baked.
    fn wave_rows() -> &'static [ScatterRow] {
        &SCATTER[usize::from(SATURATION_FIRST - FIRST)..]
    }

    /// The game's placements from the wave's first row on, with the
    /// wave's table rows beside them.
    fn placed() -> Vec<(Placement, ScatterRow)> {
        let all = placements(&Terrain::new());
        all.into_iter()
            .skip(usize::from(SATURATION_FIRST))
            .zip(wave_rows().iter().copied())
            .collect()
    }

    #[test]
    fn the_wave_appends_its_counts_per_kind() {
        let mut counts = BTreeMap::new();
        for row in wave_rows() {
            *counts.entry(format!("{:?}", row.kind)).or_insert(0) += 1;
        }
        let wanted: BTreeMap<_, _> = [
            ("Lightning", 2 * WAVE[0].1),
            ("MerryGhost", WAVE[1].1),
            ("CrawlingShimmer", WAVE[2].1),
            ("WitchsJelly", WAVE[3].1),
            ("HeatPatch", WAVE[4].1),
            ("MosquitoBald", WAVE[5].1),
        ]
        .into_iter()
        .map(|(kind, count)| (kind.to_string(), count))
        .collect();
        assert_eq!(counts, wanted);
        assert!(
            wave_rows()
                .iter()
                .all(|row| row.kind == AnomalyKind::Lightning || row.radius.is_some())
        );
    }

    #[test]
    fn the_wave_never_moves() {
        let digest = wave_rows()
            .iter()
            .fold(0xcbf2_9ce4_8422_2325_u64, |hash, row| {
                [
                    row.kind as u32,
                    row.at.x.to_bits(),
                    row.at.y.to_bits(),
                    row.partner.map_or(u32::MAX, u32::from),
                    row.radius.map_or(u32::MAX, f32::to_bits),
                ]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .fold(hash, |hash, byte| {
                    (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
                })
            });
        assert_eq!(digest, WAVE_DIGEST, "the wave changed: append, never edit");
    }

    #[test]
    fn ghosts_come_in_four_classes_twice_to_four_times_apart() {
        let usual = AnomalyKind::MerryGhost.radius();
        let mut classes = [0; 4];
        for (placement, row) in placed()
            .iter()
            .filter(|(_, r)| r.kind == AnomalyKind::MerryGhost)
        {
            let size = row.radius.expect("a designed size") / usual;
            let class = GHOST_CLASSES
                .iter()
                .position(|&c| (c - size).abs() < 0.01)
                .unwrap_or_else(|| panic!("ghost size x{size}"));
            classes[class] += 1;
            // Not shrunk by a neighbour: the class is the size it plays at.
            assert!(
                placement.radius >= 0.9 * row.radius.unwrap_or(0.0),
                "{}",
                placement.radius
            );
        }
        assert_eq!(classes, [WAVE[1].1 / 4; 4]);
        let paces = GHOST_CLASSES.map(whirl_pace);
        assert_eq!(
            paces,
            [2.0, 1.0, 0.5, 0.25],
            "small and fast to big and slow"
        );
        for pair in GHOST_CLASSES.windows(2) {
            assert_eq!(pair[1] / pair[0], 2.0);
        }
        assert_eq!(GHOST_CLASSES[3] / GHOST_CLASSES[0], 8.0);
    }

    #[test]
    fn shimmers_span_sizes_and_paces_and_keep_off_the_marked_routes() {
        let usual = AnomalyKind::CrawlingShimmer.radius();
        assert!((drift_pace(1.0) - 1.0).abs() < 1e-5);
        assert!((drift_pace(0.5) - 3.0).abs() < 1e-5);
        assert!((drift_pace(2.5) - 0.5).abs() < 1e-5);
        assert!(drift_pace(0.7) > drift_pace(1.4), "the bigger, the slower");
        let (mut least, mut most) = (f32::INFINITY, 0.0_f32);
        let routes = Inputs::new();
        for (placement, row) in placed()
            .iter()
            .filter(|(_, r)| r.kind == AnomalyKind::CrawlingShimmer)
        {
            let size = row.radius.expect("a designed size") / usual;
            assert!((0.5 - 0.01..=2.5 + 0.01).contains(&size), "x{size}");
            least = least.min(size);
            most = most.max(size);
            let line = shimmer_line(SATURATION_FIRST, row.at);
            for i in -4..=4 {
                let at = row.at + line * DRIFT_REACH * (i as f32 / 4.0);
                for route in routes.routes() {
                    assert!(
                        polyline_distance(route, at) >= SHIMMER_KEEP,
                        "the shimmer at {} swings to {at}",
                        row.at
                    );
                }
            }
            assert!(placement.radius >= 0.8 * row.radius.unwrap_or(0.0));
        }
        assert!(least < 0.6 && most > 2.3, "sizes x{least:.2} to x{most:.2}");
        assert!(!marked_road().is_empty());
    }

    #[test]
    fn the_new_bolts_are_linked_pairs_spread_apart() {
        let bolts: Vec<_> = wave_rows()
            .iter()
            .enumerate()
            .filter(|(_, row)| row.kind == AnomalyKind::Lightning)
            .collect();
        assert_eq!(bolts.len(), 2 * WAVE[0].1);
        for (i, row) in &bolts {
            let partner = row.partner.expect("linked") - SATURATION_FIRST;
            assert_eq!(
                wave_rows()[usize::from(partner)].partner,
                Some(SATURATION_FIRST + *i as u16)
            );
        }
        for (i, (_, a)) in bolts.iter().enumerate() {
            for (_, b) in &bolts[i + 1..] {
                let apart = a.at.distance(b.at);
                assert!(apart <= 14.0 || apart >= BOLT_SPREAD - 28.0, "{apart}");
            }
        }
    }

    #[test]
    fn the_new_bolts_stand_by_a_road_and_close_to_metal() {
        let terrain = Terrain::new();
        let routes = Inputs::new();
        for (_, row) in placed()
            .iter()
            .filter(|(_, r)| r.kind == AnomalyKind::Lightning)
        {
            assert!(
                Ground::at(&terrain, row.at).road_distance.is_some(),
                "the pole at {} is off the roads' reach",
                row.at
            );
            assert!(
                crate::world::metal_distance(row.at) <= LIGHTNING_REACH,
                "the pole at {} is far from metal",
                row.at
            );
            for route in routes.routes() {
                assert!(polyline_distance(route, row.at) >= ROUTE_BED, "{}", row.at);
            }
        }
    }

    #[test]
    fn no_wave_row_lies_in_a_forbidden_zone() {
        let terrain = Terrain::new();
        let inputs = Inputs::new();
        let all = placements(&terrain);
        let extents: Vec<f32> = all.iter().map(|p| p.footprint().extent()).collect();
        for (n, (placement, row)) in placed().iter().enumerate() {
            let index = usize::from(SATURATION_FIRST) + n;
            let reach = extents[index];
            assert!(playable(row.at), "row {index}");
            assert!(!in_yard(row.at), "row {index}");
            assert!(
                terrain.water_depth_at(row.at.x, row.at.y) <= 0.0,
                "row {index}"
            );
            assert!(!near_site(row.at, 0.0), "row {index} in a site");
            for route in inputs.routes() {
                let clear = polyline_distance(route, row.at) - reach;
                assert!(
                    clear >= ROUTE_BED,
                    "row {index} reaches within {clear:.1} m of a route"
                );
            }
            // Clear of every other row's footprint.
            for (other, p) in all.iter().enumerate() {
                if other == index || placement.link == Some(other as u16) {
                    continue;
                }
                let apart = p.at.xz().distance(row.at) - extents[other] - reach;
                assert!(
                    apart >= 1.0,
                    "rows {index} and {other} overlap by {:.1} m",
                    -apart
                );
            }
        }
    }

    #[test]
    fn the_zone_is_several_times_denser() {
        let (min, max) = zone_window();
        let hectares = (max.x - min.x) * (max.y - min.y) / 10_000.0;
        let before = f32::from(SATURATION_FIRST) / hectares;
        let after = (usize::from(SATURATION_FIRST) + wave_rows().len()) as f32 / hectares;
        println!("{before:.3} -> {after:.3} rows per hectare over {hectares:.0} ha");
        assert!(after >= 4.0 * before, "{before} -> {after}");
    }
}
