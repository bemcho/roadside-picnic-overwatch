//! Chapter 4's hazards along the walk to the Golden Sphere: the rows appended
//! to `placements()` (so they stay in the Zone for good, before and after the
//! chapter), the inviting openings the eye reads as the easy way, Arthur's
//! two panic beats and the grinder at the head of the crater's last lap.
//!
//! Two rules hold on the table (tested below): never pass between two
//! things (every pair of hazards that show from afar with a gap under 8 m
//! between their edges hides a third in it, or is a linked pair whose bolt
//! arcs across), and if it looks easy, 85% chance it is deadly (17 of the
//! 20 openings are trapped).

use std::f32::consts::PI;

use bevy::prelude::*;
use bevy::world_serialization::WorldAssetRoot;

use super::ZoneRoot;
use super::anomalies::AnomalyKind::*;
use super::anomalies::{AnomalyKind, Placement, RAMP_GRINDER_RADIUS, Temper};
use crate::assets;
use crate::world::{Collider, Footing, Pillar, Terrain, Unclimbable, Underfoot};

/// One hazard on the walk: what, where, how far it reaches when not its
/// kind's, how it keeps watch, its linked partner (an index into `ROWS`)
/// and, for a shimmer, its trigger and the line it is sent across.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Row {
    pub kind: AnomalyKind,
    pub at: Vec2,
    pub radius: Option<f32>,
    pub temper: Temper,
    pub link: Option<usize>,
    pub sends: Option<(Vec2, Vec2)>,
}

impl Row {
    pub(super) const fn new(kind: AnomalyKind, x: f32, z: f32) -> Self {
        Self {
            kind,
            at: Vec2::new(x, z),
            radius: None,
            temper: Temper::Always,
            link: None,
            sends: None,
        }
    }

    /// Dormant until a living body crosses it.
    const fn sleeper(self) -> Self {
        Self {
            temper: Temper::Sleeper,
            ..self
        }
    }

    /// Linked to `ROWS[partner]`: a bolt arcs between them.
    const fn linked(self, partner: usize) -> Self {
        Self {
            link: Some(partner),
            ..self
        }
    }

    /// Reaching `radius` instead of its kind's.
    const fn reaching(self, radius: f32) -> Self {
        Self {
            radius: Some(radius),
            ..self
        }
    }

    /// Sent across `through` once the stalker comes by `trigger`.
    const fn sends(self, trigger: Vec2, through: Vec2) -> Self {
        Self {
            sends: Some((trigger, through)),
            ..self
        }
    }

    /// How far it reaches across the ground.
    pub(crate) fn reach(&self) -> f32 {
        self.radius.unwrap_or(self.kind.radius())
    }
}

/// Ground the eye reads as the easy way, and whether a hazard waits on it:
/// design data the tests hold the rows to.
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Opening {
    pub at: Vec2,
    pub trapped: bool,
}

#[cfg(test)]
impl Opening {
    const fn new(x: f32, z: f32, trapped: bool) -> Self {
        Self {
            at: Vec2::new(x, z),
            trapped,
        }
    }
}

/// One of Arthur's bolts: where on the trail he panics, and where he runs,
/// inside the hazard.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PanicBeat {
    pub at: Vec2,
    pub toward: Vec2,
}

/// Arthur's two bolts on the Ridge: into the heat patch, and into the
/// lightning in the hollow.
pub(crate) const PANIC_BEATS: [PanicBeat; 2] = [
    // track 1900 m, 7 m outside the heat patch's reach; the mark 1.5 m in
    PanicBeat {
        at: Vec2::new(-649.7, -173.6),
        toward: Vec2::new(-641.8, -170.5),
    },
    // track 2128 m, 7 m outside the hollow's lightning; the mark 1.5 m in
    PanicBeat {
        at: Vec2::new(-727.5, 40.7),
        toward: Vec2::new(-735.5, 37.6),
    },
];

/// The grinder at the head of the crater's last lap, where the Sphere first
/// comes into view on the way down: crater-ramp metre 462, the first point a
/// 1.6 m eye sees the Sphere from (ray-marched once on the rendered ground).
const RAMP_GRINDER: Vec2 = Vec2::new(-1246.2, 88.3);

/// The grinder whose reach spans the crater road's bed.
pub(crate) fn ramp_grinder() -> Vec2 {
    RAMP_GRINDER
}

/// The hazards, leg by leg. Generated once from route coordinates (metres
/// along the Chapter 4 track, the quarry ramp or the crater ramp, and metres
/// to the left of it), clear of every collider in the dump; the comments keep
/// those coordinates. Indices are fixed: saves and links refer to them.
/// The derelict quarry excavator leaning over the ramp grinder: where it
/// stands, 13.5 m up the inner bank from the grinder and 0.5 m off the
/// road's bed, and its heading (the footing that leans least within 14 m of
/// the grinder, searched once on the rendered ground: 12 degrees).
const EXCAVATOR: (Vec2, f32) = (Vec2::new(-1233.2, 91.8), PI * 7.0 / 8.0);
/// The quarry vehicle's scale, as in the hangar yard.
const EXCAVATOR_SCALE: f32 = 9.0;
/// Its solid shape, in model units.
#[allow(clippy::approx_constant, reason = "Measured model coordinates")]
pub(crate) const EXCAVATOR_SHAPE: &[Pillar] = include!("../world/pillars/vehicle_quarry.rs");
/// Half its length and width on the ground, in model units.
const EXCAVATOR_FOOT: Vec2 = Vec2::new(0.51, 0.21);

/// The excavator's pose: on the rendered ground, leaning with the bank as
/// the ground under its four corners does.
pub(crate) fn excavator_pose(terrain: &Terrain) -> Transform {
    let (center, yaw) = EXCAVATOR;
    let turn = Rot2::radians(-yaw);
    let (along, across) = (turn * Vec2::X, turn * Vec2::Y);
    let foot = EXCAVATOR_FOOT * EXCAVATOR_SCALE;
    let ground = |at: Vec2| terrain.mesh_height_at(at);
    let rise = |axis: Vec2, half: f32| {
        (ground(center + axis * half) - ground(center - axis * half)) / (2.0 * half)
    };
    let x = Vec3::new(along.x, rise(along, foot.x), along.y).normalize();
    let z = Vec3::new(across.x, rise(across, foot.y), across.y).normalize();
    let y = z.cross(x).normalize();
    let corners = [-1.0, 1.0]
        .map(|a| [-1.0, 1.0].map(|w| ground(center + along * foot.x * a + across * foot.y * w)));
    let height = corners.iter().flatten().sum::<f32>() / 4.0;
    Transform::from_xyz(center.x, height, center.y)
        .with_rotation(Quat::from_mat3(&Mat3::from_cols(x, y, x.cross(y))))
        .with_scale(Vec3::splat(EXCAVATOR_SCALE))
}

/// Leaves the derelict excavator over the ramp grinder, for good, under the
/// Zone's one root (`spawn_anomalies` and `spawn_markers` look for a single).
pub(super) fn spawn_excavator(
    mut commands: Commands,
    server: Res<AssetServer>,
    terrain: Res<Terrain>,
    roots: Query<Entity, With<ZoneRoot>>,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    commands.spawn((
        ChildOf(root),
        Name::new("Quarry excavator"),
        WorldAssetRoot(server.load(GltfAssetLabel::Scene(0).from_asset(assets::VEHICLE_QUARRY))),
        excavator_pose(&terrain),
        Collider(EXCAVATOR_SHAPE),
        Unclimbable,
        Underfoot(Footing::Metal),
    ));
}

pub(crate) const ROWS: &[Row] = &[
    // 0: track 450 m, +0.0 m left: the lane on past the hole thicket
    Row::new(MosquitoBald, 676.0, -302.8).sleeper(),
    // 1: track 540 m, +9.0 m left: the gap in the scrub by the gun belt
    Row::new(MosquitoBald, 585.5, -305.1),
    // 2: track 700 m, -11.0 m left: a grinder in a yard by the fork
    Row::new(MeatGrinder, 430.3, -261.0),
    // 3: track 700 m, +4.5 m left: a ghost over boards across the way
    Row::new(MerryGhost, 427.4, -276.3),
    // 4: track 700 m, -3.2 m left: the clear lane between the yard and the boards
    Row::new(MosquitoBald, 428.9, -268.7),
    // 5: track 855 m, +15.0 m left: the dark corner by the rocks
    Row::new(SilverCobweb, 273.2, -253.6),
    // 6: track 893 m, -13.0 m left: the lee of the boulder
    Row::new(SilverCobweb, 243.1, -217.2),
    // 7: track 1005 m, -12.0 m left: the dry ditch out of the guns' sight
    Row::new(WitchsJelly, 134.2, -191.0),
    // 8: track 1120 m, +5.0 m left: the hollow road down to the rails
    Row::new(MosquitoBald, 18.6, -179.6).sleeper(),
    // 9: at (-144.0, -136.8): the level crossing
    Row::new(MosquitoBald, -144.0, -136.8),
    // 10: at (-136.8, -151.1): walking the rails' bed south
    Row::new(MosquitoBald, -136.8, -151.1).sleeper(),
    // 11: track 1395 m, +24.0 m left
    Row::new(CrawlingShimmer, -246.5, -180.5)
        .sends(Vec2::new(-194.1, -157.3), Vec2::new(-233.7, -160.2)),
    // 12: track 1514 m, -18.0 m left
    Row::new(WitchsJelly, -332.1, -87.1),
    // 13: track 1540 m, +9.0 m left
    Row::new(WitchsJelly, -361.0, -117.2),
    // 14: track 1527 m, -5.0 m left: the stepping stones between the pools
    Row::new(WitchsJelly, -351.5, -100.6),
    // 15: track 1600 m, -12.0 m left: the dry line through the reeds
    Row::new(MosquitoBald, -426.3, -113.6),
    // 16: track 1690 m, -15.0 m left
    Row::new(WitchsJelly, -507.7, -158.8),
    // 17: track 1900 m, -19.0 m left
    Row::new(HeatPatch, -632.0, -166.8),
    // 18: track 2090 m, +8.0 m left: the gentle slope into the hollow
    Row::new(MosquitoBald, -721.4, 2.3),
    // 19: track 2128 m, +11.0 m left
    Row::new(Lightning, -737.8, 36.7),
    // 20: track 2240 m, +5.5 m left
    Row::new(Lightning, -795.0, 123.2).linked(21),
    // 21: track 2240 m, -5.5 m left
    Row::new(Lightning, -789.9, 132.9).linked(20),
    // 22: track 2305 m, -12.0 m left: the saddle off the pass
    Row::new(MosquitoBald, -851.1, 167.7),
    // 23: quarry 75 m, -9.0 m left: the bank-top over the quarry ramp's lap
    Row::new(MosquitoBald, -1010.6, 158.6),
    // 24: crater 100 m, +8.0 m left: the rim path beside the crater's entrance
    Row::new(MosquitoBald, -1161.9, 76.0),
    // 25: crater 250 m, -8.0 m left: the cut between the crater road's laps
    Row::new(MosquitoBald, -1281.3, 90.0).sleeper(),
    // 26: at (-1246.2, 88.3)
    Row::new(MeatGrinder, RAMP_GRINDER.x, RAMP_GRINDER.y).reaching(RAMP_GRINDER_RADIUS),
];

/// The openings: 20, of which 3 are honest. Which three was drawn once
/// with Python's `random.Random(1972)` among those the rules leave free (the
/// lane past the hole, the lane between the yard and the boards and the gap
/// between the linked lightnings are trapped by rule); an honest opening's
/// row was left out of `ROWS`.
#[cfg(test)]
pub(crate) const OPENINGS: &[Opening] = &[
    // lane past the hole
    Opening::new(676.0, -302.8, true),
    // scrub gap
    Opening::new(585.5, -305.1, true),
    // between yard and boards
    Opening::new(428.9, -268.7, true),
    // dark corner by the rocks
    Opening::new(273.2, -253.6, true),
    // lee of the boulder
    Opening::new(243.1, -217.2, true),
    // dry ditch
    Opening::new(134.2, -191.0, true),
    // hollow road
    Opening::new(18.6, -179.6, true),
    // level crossing
    Opening::new(-144.0, -136.8, true),
    // rails bed north (honest)
    Opening::new(-151.2, -122.5, false),
    // rails bed south
    Opening::new(-136.8, -151.1, true),
    // dry line in the reeds
    Opening::new(-426.3, -113.6, true),
    // firm bank (honest)
    Opening::new(-497.1, -185.6, false),
    // crest path (honest)
    Opening::new(-626.5, -236.9, false),
    // slope into the hollow
    Opening::new(-721.4, 2.3, true),
    // gap between the pass lightnings
    Opening::new(-792.4, 128.1, true),
    // saddle
    Opening::new(-851.1, 167.7, true),
    // quarry bank top
    Opening::new(-1010.6, 158.6, true),
    // crater rim path
    Opening::new(-1161.9, 76.0, true),
    // crater lap cut
    Opening::new(-1281.3, 90.0, true),
    // stepping stones between the pools
    Opening::new(-351.5, -100.6, true),
];

/// A table of rows as placements, on the rendered ground, their links
/// turned into placement indices (`first` is the index of `table[0]`).
pub(super) fn rows<'a>(
    terrain: &'a Terrain,
    table: &'static [Row],
    first: usize,
) -> impl Iterator<Item = Placement> + 'a {
    table.iter().map(move |row| {
        let at = row.at.extend(terrain.mesh_height_at(row.at)).xzy();
        Placement {
            radius: row.reach(),
            temper: row.temper,
            link: row.link.map(|partner| (first + partner) as u16),
            sends: row.sends,
            ..Placement::new(row.kind, at)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::super::anomalies::{placements, segment_offset};
    use super::super::crater_seal::SEAL;
    use super::*;
    use crate::world::{chapter_four_track, crater_ramp, quarry_ramp};

    /// Shows from afar: its tell, or its sparks and bolts.
    fn visible(kind: AnomalyKind) -> bool {
        kind.obvious() || kind == AnomalyKind::Lightning
    }

    /// Whether `at` is inside `row`'s reach, or on the bolt between it and
    /// its linked partner.
    fn deadly_at(row: &Row, at: Vec2) -> bool {
        let offset = match row.link {
            Some(partner) => segment_offset(at, row.at, ROWS[partner].at),
            None => at - row.at,
        };
        offset.length() < row.reach()
    }

    fn distance_to(line: &[Vec2], at: Vec2) -> f32 {
        line.windows(2)
            .map(|pair| {
                let (a, b) = (pair[0], pair[1]);
                let along = ((at - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
                at.distance(a.lerp(b, along))
            })
            .fold(f32::INFINITY, f32::min)
    }

    #[test]
    fn every_close_pair_hides_a_third_or_is_linked() {
        for (i, a) in ROWS.iter().enumerate() {
            for (j, b) in ROWS.iter().enumerate().skip(i + 1) {
                if !visible(a.kind) || !visible(b.kind) {
                    continue;
                }
                let gap = a.at.distance(b.at) - a.reach() - b.reach();
                if gap >= 8.0 || gap <= 0.0 {
                    continue;
                }
                let linked = a.link == Some(j) || b.link == Some(i);
                let toward = (b.at - a.at).normalize();
                let middle = a.at + toward * (a.reach() + gap / 2.0);
                let hidden = ROWS
                    .iter()
                    .any(|c| !visible(c.kind) && c.at.distance(middle) < c.reach());
                assert!(
                    linked || hidden,
                    "rows {i} and {j} leave a {gap:.1} m gap open at {middle}"
                );
            }
        }
    }

    #[test]
    fn most_inviting_openings_are_deadly() {
        assert_eq!(OPENINGS.len(), 20);
        let trapped = OPENINGS.iter().filter(|opening| opening.trapped).count();
        assert_eq!(
            (trapped * 100 + OPENINGS.len() / 2) / OPENINGS.len(),
            85,
            "{trapped} of {} trapped",
            OPENINGS.len()
        );
        for opening in OPENINGS {
            if opening.trapped {
                assert!(
                    ROWS.iter().any(|row| deadly_at(row, opening.at)),
                    "the opening at {} is meant to be trapped",
                    opening.at
                );
            } else {
                for row in ROWS {
                    let clear = row.at.distance(opening.at) - row.reach();
                    assert!(
                        clear > 1.0,
                        "the honest opening at {} lies {clear:.1} m from {:?} at {}",
                        opening.at,
                        row.kind,
                        row.at
                    );
                }
            }
        }
    }

    #[test]
    fn every_hazard_lies_near_the_route() {
        let (track, quarry, crater) = (chapter_four_track(), quarry_ramp(), crater_ramp());
        for row in ROWS {
            let near = distance_to(track, row.at)
                .min(distance_to(&quarry, row.at))
                .min(distance_to(&crater, row.at));
            assert!(
                near < 40.0,
                "{:?} at {} lies {near:.0} m off",
                row.kind,
                row.at
            );
        }
        assert!(distance_to(&crater, ramp_grinder()) < 1.0);
        let grinder = ROWS
            .iter()
            .find(|row| row.at == ramp_grinder())
            .expect("the ramp grinder is a row");
        assert_eq!(grinder.reach(), RAMP_GRINDER_RADIUS);
    }

    #[test]
    // A "Down!" within 1.5 s of the bolt stops Arthur within 6.75 m (he runs
    // at 4.5 m/s), short of the hazard; unheeded, he runs on to his mark
    // inside its reach.
    fn each_panic_beat_meets_its_hazard_just_past_a_heeded_stop() {
        for PanicBeat { at, toward } in PANIC_BEATS {
            assert!(!ROWS.iter().any(|row| deadly_at(row, at)), "{at} is safe");
            assert!(
                ROWS.iter().any(|row| deadly_at(row, toward)),
                "{toward} is not"
            );
            let run = (toward - at).normalize();
            let edge = (0..=1000)
                .map(|step| step as f32 * 0.01)
                .find(|&along| ROWS.iter().any(|row| deadly_at(row, at + run * along)))
                .expect("the hazard on the run");
            assert!(
                (6.75..7.25).contains(&edge),
                "the hazard begins {edge:.2} m along"
            );
        }
    }

    #[test]
    fn the_excavator_leans_off_the_crater_road_by_the_grinder() {
        let pose = excavator_pose(&Terrain::new());
        let crater = crater_ramp();
        assert!(pose.translation.xz().distance(ramp_grinder()) < 14.0);
        for pillar in Collider(EXCAVATOR_SHAPE).posed(&GlobalTransform::from(pose)) {
            let at = Vec2::new(pillar.x, pillar.z);
            let bed = distance_to(&crater, at) - pillar.radius;
            assert!(
                bed > 4.5,
                "a pillar at {at} stands {bed:.1} m from the road's middle"
            );
        }
        let lean = pose.up().angle_between(Vec3::Y).to_degrees();
        assert!((3.0..25.0).contains(&lean), "leans {lean:.0} degrees");
    }

    #[test]
    fn old_indices_keep_their_rows() {
        use AnomalyKind::*;
        let terrain = Terrain::new();
        let all = placements(&terrain);
        let kinds: Vec<_> = all
            .iter()
            .take(13)
            .map(|placement| placement.kind)
            .collect();
        assert_eq!(
            kinds,
            [
                MosquitoBald,
                MosquitoBald,
                MeatGrinder,
                MerryGhost,
                BurningFluff,
                Lightning,
                HeatPatch,
                WitchsJelly,
                CrawlingShimmer,
                WitchsJelly,
                SilverCobweb,
                Shadow,
                MosquitoBald,
            ]
        );
        assert_eq!(all[0].at.xz(), Vec2::new(-13.0, 10.0));
        assert_eq!(
            all.len(),
            13 + ROWS.len() + SEAL.len() + super::super::scatter::SCATTER.len()
        );
        for (placement, row) in all[13..].iter().zip(ROWS.iter().chain(SEAL)) {
            assert_eq!(placement.at.xz(), row.at);
            // Irregular, but never past the authored reach.
            let extent = placement.footprint().extent();
            assert!(
                extent <= row.reach() + 0.01 && extent > row.reach() - 0.1,
                "{extent}"
            );
        }
    }
}
