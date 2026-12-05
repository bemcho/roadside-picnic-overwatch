//! The footprints' offline bake: each anomaly's own size and outline
//! (`footprint.rs`), chosen once from fixed seeds and written as the game's
//! table, `footprint/rows.rs`, one entry per row of `placements()`.
//! Nothing here runs in the game.
//!
//! ```text
//! cargo test --release bake_footprints -- --ignored --nocapture
//! python3 tools/plot_scatter_overlay.py --scale 2
//! ```
//!
//! - **Story rows** (0-40: the open ground's, the Garage's, the barring
//!   bald, Chapter 4's and the crater seal) keep their authored size: their
//!   outline lies inside the authored disc and touches it, so every route,
//!   gap and scene tuned against the disc keeps clear, and the points a
//!   scene needs inside (Arthur's panic marks) stay inside.
//! - **Scatter rows** (41 on) scale their kind's base radius by a seeded
//!   factor in the kind's range (`factors`): a bald 3-7 times. Where the
//!   grown footprint newly breaks a rule the base one kept (it reaches
//!   water, a road or the railway bed, the yard, a site or the Zone's
//!   edge beyond the base disc; comes within `ROUTE_BED` of a marked route or
//!   an honest opening; comes nearer another row than `CORRIDOR` or than
//!   their base footprints did; or shuts more of a site's corridor than
//!   allowed), the factor shrinks to the largest that keeps them all.
//! - **Maze rows** (87-152, `maze.rs`) are round discs of the radius the
//!   wall builder gave them, so the plugs between them close exact joints;
//!   the maze's own tests hold their rules.
//! - **Saturation rows** (153 on, `saturation.rs`) have their radius by
//!   design too (ghost classes, shimmer sizes), but wobble like any scatter
//!   row (round for balds) and shrink by the same clash rules, which the
//!   wave's spacing leaves nothing to shrink.
//! - Balds, cobwebs, shadows and the ramp grinder (whose disc spans the
//!   crater road's bed) stay round; every other footprint wobbles 15-35%
//!   (story rows 15-22%) in harmonics 2-5 with seeded amplitudes and phases.
//!
//! The table only grows: a bake keeps the committed entries and sizes the
//! rows past them. To bake every row again, empty the table (`&[]`) first.

use std::f32::consts::TAU;

use bevy::prelude::*;

use super::anomalies::{AnomalyKind, Placement, authored_placements, segment_offset};
use super::bake::{CORRIDOR, CORRIDOR_SHUT, Inputs, ROUTE_BED, playable};
use super::chapter_four::{OPENINGS, PANIC_BEATS, ramp_grinder};
use super::footprint::{FOOTPRINTS, Footprint, HARMONICS, LARGEST_BALD, Shape};
use super::scatter::{FIRST, SATURATION_FIRST, SCATTER};
use crate::world::{in_yard, lattice_hash, near_site, polyline_distance, zone_footprints};

const SEED: u32 = 0xF007_9417;
/// How much an outline wobbles, the sum of its amplitudes: a scatter row's,
/// and a story row's (milder, since it must fit its authored disc).
const WOBBLE: (f32, f32) = (0.15, 0.35);
const STORY_WOBBLE: (f32, f32) = (0.15, 0.22);
/// A story row's panic mark keeps this far inside its outline.
const MARK_INSIDE: f32 = 0.5;
/// Road ground: where the road mask is at least this (carriageway, the
/// railway's bed and the inner shoulder).
const ROAD: f32 = 0.5;
/// Ground is sampled this many meters apart round and across a footprint.
const SAMPLE_STEP: f32 = 2.0;
/// The factor search stops this close to the largest that fits.
const FACTOR_TOLERANCE: f32 = 0.005;

/// How far a scatter row of `kind` may scale its base radius, least and
/// most. Cobwebs and shadows stay as authored.
pub(crate) fn factors(kind: AnomalyKind) -> (f32, f32) {
    match kind {
        AnomalyKind::MosquitoBald => (3.0, 7.0),
        AnomalyKind::Lightning => (0.8, 1.25),
        AnomalyKind::SilverCobweb | AnomalyKind::Shadow => (1.0, 1.0),
        _ => (0.6, 1.6),
    }
}

/// Whether `kind`'s footprint stays a disc: a bald presses a round patch, a
/// cobweb's reach is a touch round its threads, a shadow is its caster's.
pub(crate) fn round(kind: AnomalyKind) -> bool {
    matches!(
        kind,
        AnomalyKind::MosquitoBald | AnomalyKind::SilverCobweb | AnomalyKind::Shadow
    )
}

fn roll(index: u16, salt: i32) -> f32 {
    lattice_hash(i32::from(index), salt, SEED)
}

/// To the table's precision: 0.01 m and 0.0001 for each term, so the rules
/// judge what is written.
fn snap(footprint: Footprint) -> Footprint {
    let terms = footprint.shape.0.map(|term| (term * 1e4).round() / 1e4);
    Footprint::new((footprint.radius * 100.0).round() / 100.0, terms)
}

/// Row `index`'s seeded outline, its amplitudes adding up to a share of
/// `wobble` and falling off with the harmonic, so the outline stays smooth.
pub(crate) fn seeded_shape(index: u16, wobble: (f32, f32)) -> Shape {
    let total = wobble.0 + (wobble.1 - wobble.0) * roll(index, 1);
    let weight = |k: usize| (0.5 + 0.5 * roll(index, 10 + k as i32)) / (k as f32).powf(1.5);
    let sum: f32 = (2..2 + HARMONICS).map(weight).sum();
    let mut terms = [0.0; 2 * HARMONICS];
    for (i, k) in (2..2 + HARMONICS).enumerate() {
        terms[2 * i] = total * weight(k) / sum;
        terms[2 * i + 1] = TAU * roll(index, 20 + k as i32) - std::f32::consts::PI;
    }
    Shape(terms)
}

/// `shape` turned by `angle` about the centre.
fn turned(shape: Shape, angle: f32) -> Shape {
    let mut terms = shape.0;
    for (i, k) in (2..2 + HARMONICS).enumerate() {
        let phase = terms[2 * i + 1] - k as f32 * angle;
        terms[2 * i + 1] = (phase + std::f32::consts::PI).rem_euclid(TAU) - std::f32::consts::PI;
    }
    Shape(terms)
}

/// A story row's footprint: its authored disc where it must stay round,
/// else a seeded outline inside it touching it, turned until every panic
/// mark in the disc stays `MARK_INSIDE` within the outline.
pub(crate) fn story_footprint(index: u16, placement: &Placement) -> Footprint {
    let authored = placement.radius;
    let ramp = placement.at.xz() == ramp_grinder();
    if round(placement.kind) || ramp {
        return Footprint::round(authored);
    }
    let marks: Vec<Vec2> = PANIC_BEATS
        .iter()
        .map(|beat| beat.toward - placement.at.xz())
        .filter(|mark| mark.length() < authored)
        .collect();
    let seeded = seeded_shape(index, STORY_WOBBLE);
    let start = roll(index, 2);
    (0..72)
        .map(|step| {
            let shape = turned(seeded, TAU * (start + step as f32 / 72.0));
            let unit = Footprint { radius: 1.0, shape };
            // Floored to the table's 0.01 m, so it never outgrows the disc.
            let radius = (authored / unit.extent() * 100.0).floor() / 100.0;
            let terms = shape.0.map(|term| (term * 1e4).round() / 1e4);
            Footprint::new(radius, terms)
        })
        .find(|footprint| {
            marks
                .iter()
                .all(|&mark| footprint.edge(mark) <= -MARK_INSIDE)
        })
        .unwrap_or_else(|| panic!("row {index}: no turn keeps its panic marks inside"))
}

/// One anomaly as the bake lays it: what, where, its bolt's partner pole,
/// its base radius (its kind's, or the authored one) and its footprint.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Laid {
    pub index: u16,
    pub kind: AnomalyKind,
    pub at: Vec2,
    pub partner: Option<Vec2>,
    pub base: f32,
    pub footprint: Footprint,
}

impl Laid {
    /// Signed distance from `at` to its edge (negative inside), from its
    /// centre or, for a linked bolt, from the segment to its partner.
    pub(crate) fn edge(&self, at: Vec2) -> f32 {
        let offset = match self.partner {
            Some(partner) => segment_offset(at, self.at, partner),
            None => at - self.at,
        };
        self.footprint.edge(offset)
    }

    /// The same, with `footprint` instead.
    fn with(&self, footprint: Footprint) -> Self {
        Self { footprint, ..*self }
    }

    /// Points of its outline in the world, `SAMPLE_STEP` apart or closer:
    /// round its centre and, for a bolt, along either side of its segment.
    pub(crate) fn rim(&self) -> Vec<Vec2> {
        let count = ((TAU * self.footprint.extent() / SAMPLE_STEP).ceil() as usize).max(32);
        let mut rim: Vec<Vec2> = self
            .footprint
            .outline(count)
            .into_iter()
            .map(|point| self.at + point)
            .collect();
        if let Some(partner) = self.partner {
            let along = partner - self.at;
            let steps = (along.length() / SAMPLE_STEP).ceil() as usize;
            let side = along.normalize_or_zero().perp();
            for i in 0..=steps {
                let on = self.at + along * (i as f32 / steps.max(1) as f32);
                for side in [side, -side] {
                    rim.push(on + side * self.footprint.reach_toward(side));
                }
            }
        }
        rim
    }

    /// Ground points it covers beyond its base disc, `SAMPLE_STEP` apart
    /// or closer: what growing it newly lays it over.
    fn grown(&self) -> Vec<Vec2> {
        let count = ((TAU * self.footprint.extent() / SAMPLE_STEP).ceil() as usize).max(32);
        let mut points = Vec::new();
        for i in 0..count {
            let direction = Vec2::from_angle(TAU * i as f32 / count as f32);
            let reach = self.footprint.reach_toward(direction);
            let mut out = reach;
            while out > self.base {
                points.push(self.at + direction * out);
                out -= SAMPLE_STEP;
            }
        }
        points
    }
}

/// The least gap between two footprints' outlines (negative where they
/// overlap), each measured from the other's rim.
fn gap(a: &Laid, b: &Laid) -> f32 {
    let one = a
        .rim()
        .iter()
        .map(|&p| b.edge(p))
        .fold(f32::INFINITY, f32::min);
    let two = b
        .rim()
        .iter()
        .map(|&p| a.edge(p))
        .fold(f32::INFINITY, f32::min);
    one.min(two)
}

/// What a grown footprint newly runs into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Clash {
    /// Harmont's side, the wall's foot or the edge mist.
    Outside(Vec2),
    Yard(Vec2),
    Water(Vec2),
    /// A road's carriageway or the railway's bed.
    Road(Vec2),
    Site(Vec2),
    /// Within `ROUTE_BED` of a marked route's middle, or of an honest
    /// opening on Chapter 4's walk.
    Route(Vec2),
    /// Nearer the row with this index than allowed.
    Row(u16),
    /// Shuts too much of the corridor round the site at this centre.
    Corridor(Vec2),
}

/// Whether `row` keeps every rule beside `others` (each at the footprint
/// it has, or at its floor if not yet sized): `None`, or the first rule it
/// breaks that its base footprint (`base`) kept.
pub(crate) fn clash(inputs: &Inputs, others: &[Laid], row: &Laid, base: &Laid) -> Option<Clash> {
    let terrain = &inputs.terrain;
    for at in row.grown() {
        let clash = if !playable(at) {
            Some(Clash::Outside(at))
        } else if in_yard(at) || terrain.base_mask(at.x, at.y) > 0.0 {
            Some(Clash::Yard(at))
        } else if terrain.water_depth_at(at.x, at.y) > 0.0 {
            Some(Clash::Water(at))
        } else if row.kind != AnomalyKind::MeatGrinder && terrain.road_mask(at.x, at.y) >= ROAD {
            // A grinder chokes a road by its rule (`bake::score`).
            Some(Clash::Road(at))
        } else if row.kind != AnomalyKind::WitchsJelly && near_site(at, 0.0) {
            // Only a jelly lies in a site's footprint (a cellar, a pit).
            Some(Clash::Site(at))
        } else {
            None
        };
        if clash.is_some() {
            return clash;
        }
    }
    let rim = row.rim();
    for route in inputs.routes() {
        if let Some(&at) = rim
            .iter()
            .find(|&&at| polyline_distance(route, at) < ROUTE_BED)
        {
            return Some(Clash::Route(at));
        }
    }
    for opening in OPENINGS.iter().filter(|opening| !opening.trapped) {
        if row.edge(opening.at) < ROUTE_BED {
            return Some(Clash::Route(opening.at));
        }
    }
    for other in others {
        if other.index == row.index || row.partner == Some(other.at) {
            continue;
        }
        let near = row.at.distance(other.at)
            < row.footprint.extent() + other.footprint.extent() + CORRIDOR + 30.0;
        if near && gap(row, other) < CORRIDOR.min(gap(base, other)) {
            return Some(Clash::Row(other.index));
        }
    }
    corridor_clash(others, row, base)
}

/// Whether `row` shuts more of a site's corridor than allowed (or than
/// its base footprint did).
fn corridor_clash(others: &[Laid], row: &Laid, base: &Laid) -> Option<Clash> {
    let half = CORRIDOR / 2.0;
    let reach = row.footprint.extent() + CORRIDOR;
    let reaches = |center: Vec2, footprint: f32| {
        row.at.distance(center) < footprint + reach
            || row
                .partner
                .is_some_and(|partner| partner.distance(center) < footprint + reach)
    };
    for (center, footprint) in zone_footprints().filter(|&(c, f)| reaches(c, f)) {
        let radius = footprint + half;
        let count = ((TAU * radius / SAMPLE_STEP).ceil() as usize).max(16);
        let shut = |me: &Laid| {
            (0..count)
                .map(|i| center + Vec2::from_angle(TAU * i as f32 / count as f32) * radius)
                .filter(|&at| {
                    me.edge(at) < half
                        || others
                            .iter()
                            .filter(|other| other.index != me.index)
                            .any(|other| other.edge(at) < half)
                })
                .count() as f32
                / count as f32
        };
        if shut(row) > CORRIDOR_SHUT.max(shut(base)) {
            return Some(Clash::Corridor(center));
        }
    }
    None
}

/// One scatter row's footprint: its seeded size and shape, shrunk to the
/// largest factor that clashes with nothing; the factor it wanted, and what
/// stopped it there (if anything).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Grown {
    pub laid: Laid,
    pub wanted: f32,
    pub stopped_by: Option<Clash>,
}

impl Grown {
    pub(crate) fn factor(&self) -> f32 {
        self.laid.footprint.radius / self.laid.base
    }
}

/// The seeded factor a scatter row wants, spread over its kind's range.
pub(crate) fn wanted_factor(index: u16, kind: AnomalyKind) -> f32 {
    let (least, most) = factors(kind);
    least + (most - least) * roll(index, 0)
}

fn scatter_shape(index: u16, kind: AnomalyKind) -> Shape {
    if round(kind) {
        Shape::ROUND
    } else {
        seeded_shape(index, WOBBLE)
    }
}

/// Sizes scatter row `row` (its footprint at its base radius) beside
/// `others`: the largest factor up to its wanted one that clashes with
/// nothing, found by halving (every rule only tightens as a footprint
/// grows, since a scaled outline holds the smaller one).
pub(crate) fn size(inputs: &Inputs, others: &[Laid], row: &Laid) -> Grown {
    // A saturation row's base is its designed radius: it wants all of it.
    let wanted = if designed(row.index).is_some() {
        1.0
    } else {
        wanted_factor(row.index, row.kind)
    };
    let shape = scatter_shape(row.index, row.kind);
    let at = |factor: f32| row.with(snap(Footprint::new(row.base * factor, shape.0)));
    let base = row.with(Footprint::round(row.base));
    let fits = |factor: f32| clash(inputs, others, &at(factor), &base);
    let stopped_by = fits(wanted);
    if stopped_by.is_none() {
        return Grown {
            laid: at(wanted),
            wanted,
            stopped_by,
        };
    }
    // Under its floor the row may yet fit: the rules allow any footprint no
    // worse than the base disc's, and the earlier rows left room for its floor.
    let (mut low, mut high) = (0.0, wanted);
    while high - low > FACTOR_TOLERANCE {
        let middle = (low + high) / 2.0;
        if fits(middle).is_none() {
            low = middle;
        } else {
            high = middle;
        }
    }
    Grown {
        laid: at(low),
        wanted,
        stopped_by,
    }
}

/// A maze wall's designed radius: row `index`'s, if it is one.
pub(crate) fn designed(index: u16) -> Option<f32> {
    index
        .checked_sub(FIRST)
        .and_then(|i| SCATTER.get(usize::from(i)))
        .and_then(|row| row.radius)
}

/// Every row laid at its authored footprint (story rows, maze walls) or
/// its floor (scatter rows, the least of their kind's range): what a row
/// being sized must leave room for.
pub(crate) fn floors(authored: &[Placement]) -> Vec<Laid> {
    authored
        .iter()
        .enumerate()
        .map(|(i, placement)| {
            let index = i as u16;
            let partner = placement
                .link
                .and_then(|link| authored.get(usize::from(link)))
                .map(|partner| partner.at.xz());
            let base = placement.radius;
            let footprint = if index < FIRST {
                story_footprint(index, placement)
            } else if let Some(radius) = designed(index) {
                if index < SATURATION_FIRST {
                    Footprint::round(radius)
                } else {
                    snap(Footprint::new(
                        radius,
                        scatter_shape(index, placement.kind).0,
                    ))
                }
            } else {
                let least = factors(placement.kind).0;
                snap(Footprint::new(
                    base * least,
                    scatter_shape(index, placement.kind).0,
                ))
            };
            Laid {
                index,
                kind: placement.kind,
                at: placement.at.xz(),
                partner,
                base,
                footprint,
            }
        })
        .collect()
}

/// Every row's footprint, in save order: the committed table's, then the
/// rest sized one by one, each beside those before it as sized and those
/// after at their floors. With the scatter rows' wanted factors and what
/// stopped each.
pub(crate) fn bake(inputs: &Inputs, authored: &[Placement]) -> (Vec<Laid>, Vec<Option<Grown>>) {
    let mut laid = floors(authored);
    let mut sized = vec![None; laid.len()];
    for i in 0..laid.len() {
        if let Some(&committed) = FOOTPRINTS.get(i) {
            laid[i].footprint = committed;
        } else if i >= usize::from(FIRST)
            && (designed(i as u16).is_none() || i >= usize::from(SATURATION_FIRST))
        {
            let row = laid[i].with(Footprint::round(laid[i].base));
            let chosen = size(inputs, &laid, &row);
            laid[i] = chosen.laid;
            sized[i] = Some(chosen);
        }
    }
    (laid, sized)
}

#[cfg(test)]
mod tests {
    use super::super::bake::overlay_json;
    use super::super::footprint::SizeClass;
    use super::super::scatter::{MAZE_FIRST, SCATTER};
    use super::*;

    /// The game's rows as laid from the committed table.
    fn committed(inputs: &Inputs) -> (Vec<Placement>, Vec<Laid>) {
        let authored = authored_placements(&inputs.terrain);
        let mut laid = floors(&authored);
        for (row, &footprint) in laid.iter_mut().zip(FOOTPRINTS) {
            row.footprint = footprint;
        }
        (authored, laid)
    }

    /// The scatter rows the bake sizes by kind: the first batch's, not the
    /// maze's walls nor the saturation's, which are sized by design.
    fn seeded(laid: &[Laid]) -> impl Iterator<Item = &Laid> {
        laid[usize::from(FIRST)..usize::from(SATURATION_FIRST)]
            .iter()
            .filter(|row| designed(row.index).is_none())
    }

    #[test]
    // Each maze wall lies as the round disc it was designed.
    fn maze_rows_keep_their_designed_disc() {
        let inputs = Inputs::new();
        let (_, laid) = committed(&inputs);
        for row in &laid[usize::from(FIRST)..usize::from(SATURATION_FIRST)] {
            if let Some(radius) = designed(row.index) {
                assert_eq!(row.footprint, Footprint::round(radius), "row {}", row.index);
            }
        }
    }

    #[test]
    fn a_seeded_outline_wobbles_within_its_range_and_never_below_half() {
        for index in 0..200 {
            let shape = seeded_shape(index, WOBBLE);
            let wobble = shape.wobble();
            assert!((0.15 - 1e-5..=0.35 + 1e-5).contains(&wobble), "{wobble}");
            let footprint = Footprint { radius: 1.0, shape };
            let least = footprint
                .outline(360)
                .iter()
                .map(|point| point.length())
                .fold(f32::INFINITY, f32::min);
            assert!(least >= 0.5, "row {index}: {least}");
        }
    }

    #[test]
    fn no_bald_outgrows_the_largest_bald() {
        let (_, most) = factors(AnomalyKind::MosquitoBald);
        assert_eq!(most * AnomalyKind::MosquitoBald.radius(), LARGEST_BALD);
        let inputs = Inputs::new();
        let (_, laid) = committed(&inputs);
        for row in laid
            .iter()
            .filter(|row| row.kind == AnomalyKind::MosquitoBald)
        {
            assert!(row.footprint.extent() <= LARGEST_BALD, "row {}", row.index);
        }
    }

    #[test]
    // The sound rule reads the baked sizes: how many rows fall in each
    // class, and the reach of each kind's main voice past its edge.
    fn the_baked_rows_fall_in_size_classes_that_set_how_far_each_sounds() {
        use std::collections::BTreeMap;

        let inputs = Inputs::new();
        let (_, laid) = committed(&inputs);
        assert_eq!(laid.len(), 773);
        let mut count = [0; 6];
        let mut reach: BTreeMap<String, (f32, f32)> = BTreeMap::new();
        // Six committed rows already sit within 5 cm of a class start.
        // Pin their exact spans and classes rather than changing the bake.
        let near_edges = [
            (53, 4.98, SizeClass::Xs),
            (285, 39.96, SizeClass::M),
            (422, 5.02, SizeClass::Xs),
            (435, 4.98, SizeClass::Xs),
            (443, 4.96, SizeClass::Xs),
            (752, 20.02, SizeClass::M),
        ];
        for row in &laid {
            let span = row.footprint.span();
            let class = SizeClass::of(row.footprint);
            assert!(span >= class.start() || class == SizeClass::Xs);
            let near = SizeClass::STARTS
                .iter()
                .any(|edge| (span - edge).abs() <= 0.05);
            let pinned = near_edges.iter().find(|(index, _, _)| *index == row.index);
            match pinned {
                Some((_, expected_span, expected_class)) => {
                    assert!(
                        near && (span - expected_span).abs() < 1e-4 && class == *expected_class,
                        "row {}: pinned near-edge span {span} m, class {class:?} changed",
                        row.index
                    );
                }
                None => assert!(
                    !near,
                    "row {}: span {span} m within 0.05 m of a class start",
                    row.index
                ),
            }
            count[class as usize] += 1;
            let (low, high) = reach
                .entry(format!("{:?}", row.kind))
                .or_insert((f32::MAX, 0.0));
            *low = low.min(class.sound_reach());
            *high = high.max(class.sound_reach());
        }
        // All 773 rows, including saturation rows 153–772; none in xl or xxl.
        assert_eq!(count, [204, 121, 283, 165, 0, 0]);
        let reach: Vec<_> = reach.into_iter().collect();
        let range = |kind: &str| reach.iter().find(|(name, _)| name == kind).map(|(_, r)| *r);
        assert_eq!(range("MosquitoBald"), Some((3.0, 15.0)));
        assert_eq!(range("HeatPatch"), Some((6.0, 10.0)));
        assert_eq!(range("CrawlingShimmer"), Some((3.0, 10.0)));
        assert_eq!(range("MerryGhost"), Some((3.0, 10.0)));
        assert_eq!(range("BurningFluff"), Some((6.0, 6.0))); // silent
        for kind in [
            "MeatGrinder",
            "Lightning",
            "WitchsJelly",
            "SilverCobweb",
            "Shadow",
        ] {
            assert_eq!(range(kind), Some((3.0, 3.0)), "{kind}");
        }
    }

    #[test]
    fn the_table_sizes_every_row_in_save_order() {
        let inputs = Inputs::new();
        let (authored, _) = committed(&inputs);
        assert_eq!(FOOTPRINTS.len(), authored.len());
    }

    #[test]
    // The story's rows keep their authored size: the outline fits the
    // authored disc and touches it; balds, cobwebs, the shadow and the ramp
    // grinder stay that disc.
    fn story_rows_keep_their_authored_reach() {
        let inputs = Inputs::new();
        let (authored, laid) = committed(&inputs);
        for (index, (placement, row)) in authored.iter().zip(&laid).enumerate() {
            if index >= usize::from(FIRST) {
                break;
            }
            let extent = row.footprint.extent();
            assert!(
                extent <= placement.radius + 1e-3 && extent > placement.radius - 0.02,
                "row {index}: reaches {extent:.3} m of its authored {}",
                placement.radius
            );
            let disc = round(placement.kind) || placement.at.xz() == ramp_grinder();
            assert_eq!(row.footprint.shape == Shape::ROUND, disc, "row {index}");
        }
    }

    #[test]
    // Arthur's panic marks stay inside the hazards he bolts into.
    fn the_panic_marks_stay_inside_their_hazards() {
        let inputs = Inputs::new();
        let (_, laid) = committed(&inputs);
        for beat in PANIC_BEATS {
            let inside = laid.iter().any(|row| row.edge(beat.toward) <= -MARK_INSIDE);
            assert!(inside, "the mark at {} lies in no hazard", beat.toward);
        }
    }

    #[test]
    // Each scatter row is sized within its kind's range, or below it only
    // where the range's floor would clash; a bald 3-7 times its base.
    fn scatter_rows_are_sized_in_their_kind_s_range_or_shrunk_by_a_clash() {
        let inputs = Inputs::new();
        let (_, laid) = committed(&inputs);
        for row in seeded(&laid) {
            let factor = row.footprint.radius / row.base;
            let (least, most) = factors(row.kind);
            assert!(
                factor <= wanted_factor(row.index, row.kind) + 0.01 && factor <= most + 0.01,
                "row {}: x{factor:.2}",
                row.index
            );
            assert_eq!(row.footprint.shape == Shape::ROUND, round(row.kind));
            if factor < least - 0.01 {
                let floor = row.with(snap(Footprint::new(
                    row.base * least,
                    row.footprint.shape.0,
                )));
                let base = row.with(Footprint::round(row.base));
                assert!(
                    clash(&inputs, &laid, &floor, &base).is_some(),
                    "row {} shrank to x{factor:.2} with room for x{least}",
                    row.index
                );
            }
        }
    }

    #[test]
    // No grown footprint reaches water, a road, a site, the yard, a marked
    // route, an honest opening or another row, or shuts a site's corridor.
    fn no_scatter_footprint_clashes() {
        let inputs = Inputs::new();
        let (_, laid) = committed(&inputs);
        let saturated = laid[usize::from(SATURATION_FIRST)..].iter();
        for row in seeded(&laid).chain(saturated) {
            let base = row.with(Footprint::round(row.base));
            let clash = clash(&inputs, &laid, row, &base);
            assert_eq!(clash, None, "row {}", row.index);
        }
    }

    #[test]
    // Rows 0-86 (the hand rows and the first scatter batch) never change: a
    // maze wall laid later must not shrink them.
    fn the_committed_footprints_never_change() {
        let digest = FOOTPRINTS[..usize::from(MAZE_FIRST)].iter().fold(
            0xcbf2_9ce4_8422_2325_u64,
            |hash, footprint| {
                std::iter::once(footprint.radius)
                    .chain(footprint.shape.0)
                    .flat_map(|value| value.to_bits().to_le_bytes())
                    .fold(hash, |hash, byte| {
                        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
                    })
            },
        );
        assert_eq!(
            digest, 0x567F_4DBE_32BF_7BB9,
            "the footprint table changed: append, never edit"
        );
    }

    /// The full bake: `cargo test --release bake_footprints -- --ignored --nocapture`.
    #[test]
    #[ignore = "bakes every anomaly's footprint and redraws the scatter overlay"]
    fn bake_footprints() {
        let inputs = Inputs::new();
        let authored = authored_placements(&inputs.terrain);
        let (laid, sized) = bake(&inputs, &authored);
        let table = concat!(env!("CARGO_MANIFEST_DIR"), "/src/zone/footprint/rows.rs");
        std::fs::write(table, rows_source(&laid, &sized)).expect("write the footprint table");
        for (row, sized) in laid.iter().zip(&sized) {
            let Some(sized) = sized else { continue };
            println!(
                "{:>3} {:<14?} x{:.2} (wanted x{:.2}) {:.2} m, reaching {:.2} m{}",
                row.index,
                row.kind,
                sized.factor(),
                sized.wanted,
                row.footprint.radius,
                row.footprint.extent(),
                sized
                    .stopped_by
                    .map_or(String::new(), |clash| format!(", stopped by {clash:?}"))
            );
        }
        let overlay = crate::dump::out_dir().join("scatter.json");
        let footprints: Vec<_> = laid.iter().map(|row| row.footprint).collect();
        std::fs::write(&overlay, overlay_json(&inputs, SCATTER, &footprints))
            .expect("write the overlay");
        println!("wrote {table} and {}", overlay.display());
    }

    /// The generated table: one footprint a line, each under a note of how
    /// it was sized.
    fn rows_source(laid: &[Laid], sized: &[Option<Grown>]) -> String {
        let mut text = String::from(
            "// Generated by `bake_footprints` (src/zone/footprint_bake.rs); do not edit by hand.\n\
             // One footprint per row of `placements()`, in save order: radius (the mean\n\
             // reach, m), then each harmonic's amplitude and phase, k = 2..=5.\n&[\n",
        );
        for (i, row) in laid.iter().enumerate() {
            let note = match (FOOTPRINTS.get(i), sized[i]) {
                (Some(_), _) => committed_note(row),
                (None, Some(sized)) => {
                    let stop = sized.stopped_by.map_or(String::new(), |clash| {
                        format!(", shrunk from x{:.2}: {clash:?}", sized.wanted)
                    });
                    format!(
                        "{:?} x{:.2} of {} m, reaching {:.2} m{stop}",
                        row.kind,
                        sized.factor(),
                        row.base,
                        row.footprint.extent()
                    )
                }
                (None, None) if designed(row.index).is_some() => format!(
                    "{:?}, a maze wall's round {:.2} m",
                    row.kind, row.footprint.radius
                ),
                (None, None) => format!(
                    "{:?}, authored {} m, reaching {:.2} m",
                    row.kind,
                    row.base,
                    row.footprint.extent()
                ),
            };
            let terms: Vec<String> = row
                .footprint
                .shape
                .0
                .iter()
                .map(|term| format!("{term:.4}"))
                .collect();
            text.push_str(&format!(
                "    // {i}: {note}\n    Footprint::new({:.2}, [{}]),\n",
                row.footprint.radius,
                terms.join(", ")
            ));
        }
        text.push_str("]\n");
        text
    }

    fn committed_note(row: &Laid) -> String {
        format!(
            "{:?}, {:.2} m, reaching {:.2} m",
            row.kind,
            row.footprint.radius,
            row.footprint.extent()
        )
    }
}
