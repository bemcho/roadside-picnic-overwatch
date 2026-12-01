//! The anomaly scatter (design 6): rows chosen offline by where each kind
//! would form (`bake.rs`, `bake_scatter`), appended to `placements()` after
//! the hand-placed rows. The rows live in the generated `scatter/rows.rs`;
//! the save keys anomalies by index, so a later bake may only append to it.

use bevy::prelude::*;

#[allow(clippy::enum_glob_use, reason = "The generated rows name kinds bare")]
use super::anomalies::AnomalyKind::{self, *};

/// One appended row: what, where, and a lightning partner's placement index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ScatterRow {
    pub kind: AnomalyKind,
    pub at: Vec2,
    pub partner: Option<u16>,
}

impl ScatterRow {
    const fn new(kind: AnomalyKind, x: f32, z: f32) -> Self {
        Self {
            kind,
            at: Vec2::new(x, z),
            partner: None,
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

/// The appended rows, sorted by kind, then west to east.
pub(crate) const SCATTER: &[ScatterRow] = include!("scatter/rows.rs");

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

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

    #[test]
    fn the_batch_appends_46_rows_in_the_designed_counts() {
        let mut counts = BTreeMap::new();
        for row in SCATTER {
            *counts.entry(format!("{:?}", row.kind)).or_insert(0) += 1;
        }
        let wanted: BTreeMap<_, _> = QUOTA
            .iter()
            .map(|&(kind, count)| (format!("{kind:?}"), count))
            .collect();
        assert_eq!(counts, wanted);
        assert_eq!(SCATTER.len(), 46);
        assert_eq!(usize::from(FIRST) + SCATTER.len(), 87);
    }

    #[test]
    fn every_row_lies_on_dry_legal_zone_ground_off_the_marked_routes() {
        let inputs = Inputs::new();
        for (i, row) in SCATTER.iter().enumerate() {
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
        for (i, a) in SCATTER.iter().enumerate() {
            for (j, b) in SCATTER.iter().enumerate().skip(i + 1) {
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
        for (center, shut) in corridor_shut(SCATTER) {
            assert!(
                shut <= CORRIDOR_SHUT,
                "the batch shuts {:.0}% of the corridor round the site at {center}",
                shut * 100.0
            );
        }
    }

    #[test]
    fn the_committed_rows_never_move() {
        let digest = SCATTER.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, row| {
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
