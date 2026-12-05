//! The artifacts' offline bake (design 9): where each anomaly's brood lies,
//! just outside its edge, and where the loose ones lie in the open. It reads
//! the anomaly table (`placements`), the scatter bake's world (`Inputs`: the
//! terrain and the marked routes) and the colliders the running game dumps
//! (`--dump-colliders`), and writes the game's table, `artifacts/rows.rs`.
//! Nothing here runs in the game.
//!
//! ```text
//! cargo run --profile playtest -- --dump-colliders target/world-dump/colliders.csv
//! cargo test --release bake_artifacts -- --ignored --nocapture
//! python3 tools/plot_scatter_overlay.py --artifacts --scale 2
//! ```
//!
//! The first bake of the rows by human leftovers (`sited`) only appends them
//! to the committed table; later bakes (`rebake`) keep them where they lie.
//!
//! Files land beside the world dumps (`crate::dump::out_dir`): the bake reads
//! `colliders.csv` there and writes `artifacts.json` (every artifact, for the
//! overlay). The table is only ever appended to: the bake refuses to write
//! rows that do not begin with the committed ones.

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::ops::RangeInclusive;

use bevy::prelude::*;

use super::anomalies::{AnomalyKind, placements};
use super::artifacts::{ArtifactKind, ArtifactRow, LOOSE, NEST, SITED, brood, pick};
use super::bake::{Inputs, lattice, playable, zone_window};
use super::field::{footprint_edge, footprint_offset};
use super::footprint::Footprint;
use super::stash::STASHES;
use crate::assets::zone::ZoneProp;
use crate::world::{
    Ground, RAILWAY, STEP_HEIGHT, Terrain, grade, in_yard, lattice_hash, polyline_distance,
    prop_spots, zone_footprints,
};

/// Any two artifacts lie this far apart at least, the loose ones `LOOSE_APART`.
pub(crate) const APART: f32 = 2.0;
pub(crate) const LOOSE_APART: f32 = 150.0;
/// How many lie loose in the open.
pub(crate) const LOOSE_COUNT: usize = 12;
/// An artifact keeps this far from a marked route's middle line, outside
/// every other anomaly's edge by `FOOTPRINT_GAP`, and on ground no steeper.
const ROUTE_GAP: f32 = 8.0;
/// The railway's bed is no lane (the grinders lie on it): a road refuses an
/// artifact only farther than this from the railway's middle line.
const RAILWAY_BED: f32 = 6.0;
pub(crate) const FOOTPRINT_GAP: f32 = 1.0;
const STEEPEST: f32 = 0.6;
/// A loose one keeps this far from every anomaly's edge and every route.
pub(crate) const LOOSE_FOOTPRINT_GAP: f32 = 25.0;
const LOOSE_ROUTE_GAP: f32 = 15.0;
/// The body that reaches it: its radius, and how high above the ground a
/// collider blocks it.
const BODY_RADIUS: f32 = 0.35;
const BODY_HEIGHT: f32 = 1.8;
/// The share of the wide anomalies (`broods_twice`) that breed a second.
const SECOND: f32 = 0.25;
const SEED: u32 = 0xA27_1FAC;
/// The Garage's rows (Chapter 1's story set, the full empty its own) and the
/// crater's seal (the Golden Sphere's guard) breed nothing.
const GARAGE: RangeInclusive<u16> = 9..=12;
const SEAL: u16 = 40;
/// A nest is searched on this many bearings round the footprint, at this
/// many depths across the `NEST` band.
const BEARINGS: usize = 36;
const DEPTHS: usize = 4;

/// One anomaly as the bake measures it: its own footprint (`footprint.rs`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Measured {
    pub index: u16,
    pub kind: AnomalyKind,
    pub center: Vec3,
    pub footprint: Footprint,
    /// A bolt's partner pole, world XZ.
    pub link: Option<Vec2>,
}

impl Measured {
    /// Signed distance from the ground at `at` to its edge (negative inside),
    /// as `effect` judges it.
    pub(crate) fn edge(&self, terrain: &Terrain, at: Vec2) -> f32 {
        let point = at.extend(terrain.mesh_height_at(at)).xzy();
        let (offset, height) = footprint_offset(self.center, self.link, point);
        footprint_edge(self.footprint, self.kind.reach(), offset, height)
    }
}

/// Every anomaly's footprint, in placement order.
pub(crate) fn footprints(terrain: &Terrain) -> Vec<Measured> {
    let all = placements(terrain);
    all.iter()
        .enumerate()
        .map(|(index, placement)| Measured {
            index: index as u16,
            kind: placement.kind,
            center: placement.at,
            footprint: Footprint {
                radius: placement.radius,
                shape: placement.shape,
            },
            link: placement
                .link
                .and_then(|partner| all.get(usize::from(partner)))
                .map(|partner| partner.at.xz()),
        })
        .collect()
}

/// Why no artifact may lie on a spot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Refusal {
    /// Harmont's side, the wall's foot or the edge mist.
    Outside,
    Yard,
    Water,
    /// On a road, its shoulder or the railway bed.
    Road,
    /// Within `ROUTE_GAP` of a marked route.
    Route,
    Steep,
    /// In another anomaly's footprint, or within `FOOTPRINT_GAP` of it.
    Footprint,
    /// Inside a collider.
    Collider,
    /// Loose only: in a site, or too near an anomaly or a route.
    Site,
    Anomaly,
}

/// The ground at `at` an artifact may lie on, born of anomaly `own` (none
/// for a loose one), or why not.
pub(crate) fn artifact_ground(
    inputs: &Inputs,
    all: &[Measured],
    pillars: &Pillars,
    at: Vec2,
    own: Option<u16>,
) -> Result<(), Refusal> {
    let terrain = &inputs.terrain;
    if !playable(at) {
        return Err(Refusal::Outside);
    }
    let ground = Ground::at(terrain, at);
    if in_yard(at) || ground.base_mask > 0.0 {
        Err(Refusal::Yard)
    } else if ground.water_depth > 0.0 {
        Err(Refusal::Water)
    } else if ground.road_mask > 0.0 && polyline_distance(&RAILWAY, at) > RAILWAY_BED {
        Err(Refusal::Road)
    } else if route_distance(inputs, at) < ROUTE_GAP {
        Err(Refusal::Route)
    } else if grade(terrain, at) > STEEPEST {
        Err(Refusal::Steep)
    } else if all
        .iter()
        .any(|other| !kin(all, own, other) && other.edge(terrain, at) < FOOTPRINT_GAP)
    {
        Err(Refusal::Footprint)
    } else if pillars.blocks(at, ground.height) {
        Err(Refusal::Collider)
    } else {
        Ok(())
    }
}

/// The open ground a loose artifact asks for on top of `artifact_ground`:
/// out of the sites, well off every anomaly, the routes and the roads.
pub(crate) fn loose_ground(inputs: &Inputs, all: &[Measured], at: Vec2) -> Result<(), Refusal> {
    let terrain = &inputs.terrain;
    let ground = Ground::at(terrain, at);
    if ground.in_site {
        Err(Refusal::Site)
    } else if ground.road_distance.is_some() || route_distance(inputs, at) < LOOSE_ROUTE_GAP {
        Err(Refusal::Route)
    } else if all
        .iter()
        .any(|other| other.edge(terrain, at) < LOOSE_FOOTPRINT_GAP)
    {
        Err(Refusal::Anomaly)
    } else {
        Ok(())
    }
}

/// Whether `other` is anomaly `own` itself or, for a bolt, its partner pole:
/// the two share one footprint along the segment between them.
fn kin(all: &[Measured], own: Option<u16>, other: &Measured) -> bool {
    own.and_then(|index| all.get(usize::from(index)))
        .is_some_and(|own| own.index == other.index || own.link == Some(other.center.xz()))
}

fn route_distance(inputs: &Inputs, at: Vec2) -> f32 {
    inputs
        .routes()
        .iter()
        .map(|route| polyline_distance(route, at))
        .fold(f32::INFINITY, f32::min)
}

/// The static colliders the running game dumps, bucketed by `BUCKET` so a
/// spot asks only its own: each pillar sits in every bucket its circle,
/// widened by the body, reaches.
#[derive(Default)]
pub(crate) struct Pillars(HashMap<IVec2, Vec<DumpPillar>>);

#[derive(Clone, Copy, Debug)]
struct DumpPillar {
    at: Vec2,
    radius: f32,
    bottom: f32,
    top: f32,
}

const BUCKET: f32 = 8.0;

impl Pillars {
    /// The pillars of a `--dump-colliders` CSV that never moved.
    pub(crate) fn read(csv: &str) -> Self {
        let mut buckets: HashMap<IVec2, Vec<DumpPillar>> = HashMap::new();
        let rows = csv
            .lines()
            .filter(|line| !line.starts_with('#') && !line.starts_with("model,"));
        for line in rows {
            // The model's name may hold commas: read the numbers from the end.
            let fields: Vec<&str> = line.rsplitn(9, ',').collect();
            let [moving, _, top, bottom, radius, z, x, _, model] = fields[..] else {
                continue;
            };
            // The seven placeholder spheres this design replaced, in a dump
            // taken before it.
            if model == "artifact" {
                continue;
            }
            let numbers: Option<Vec<f32>> = [x, z, radius, bottom, top]
                .iter()
                .map(|value| value.parse().ok())
                .collect();
            let (Some(numbers), "0") = (numbers, moving) else {
                continue;
            };
            let pillar = DumpPillar {
                at: Vec2::new(numbers[0], numbers[1]),
                radius: numbers[2],
                bottom: numbers[3],
                top: numbers[4],
            };
            let reach = Vec2::splat(pillar.radius + BODY_RADIUS);
            let low = ((pillar.at - reach) / BUCKET).floor().as_ivec2();
            let high = ((pillar.at + reach) / BUCKET).floor().as_ivec2();
            for z in low.y..=high.y {
                for x in low.x..=high.x {
                    buckets.entry(IVec2::new(x, z)).or_default().push(pillar);
                }
            }
        }
        Self(buckets)
    }

    pub(crate) fn len(&self) -> usize {
        self.0.values().map(Vec::len).sum()
    }

    /// Whether a body reaching for `at` on ground at `ground` stands in a
    /// pillar: within its radius and the body's, overlapping the body's
    /// height above a step.
    pub(crate) fn blocks(&self, at: Vec2, ground: f32) -> bool {
        let bucket = (at / BUCKET).floor().as_ivec2();
        self.0.get(&bucket).is_some_and(|pillars| {
            pillars.iter().any(|pillar| {
                pillar.at.distance(at) < pillar.radius + BODY_RADIUS
                    && pillar.top > ground + STEP_HEIGHT
                    && pillar.bottom < ground + BODY_HEIGHT
            })
        })
    }
}

/// Whether an anomaly breeds at all (spec 9, R3).
pub(crate) fn breeds(footprint: &Measured) -> bool {
    !GARAGE.contains(&footprint.index)
        && footprint.index != SEAL
        && !brood(footprint.kind).is_empty()
}

/// The wide anomalies, which may breed a second.
fn broods_twice(kind: AnomalyKind) -> bool {
    matches!(
        kind,
        AnomalyKind::MosquitoBald
            | AnomalyKind::Lightning
            | AnomalyKind::HeatPatch
            | AnomalyKind::BurningFluff
    )
}

/// A spot on the table's 0.1 m grid, so the rules judge what is written.
fn snap(at: Vec2) -> Vec2 {
    (at * 10.0).round() / 10.0
}

fn roll(index: u16, salt: i32) -> f32 {
    lattice_hash(i32::from(index), salt, SEED)
}

/// Where `kind`, the `slot`th of `footprint`'s brood, nests: the first legal
/// spot in the `NEST` band, from a bearing and a depth the anomaly's index
/// chooses, apart from every artifact `chosen`.
pub(crate) fn nest(
    inputs: &Inputs,
    all: &[Measured],
    pillars: &Pillars,
    chosen: &[ArtifactRow],
    footprint: &Measured,
    kind: ArtifactKind,
    slot: i32,
) -> Option<ArtifactRow> {
    let terrain = &inputs.terrain;
    let turn = roll(footprint.index, 2 * slot + 1);
    let first_depth = (roll(footprint.index, 2 * slot + 2) * DEPTHS as f32) as usize;
    let band = NEST.1 - NEST.0;
    (0..BEARINGS)
        .flat_map(|bearing| (0..DEPTHS).map(move |depth| (bearing, depth)))
        .map(|(bearing, depth)| {
            let angle = TAU * (turn + bearing as f32 / BEARINGS as f32);
            let depth = (first_depth + depth) % DEPTHS;
            let beyond = NEST.1 - band * (depth as f32 + 0.5) / DEPTHS as f32;
            let bearing = Vec2::from_angle(angle);
            let reach = footprint.footprint.reach_toward(bearing);
            snap(footprint.center.xz() + bearing * (reach + beyond))
        })
        .find(|&at| {
            (NEST.0..=NEST.1).contains(&footprint.edge(terrain, at))
                && chosen.iter().all(|other| other.at.distance(at) >= APART)
                && artifact_ground(inputs, all, pillars, at, Some(footprint.index)).is_ok()
        })
        .map(|at| ArtifactRow {
            kind,
            at,
            from: Some(footprint.index),
            sited: false,
        })
}

/// The loose ones: lattice spots in an order a hash of their cell chooses,
/// each taken where the open ground and the spacing allow.
pub(crate) fn loose(
    inputs: &Inputs,
    all: &[Measured],
    pillars: &Pillars,
    chosen: &[ArtifactRow],
) -> Vec<ArtifactRow> {
    loose_from(inputs, all, pillars, chosen, Vec::new(), LOOSE_COUNT)
}

/// `found` (loose ones already lying) and more, in the lattice's hashed
/// order, until `count` lie loose.
fn loose_from(
    inputs: &Inputs,
    all: &[Measured],
    pillars: &Pillars,
    chosen: &[ArtifactRow],
    mut found: Vec<ArtifactRow>,
    count: usize,
) -> Vec<ArtifactRow> {
    let (min, max) = zone_window();
    let mut spots: Vec<_> = lattice(min, max)
        .map(|spot| (lattice_hash(spot.cell.x, spot.cell.y, SEED + 1), spot))
        .collect();
    spots.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (order, spot) in spots {
        if found.len() >= count {
            break;
        }
        let at = snap(spot.at);
        let spaced = found.iter().all(|row| row.at.distance(at) >= LOOSE_APART)
            && chosen.iter().all(|row| row.at.distance(at) >= APART);
        if spaced
            && loose_ground(inputs, all, at).is_ok()
            && artifact_ground(inputs, all, pillars, at, None).is_ok()
        {
            let kind = pick(&LOOSE, (order * 7919.0).fract()).expect("loose kinds are common");
            found.push(ArtifactRow::loose(kind, at.x, at.y));
        }
    }
    found
}

/// How many lie by human leftovers at least: three times the loose ones.
pub(crate) const SITED_COUNT: usize = 3 * LOOSE_COUNT;
/// Two sited ones keep this far apart, so a place's pair is not a pile and
/// the ones of near places spread.
pub(crate) const SITED_APART: f32 = 8.0;
/// A leftover's artifact lies on a ring of this many bearings, at depths
/// of `SITED_STEP` from the leftover's own `near` out to `SITED_REACH` past it.
const SITED_BEARINGS: usize = 24;
const SITED_STEP: f32 = 1.0;
pub(crate) const SITED_REACH: f32 = 16.0;
/// The standing room a lying artifact asks of its surroundings: this many of
/// `ROOM_POINTS` points `ROOM_RADIUS` round it are legal ground, so a
/// stalker can stand within reach of it (`collect::REACH`).
const ROOM_POINTS: usize = 8;
pub(crate) const ROOM_RADIUS: f32 = 0.8;
const ROOM_LEAST: usize = 3;

/// The human leftovers an artifact may lie by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Leftover {
    /// A site of the Zone (its ruins and yards): two each.
    Site,
    /// A watchtower, warehouse or hydraulic lift of the dressing.
    Building,
    /// A car, a wagon, a truck or a galosh left lying.
    Wreck,
    /// A stalker's stash.
    Stash,
    /// A stalker's gear lying about: papers, a table, a rubber suit.
    Gear,
}

impl Leftover {
    /// How many places of this kind the bake lays artifacts by (a hash of
    /// each place's spot picks which), and how many artifacts each place gets.
    fn quota(self) -> (usize, usize) {
        match self {
            Self::Site => (usize::MAX, 2),
            Self::Building => (6, 1),
            Self::Wreck => (14, 1),
            Self::Stash => (8, 1),
            Self::Gear => (6, 1),
        }
    }
}

/// A place an artifact may lie by: its middle and how near its first ring is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Anchor {
    pub at: Vec2,
    pub near: f32,
    pub kind: Leftover,
}

fn leftover_of(prop: ZoneProp) -> Option<(Leftover, f32)> {
    use ZoneProp::*;
    match prop {
        StationWagon | Sedan | Flatbed | Tanker | Boxcar | TankWagon | BogieWreck | QuarryTruck
        | Galosh => Some((Leftover::Wreck, 3.5)),
        Watchtower | Warehouse | HydraulicLift => Some((Leftover::Building, 4.0)),
        PapersAndBoards | TableClutter | RubberSuit => Some((Leftover::Gear, 1.5)),
        _ => None,
    }
}

/// Every place of the Zone an artifact may lie by, by kind and in a stable
/// order: the sites, then the dressing's props, then the stashes.
pub(crate) fn anchors() -> Vec<Anchor> {
    let sites = zone_footprints().map(|(at, footprint)| Anchor {
        at,
        near: (footprint * 0.5).clamp(3.0, 12.0),
        kind: Leftover::Site,
    });
    let props = prop_spots()
        .filter_map(|(prop, at)| leftover_of(prop).map(|(kind, near)| Anchor { at, near, kind }));
    let stashes = STASHES.iter().map(|stash| Anchor {
        at: stash.at,
        near: 1.5,
        kind: Leftover::Stash,
    });
    sites
        .chain(props)
        .chain(stashes)
        .filter(|anchor| playable(anchor.at))
        .collect()
}

/// The anchors the bake lies by, each kind cut to its quota in a hash's order.
fn quota(anchors: &[Anchor]) -> Vec<(Anchor, usize)> {
    let mut chosen = Vec::new();
    for kind in [
        Leftover::Site,
        Leftover::Building,
        Leftover::Wreck,
        Leftover::Stash,
        Leftover::Gear,
    ] {
        let (places, each) = kind.quota();
        let mut of_kind: Vec<_> = anchors.iter().filter(|a| a.kind == kind).collect();
        of_kind.sort_by(|a, b| spot_hash(a.at).total_cmp(&spot_hash(b.at)));
        chosen.extend(
            of_kind
                .into_iter()
                .take(places)
                .flat_map(|a| (0..each).map(move |slot| (*a, slot))),
        );
    }
    chosen
}

fn spot_hash(at: Vec2) -> f32 {
    lattice_hash(at.x.round() as i32, at.y.round() as i32, SEED + 2)
}

/// Whether a stalker can stand within reach of `at`: some of the points
/// round it are legal ground for an artifact too.
pub(crate) fn standing_room(
    inputs: &Inputs,
    all: &[Measured],
    pillars: &Pillars,
    at: Vec2,
) -> bool {
    (0..ROOM_POINTS)
        .filter(|point| {
            let angle = TAU * *point as f32 / ROOM_POINTS as f32;
            let stand = at + Vec2::from_angle(angle) * ROOM_RADIUS;
            artifact_ground(inputs, all, pillars, stand, None).is_ok()
        })
        .count()
        >= ROOM_LEAST
}

/// Where the `slot`th artifact by `anchor` lies: the nearest legal spot on
/// rings round it, from a bearing its place and slot choose, apart from every
/// artifact `chosen`, with room to stand within reach.
pub(crate) fn lie_by(
    inputs: &Inputs,
    all: &[Measured],
    pillars: &Pillars,
    chosen: &[ArtifactRow],
    anchor: &Anchor,
    slot: usize,
) -> Option<Vec2> {
    let turn = lattice_hash(
        anchor.at.x.round() as i32,
        anchor.at.y.round() as i32,
        SEED + 3 + slot as u32,
    );
    let steps = (SITED_REACH / SITED_STEP) as usize;
    (0..steps)
        .flat_map(|step| (0..SITED_BEARINGS).map(move |bearing| (step, bearing)))
        .map(|(step, bearing)| {
            let angle = TAU * (turn + bearing as f32 / SITED_BEARINGS as f32);
            snap(anchor.at + Vec2::from_angle(angle) * (anchor.near + step as f32 * SITED_STEP))
        })
        .find(|&at| {
            chosen
                .iter()
                .all(|row| row.at.distance(at) >= if row.sited { SITED_APART } else { APART })
                && artifact_ground(inputs, all, pillars, at, None).is_ok()
                && standing_room(inputs, all, pillars, at)
        })
}

/// The artifacts lying by human leftovers, appended after `chosen`: one or
/// two by each place the quotas pick, of the common kinds with a few
/// uncommon (`SITED`), by the hash of their spot. Returns the places that
/// found no legal ground, too.
pub(crate) fn sited(
    inputs: &Inputs,
    all: &[Measured],
    pillars: &Pillars,
    chosen: &[ArtifactRow],
) -> (Vec<ArtifactRow>, Vec<Anchor>) {
    let mut found: Vec<ArtifactRow> = Vec::new();
    let mut barren = Vec::new();
    for (anchor, slot) in quota(&anchors()) {
        let taken: Vec<ArtifactRow> = chosen.iter().chain(&found).copied().collect();
        match lie_by(inputs, all, pillars, &taken, &anchor, slot) {
            Some(at) => {
                let kind = pick(&SITED, spot_hash(at)).expect("sited kinds are not rare");
                found.push(ArtifactRow::sited(kind, at.x, at.y));
            }
            None => barren.push(anchor),
        }
    }
    (found, barren)
}

/// An anomaly that should have bred and found no legal nest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Barren {
    pub index: u16,
    pub kind: AnomalyKind,
    pub slot: i32,
}

/// The whole table: each breeding anomaly's brood in placement order, then
/// the loose ones; and the anomalies left barren.
pub(crate) fn select(
    inputs: &Inputs,
    all: &[Measured],
    pillars: &Pillars,
) -> (Vec<ArtifactRow>, Vec<Barren>) {
    let mut chosen: Vec<ArtifactRow> = Vec::new();
    let mut barren = Vec::new();
    for footprint in all.iter().filter(|footprint| breeds(footprint)) {
        let twice = broods_twice(footprint.kind) && roll(footprint.index, 0) < SECOND;
        for slot in 0..if twice { 2 } else { 1 } {
            let Some(kind) = pick(brood(footprint.kind), roll(footprint.index, 100 + slot)) else {
                continue;
            };
            match nest(inputs, all, pillars, &chosen, footprint, kind, slot) {
                Some(row) => chosen.push(row),
                None => barren.push(Barren {
                    index: footprint.index,
                    kind: footprint.kind,
                    slot,
                }),
            }
        }
    }
    let loose = loose(inputs, all, pillars, &chosen);
    chosen.extend(loose);
    (chosen, barren)
}

/// The committed table rebaked in place for anomalies whose footprints
/// changed. The save keys artifacts by row, so every row keeps its id, kind
/// and source: a born one still just outside its anomaly's edge (and on legal
/// ground) stays, else it nests again at the new edge in its slot; a loose
/// one stays where its ground still allows, else takes the next open spot.
/// A sited row (by a leftover) is kept as it lies. A breeding anomaly with a slot no row fills tries again, appended. With
/// the slots left barren and the ids moved.
pub(crate) fn rebake(
    inputs: &Inputs,
    all: &[Measured],
    pillars: &Pillars,
    committed: &[ArtifactRow],
) -> (Vec<ArtifactRow>, Vec<Barren>, Vec<usize>) {
    let terrain = &inputs.terrain;
    let (mut rows, mut barren, mut moved) = (Vec::new(), Vec::new(), Vec::new());
    for (id, row) in committed.iter().enumerate() {
        if row.sited {
            // Appended after the rest; `sited` placed it clear of everything.
            rows.push(*row);
            continue;
        }
        let others: Vec<ArtifactRow> = rows.iter().chain(&committed[id + 1..]).copied().collect();
        let apart = |least: f32, loose_only: bool| {
            others
                .iter()
                .filter(|other| !loose_only || other.is_loose())
                .all(|other| other.at.distance(row.at) >= least)
        };
        let stays = apart(APART, false)
            && artifact_ground(inputs, all, pillars, row.at, row.from).is_ok()
            && match row.from {
                Some(index) => {
                    (NEST.0..=NEST.1).contains(&all[usize::from(index)].edge(terrain, row.at))
                }
                None => loose_ground(inputs, all, row.at).is_ok() && apart(LOOSE_APART, true),
            };
        if stays {
            rows.push(*row);
            continue;
        }
        moved.push(id);
        let again = match row.from {
            Some(index) => {
                let slot = committed[..id]
                    .iter()
                    .filter(|r| r.from == Some(index))
                    .count();
                let own = &all[usize::from(index)];
                nest(inputs, all, pillars, &others, own, row.kind, slot as i32)
            }
            None => {
                let lying: Vec<_> = others.iter().filter(|o| o.is_loose()).copied().collect();
                let count = lying.len() + 1;
                loose_from(inputs, all, pillars, &others, lying, count)
                    .pop()
                    .map(|spot| ArtifactRow {
                        kind: row.kind,
                        ..spot
                    })
            }
        };
        match (again, row.from) {
            (Some(again), _) => rows.push(again),
            (None, from) => {
                // Kept where it lay, and reported: its id must not go.
                let index = from.unwrap_or(u16::MAX);
                let kind = from.map_or(AnomalyKind::Shadow, |i| all[usize::from(i)].kind);
                barren.push(Barren {
                    index,
                    kind,
                    slot: -1,
                });
                rows.push(*row);
            }
        }
    }
    for footprint in all.iter().filter(|footprint| breeds(footprint)) {
        let twice = broods_twice(footprint.kind) && roll(footprint.index, 0) < SECOND;
        let have = rows
            .iter()
            .filter(|r| r.from == Some(footprint.index))
            .count();
        for slot in have as i32..if twice { 2 } else { 1 } {
            let Some(kind) = pick(brood(footprint.kind), roll(footprint.index, 100 + slot)) else {
                continue;
            };
            match nest(inputs, all, pillars, &rows, footprint, kind, slot) {
                Some(row) => rows.push(row),
                None => barren.push(Barren {
                    index: footprint.index,
                    kind: footprint.kind,
                    slot,
                }),
            }
        }
    }
    (rows, barren, moved)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::super::artifacts::ARTIFACTS;
    use super::super::scatter::FIRST;
    use super::*;

    const CSV: &str = "# complete: yes\n\
        model,pillar_index,x,z,radius,bottom,top,collider,moving\n\
        Rocks,0,10.0,10.0,1.0,0.0,2.0,0,0\n\
        \"a, b\",0,20.0,10.0,1.0,0.0,0.2,1,0\n\
        Sedan,0,30.0,10.0,1.0,0.0,2.0,2,1\n";

    #[test]
    fn a_dumped_pillar_blocks_a_body_but_not_a_step_or_a_moving_one() {
        let pillars = Pillars::read(CSV);
        assert_eq!(pillars.len(), 2, "the moving sedan is left out");
        assert!(pillars.blocks(Vec2::new(10.0, 11.2), 0.0), "beside a rock");
        assert!(!pillars.blocks(Vec2::new(10.0, 11.5), 0.0), "clear of it");
        assert!(!pillars.blocks(Vec2::new(10.0, 10.0), 3.0), "on top of it");
        assert!(!pillars.blocks(Vec2::new(20.0, 10.0), 0.0), "a step");
        assert!(!pillars.blocks(Vec2::new(30.0, 10.0), 0.0), "a parked car");
    }

    #[test]
    fn the_garage_the_seal_and_the_shimmer_breed_nothing() {
        let all = footprints(&Terrain::new());
        let barren: Vec<u16> = all
            .iter()
            .filter(|footprint| !breeds(footprint))
            .map(|footprint| footprint.index)
            .collect();
        assert!(barren.contains(&9) && barren.contains(&12) && barren.contains(&SEAL));
        let shimmers = all
            .iter()
            .filter(|footprint| footprint.kind == AnomalyKind::CrawlingShimmer);
        assert!(shimmers.clone().count() > 0);
        assert!(shimmers.clone().all(|footprint| !breeds(footprint)));
        assert_eq!(barren.len(), GARAGE.count() + 1 + shimmers.count());
    }

    #[test]
    fn a_nest_lies_just_outside_the_edge_of_an_open_bald() {
        let inputs = Inputs::new();
        let all = footprints(&inputs.terrain);
        // The scatter's first bald, out on open ground.
        let bald = all
            .iter()
            .find(|footprint| footprint.index == 41)
            .expect("row 41");
        assert_eq!(bald.kind, AnomalyKind::MosquitoBald);
        let row = nest(
            &inputs,
            &all,
            &Pillars::default(),
            &[],
            bald,
            ArtifactKind::Empty,
            0,
        )
        .expect("an open bald has room");
        let edge = bald.edge(&inputs.terrain, row.at);
        assert!((NEST.0..=NEST.1).contains(&edge), "{edge:.2} m");
        assert_eq!(row.from, Some(41));
        // A second keeps its distance from the first.
        let again = nest(
            &inputs,
            &all,
            &Pillars::default(),
            &[row],
            bald,
            ArtifactKind::Empty,
            0,
        )
        .expect("room for two");
        assert!(again.at.distance(row.at) >= APART);
    }

    #[test]
    fn a_bolt_s_nest_keeps_off_the_segment_between_its_poles() {
        let inputs = Inputs::new();
        let all = footprints(&inputs.terrain);
        let bolt = all
            .iter()
            .find(|footprint| footprint.link.is_some() && footprint.index >= FIRST)
            .expect("a linked bolt in the scatter, off the routes");
        let row = nest(
            &inputs,
            &all,
            &Pillars::default(),
            &[],
            bolt,
            ArtifactKind::SoSo,
            0,
        )
        .expect("room by a pole");
        let edge = bolt.edge(&inputs.terrain, row.at);
        assert!((NEST.0..=NEST.1).contains(&edge), "{edge:.2} m");
    }

    /// The full bake: `cargo test --release bake_artifacts -- --ignored --nocapture`.
    #[test]
    #[ignore = "bakes the Zone's artifacts from the anomalies and the colliders dump"]
    fn bake_artifacts() {
        let inputs = Inputs::new();
        let all = footprints(&inputs.terrain);
        let dump = crate::dump::out_dir().join("colliders.csv");
        let csv = std::fs::read_to_string(&dump).unwrap_or_else(|_| {
            panic!(
                "no {}: run `cargo run --profile playtest -- --dump-colliders {0}` first",
                dump.display()
            )
        });
        assert!(
            csv.lines().any(|line| line == "# complete: yes"),
            "the colliders dump timed out somewhere: run it again"
        );
        let pillars = Pillars::read(&csv);
        println!("{} static pillars from {}", pillars.len(), dump.display());

        // The save keys artifacts by row: a bake keeps every committed id's
        // kind and source, moving it only to its anomaly's new edge. The
        // first bake of the ones by human leftovers only appends: the
        // committed rows stay where they lie.
        let (mut rows, barren) = if ARTIFACTS.is_empty() {
            select(&inputs, &all, &pillars)
        } else if ARTIFACTS.iter().all(|row| !row.sited) {
            (ARTIFACTS.to_vec(), Vec::new())
        } else {
            let (rows, barren, moved) = rebake(&inputs, &all, &pillars, ARTIFACTS);
            println!("moved {} ids: {moved:?}", moved.len());
            (rows, barren)
        };
        // The ones by human leftovers are appended once; later bakes keep them.
        if rows.iter().all(|row| !row.sited) {
            let (found, none) = sited(&inputs, &all, &pillars, &rows);
            println!("{} places found no legal ground: {none:?}", none.len());
            assert!(found.len() >= SITED_COUNT, "only {} sited", found.len());
            rows.extend(found);
        }
        assert!(
            rows.iter()
                .zip(ARTIFACTS)
                .all(|(row, was)| row.kind == was.kind && row.from == was.from),
            "this bake would change a committed artifact's kind or source"
        );
        report(&all, &rows, &barren);
        let table = concat!(env!("CARGO_MANIFEST_DIR"), "/src/zone/artifacts/rows.rs");
        std::fs::write(table, rows_source(&inputs, &all, &rows)).expect("write the table");
        let overlay = crate::dump::out_dir().join("artifacts.json");
        std::fs::write(&overlay, overlay_json(&rows)).expect("write the overlay");
        println!("wrote {table} and {}", overlay.display());
    }

    fn report(all: &[Measured], rows: &[ArtifactRow], barren: &[Barren]) {
        let mut by_kind = BTreeMap::new();
        let mut by_anomaly = BTreeMap::new();
        let mut by_tier = BTreeMap::new();
        for row in rows {
            *by_kind.entry(format!("{:?}", row.kind)).or_insert(0) += 1;
            *by_tier.entry(format!("{:?}", row.kind.tier())).or_insert(0) += 1;
            let from = row
                .from
                .map_or(if row.sited { "sited" } else { "loose" }.into(), |index| {
                    format!("{:?}", all[usize::from(index)].kind)
                });
            *by_anomaly.entry(from).or_insert(0) += 1;
        }
        println!("{} artifacts", rows.len());
        println!("by kind: {by_kind:?}");
        println!("by anomaly: {by_anomaly:?}");
        println!("by tier: {by_tier:?}");
        println!("barren: {barren:?}");
    }

    fn rows_source(inputs: &Inputs, all: &[Measured], rows: &[ArtifactRow]) -> String {
        let mut text = String::from(
            "// Generated by `bake_artifacts` (src/zone/artifact_bake.rs); do not edit by hand.\n\
             // The save keys artifacts by row: a later bake may only append.\n&[\n",
        );
        for (id, row) in rows.iter().enumerate() {
            let (note, call) = match row.from {
                Some(index) => {
                    let footprint = &all[usize::from(index)];
                    let edge = footprint.edge(&inputs.terrain, row.at);
                    (
                        format!("{:?} {index}, {:.1} m outside", footprint.kind, edge),
                        format!(
                            "ArtifactRow::born({:?}, {:.1}, {:.1}, {index})",
                            row.kind, row.at.x, row.at.y
                        ),
                    )
                }
                None if row.sited => {
                    let near = anchors()
                        .into_iter()
                        .min_by(|a, b| a.at.distance(row.at).total_cmp(&b.at.distance(row.at)))
                        .map_or("nothing".into(), |a| {
                            format!("{:?} {:.1} m off", a.kind, a.at.distance(row.at))
                        });
                    (
                        format!("by a leftover: {near}"),
                        format!(
                            "ArtifactRow::sited({:?}, {:.1}, {:.1})",
                            row.kind, row.at.x, row.at.y
                        ),
                    )
                }
                None => (
                    "loose".to_string(),
                    format!(
                        "ArtifactRow::loose({:?}, {:.1}, {:.1})",
                        row.kind, row.at.x, row.at.y
                    ),
                ),
            };
            text.push_str(&format!("    // {id}: {note}\n    {call},\n"));
        }
        text.push_str("]\n");
        text
    }

    fn overlay_json(rows: &[ArtifactRow]) -> String {
        let rows: Vec<_> = rows
            .iter()
            .enumerate()
            .map(|(id, row)| {
                let from = row.from.map_or("null".into(), |index| index.to_string());
                format!(
                    "{{\"id\":{id},\"kind\":\"{:?}\",\"tier\":\"{:?}\",\"x\":{:.1},\"z\":{:.1},\"from\":{from},\"sited\":{}}}",
                    row.kind,
                    row.kind.tier(),
                    row.at.x,
                    row.at.y,
                    row.sited
                )
            })
            .collect();
        format!(
            "{{\"source\":\"{}\",\"artifacts\":[{}]}}\n",
            crate::dump::source(),
            rows.join(",")
        )
    }
}
