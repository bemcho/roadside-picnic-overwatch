//! The anomaly scatter (design 6): rows chosen offline by where each kind
//! would form (`bake.rs`, `bake_scatter`), appended to `placements()` after
//! the hand-placed rows. The rows live in the generated `scatter/rows.rs`;
//! the save keys anomalies by index, so a later bake may only append to it.
//! The first batch (design 6, rows 41-86) takes its kinds' seeded sizes;
//! the maze's walls (rows 87-152, `maze.rs`) are sized by design, and so are
//! the saturation's (rows 153 on, `saturation.rs`).

use bevy::prelude::*;

#[allow(clippy::enum_glob_use, reason = "The generated rows name kinds bare")]
use super::anomalies::AnomalyKind::{self, *};
use super::anomalies::Placement;
use crate::world::Terrain;

/// One appended row: what, where, a lightning partner's placement index,
/// and a maze wall's designed radius (else the footprint bake sizes it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScatterRow {
    pub kind: AnomalyKind,
    pub at: Vec2,
    pub partner: Option<u16>,
    pub radius: Option<f32>,
}

impl ScatterRow {
    pub(crate) const fn new(kind: AnomalyKind, x: f32, z: f32) -> Self {
        Self {
            kind,
            at: Vec2::new(x, z),
            partner: None,
            radius: None,
        }
    }

    /// A maze wall's row, its round footprint `radius` m by design.
    pub(crate) const fn sized(self, radius: f32) -> Self {
        Self {
            radius: Some(radius),
            ..self
        }
    }

    /// Linked to the row at placement index `partner`: a bolt arcs between.
    const fn linked(self, partner: u16) -> Self {
        Self {
            partner: Some(partner),
            ..self
        }
    }
}

/// The placement index of `SCATTER[0]`: after the 41 rows placed by hand
/// (the open ground's, the Garage's, Chapter 4's and the crater seal's).
pub(crate) const FIRST: u16 = 41;

/// How many rows the first batch (design 6) appended: rows 41-86. The
/// maze's walls follow from `MAZE_FIRST`. Only the bakes and tests tell
/// them apart; the game reads every row alike.
#[cfg(test)]
pub(crate) const FIRST_BATCH: usize = 46;
#[cfg(test)]
pub(crate) const MAZE_FIRST: u16 = FIRST + FIRST_BATCH as u16;
/// How many rows the maze's walls appended: rows 87-152. The saturation's
/// follow from `SATURATION_FIRST` (`saturation.rs`).
#[cfg(test)]
pub(crate) const MAZE_ROWS: usize = 66;
#[cfg(test)]
pub(crate) const SATURATION_FIRST: u16 = MAZE_FIRST + MAZE_ROWS as u16;

/// The appended rows, sorted by kind, then west to east.
pub(crate) const SCATTER: &[ScatterRow] = include!("scatter/rows.rs");

/// The batch as placements on the rendered ground, each its kind's radius
/// (a maze wall's its own), always on watch, a bolt linked to its partner's
/// placement index.
pub(super) fn rows(terrain: &Terrain) -> impl Iterator<Item = Placement> + '_ {
    SCATTER.iter().map(move |row| {
        let at = row.at.extend(terrain.mesh_height_at(row.at)).xzy();
        let placement = Placement::new(row.kind, at);
        Placement {
            link: row.partner,
            radius: row.radius.unwrap_or(placement.radius),
            ..placement
        }
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::super::ZoneRoot;
    use super::super::anomalies::{
        Anomaly, Discoveries, Found, Link, Temper, placements, restore_discoveries, spawn_anomalies,
    };
    use super::super::bake::{
        ANY_KIND, CORRIDOR, CORRIDOR_SHUT, Inputs, QUOTA, ROUTE_BED, SAME_KIND, corridor_shut,
        legal_ground, route_clearance,
    };
    use super::*;
    use crate::world::in_zone;

    /// A row's placement index.
    fn index(i: usize) -> u16 {
        FIRST + i as u16
    }

    /// The first batch (design 6): the rows its rules hold for. The maze's
    /// walls keep theirs (`maze.rs`).
    fn first_batch() -> &'static [ScatterRow] {
        &SCATTER[..FIRST_BATCH]
    }

    #[test]
    fn the_batch_appends_46_rows_in_the_designed_counts() {
        let mut counts = BTreeMap::new();
        for row in first_batch() {
            *counts.entry(format!("{:?}", row.kind)).or_insert(0) += 1;
        }
        let wanted: BTreeMap<_, _> = QUOTA
            .iter()
            .map(|&(kind, count)| (format!("{kind:?}"), count))
            .collect();
        assert_eq!(counts, wanted);
        assert_eq!(FIRST_BATCH, 46);
        assert_eq!(MAZE_FIRST, 87);
        assert!(first_batch().iter().all(|row| row.radius.is_none()));
    }

    #[test]
    fn every_row_lies_on_dry_legal_zone_ground_off_the_marked_routes() {
        let inputs = Inputs::new();
        for (i, row) in first_batch().iter().enumerate() {
            assert!(in_zone(row.at), "row {} at {}", index(i), row.at);
            let legal = legal_ground(&inputs, row.at);
            assert!(legal.is_ok(), "row {} at {}: {legal:?}", index(i), row.at);
            let clear = route_clearance(&inputs, row.kind, row.at);
            assert!(
                clear >= ROUTE_BED,
                "row {} reaches {clear:.1} m from a marked route's middle",
                index(i)
            );
        }
    }

    #[test]
    fn lightning_pairs_link_each_other_8_to_14_m_apart() {
        for (i, row) in SCATTER.iter().enumerate() {
            let Some(partner) = row.partner else {
                assert_ne!(row.kind, Lightning, "row {} has no partner", index(i));
                continue;
            };
            assert_eq!(row.kind, Lightning, "row {}", index(i));
            let other = SCATTER
                .get(usize::from(partner - FIRST))
                .expect("a partner in the batch");
            assert_eq!(other.kind, Lightning);
            assert_eq!(other.partner, Some(index(i)), "reciprocal");
            let span = row.at.distance(other.at);
            assert!((8.0..=14.0).contains(&span), "{span:.1} m apart");
        }
    }

    #[test]
    fn rows_keep_their_spacing_but_for_a_bolt_s_partner() {
        let inputs = Inputs::new();
        for (i, a) in first_batch().iter().enumerate() {
            for (j, b) in first_batch().iter().enumerate().skip(i + 1) {
                if a.partner == Some(index(j)) {
                    continue;
                }
                let apart = a.at.distance(b.at);
                let least = if a.kind == b.kind {
                    SAME_KIND
                } else {
                    ANY_KIND
                };
                assert!(
                    apart >= least,
                    "rows {} and {} lie {apart:.1} m apart",
                    index(i),
                    index(j)
                );
            }
            for (h, (kind, at)) in inputs.rows().iter().enumerate() {
                let apart = a.at.distance(*at);
                let least = if a.kind == *kind { SAME_KIND } else { ANY_KIND };
                assert!(apart >= least, "rows {} and {h}: {apart:.1} m", index(i));
            }
        }
    }

    #[test]
    fn every_site_keeps_a_3_m_corridor_round_its_footprint() {
        assert_eq!(CORRIDOR, 3.0);
        for (center, shut) in corridor_shut(first_batch()) {
            assert!(
                shut <= CORRIDOR_SHUT,
                "the batch shuts {:.0}% of the corridor round the site at {center}",
                shut * 100.0
            );
        }
    }

    #[test]
    fn placements_append_the_batch_after_the_hand_placed_rows() {
        let all = placements(&Terrain::new());
        assert_eq!(all.len(), usize::from(FIRST) + SCATTER.len());
        let baked = &crate::zone::footprint::FOOTPRINTS[usize::from(FIRST)..];
        let rows = all[usize::from(FIRST)..].iter().zip(SCATTER).zip(baked);
        for (i, ((placement, row), baked)) in rows.enumerate() {
            assert_eq!(placement.kind, row.kind);
            assert_eq!(placement.at.xz(), row.at);
            // The maze's walls lie as round discs; the saturation's wobble.
            if let Some(radius) = row.radius {
                if index(i) < SATURATION_FIRST {
                    assert_eq!(*baked, crate::zone::footprint::Footprint::round(radius));
                } else {
                    assert!(baked.radius <= radius + 0.01, "row {}", index(i));
                }
            }
            assert_eq!(placement.footprint(), *baked);
            assert_eq!(placement.link, row.partner);
            assert_eq!(placement.temper, Temper::Always);
        }
    }

    #[test]
    // Rows 0-40 keep their kind and place: the save's `found` keys.
    fn the_hand_placed_rows_never_move() {
        let all = placements(&Terrain::new());
        let hand = &all[..usize::from(FIRST)];
        let digest = hand.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, row| {
            [row.kind as u32, row.at.x.to_bits(), row.at.z.to_bits()]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .fold(hash, |hash, byte| {
                    (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
                })
        });
        assert_eq!(hand.len(), 41);
        assert_eq!(digest, 0x2e1fa0214517a82b, "a hand-placed row moved");
    }

    #[test]
    // An appended anomaly found in a save is found again on loading, and its
    // bolt arcs to its partner.
    fn a_saved_find_in_the_batch_is_restored_and_its_bolt_linked() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Terrain::new())
            .insert_resource(Discoveries::default());
        let world = app.world_mut();
        world.spawn(ZoneRoot);
        world
            .run_system_cached(spawn_anomalies)
            .expect("the system runs");
        let bolt = SCATTER
            .iter()
            .position(|row| row.kind == Lightning)
            .expect("a bolt in the batch");
        let (index, row) = (index(bolt), SCATTER[bolt]);
        let partner = SCATTER[usize::from(row.partner.expect("linked") - FIRST)];
        world.resource_mut::<Discoveries>().0.insert(index);
        world
            .run_system_cached(restore_discoveries)
            .expect("the system runs");
        world.flush();
        let (found, link) = world
            .query::<(&Anomaly, Has<Found>, Option<&Link>)>()
            .iter(world)
            .find(|(anomaly, ..)| anomaly.index == index)
            .map(|(_, found, link)| (found, link.map(|link| link.0)))
            .expect("the appended bolt is spawned");
        assert!(found, "found again");
        assert_eq!(link, Some(partner.at));
    }

    #[test]
    fn the_committed_rows_never_move() {
        let digest = first_batch()
            .iter()
            .fold(0xcbf2_9ce4_8422_2325_u64, |hash, row| {
                let words = [
                    row.kind as u32,
                    row.at.x.to_bits(),
                    row.at.y.to_bits(),
                    row.partner.map_or(u32::MAX, u32::from),
                ];
                words
                    .into_iter()
                    .flat_map(u32::to_le_bytes)
                    .fold(hash, |hash, byte| {
                        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
                    })
            });
        assert_eq!(
            digest, 0xb98cb7576da9067e,
            "the scatter table changed: append, never edit"
        );
    }
}
