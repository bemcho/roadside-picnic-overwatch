//! Environmental remains: distinct from the saved victim log. The offline
//! bake chooses model, position and turn once; dressing streams the rows.

use bevy::prelude::*;

use crate::assets::zone::{ZoneDecal, ZoneProp};
use crate::world::Terrain;
use crate::world::dressing::{Look, Row};

/// Stable identity: the anomaly's save-order row and a slot within its group.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct SeededId(pub u16, pub u8);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SeededPiece {
    pub id: SeededId,
    pub row: Row,
}

const SCORCH_LIFT: f32 = 0.08;

impl SeededPiece {
    pub const fn new(index: u16, slot: u8, look: Look, x: f32, z: f32, yaw: f32) -> Self {
        Self {
            id: SeededId(index, slot),
            row: Row::new(look, x, z, 0.0, yaw, 1.0),
        }
    }

    /// Ground once, while the dressing index is built, not on re-admission.
    pub(crate) fn pose(&self, terrain: &Terrain) -> Transform {
        let mut pose = self.row.pose(terrain, None);
        if matches!(self.row.look, Look::Symbol(_)) {
            // Atlas quads face +Z. Lay the scorch on the local ground plane.
            let at = self.row.at;
            let slope = |axis: Vec2| {
                terrain.mesh_height_at(at + axis * 0.6) - terrain.mesh_height_at(at - axis * 0.6)
            };
            let normal = Vec3::new(-slope(Vec2::X), 1.2, -slope(Vec2::Y)).normalize();
            pose.rotation = Quat::from_rotation_arc(Vec3::Y, normal)
                * pose.rotation
                * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
            pose.translation.y += SCORCH_LIFT;
            pose.scale *= 2.0;
        }
        pose
    }
}

#[rustfmt::skip]
#[allow(clippy::approx_constant, reason = "generated angles")]
pub(crate) static PIECES: &[SeededPiece] = include!("seeded_rows.rs");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zone::anomalies::{AnomalyKind, placements};
    use crate::zone::field::footprint_offset;
    use std::collections::HashSet;

    #[test]
    fn seeded_remains_match_current_anomaly_dump() {
        let rows = crate::zone::dump::anomaly_rows(&placements(&Terrain::new()));
        let digest = rows.iter().fold(0xcbf29ce484222325_u64, |digest, row| {
            row.bytes().chain([b'\n']).fold(digest, |digest, byte| {
                (digest ^ u64::from(byte)).wrapping_mul(0x100000001b3)
            })
        });
        let baked = include_str!("seeded_rows.rs")
            .lines()
            .find_map(|line| line.strip_prefix("// Anomaly digest: "))
            .expect("generated anomaly digest");
        assert_eq!(
            format!("{digest:016x}"),
            baked,
            "stale seeded remains: regenerate from a fresh world dump"
        );
    }

    #[test]
    fn seeded_remains_ids_and_placements_are_stable() {
        let terrain = Terrain::new();
        let a = crate::world::dressing::tile_index(&terrain);
        let b = crate::world::dressing::tile_index(&terrain);
        assert_eq!(a.len(), b.len());
        for (key, tile) in &a {
            assert_eq!(tile.seeded, b[key].seeded);
            assert!(
                tile.seeded
                    .iter()
                    .all(|(piece, _)| crate::world::dressing::tile_of(piece.row.at) == *key)
            );
        }
        assert_eq!(a.values().map(|tile| tile.seeded.len()).sum::<usize>(), 225);
        assert_eq!(a.values().map(|tile| tile.seeded.len()).max(), Some(6));
        let mut ids = HashSet::new();
        let anomalies = placements(&terrain);
        for piece in PIECES {
            assert!(ids.insert(piece.id));
            assert!(usize::from(piece.id.0) < anomalies.len());
        }
        assert_eq!(ids.iter().map(|id| id.0).collect::<HashSet<_>>().len(), 109);
        for kind in AnomalyKind::ALL {
            assert!(
                PIECES
                    .iter()
                    .any(|p| anomalies[usize::from(p.id.0)].kind == kind),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn seeded_remains_respect_footprints_and_walkable_ground() {
        let terrain = Terrain::new();
        let anomalies = placements(&terrain);
        let pillars =
            crate::world::seeded_clearance_pillars(&terrain, PIECES.iter().map(|p| p.row.at));
        for piece in PIECES {
            let at = piece.row.at;
            assert!(crate::world::in_zone(at), "{piece:?} outside Zone");
            let ground = crate::world::Ground::at(&terrain, at);
            let kind = anomalies[usize::from(piece.id.0)].kind;
            let rare = matches!(
                kind,
                AnomalyKind::Shadow
                    | AnomalyKind::SilverCobweb
                    | AnomalyKind::BurningFluff
                    | AnomalyKind::MeatGrinder
                    | AnomalyKind::Lightning
            );
            assert!(
                !crate::world::in_yard(at) && ground.base_mask <= 0.01,
                "{piece:?} in yard"
            );
            assert!(ground.wood <= 0.1, "{piece:?} in woods");
            assert!(rare || !ground.in_site, "{piece:?} in site");
            assert!(ground.road_mask < 0.01, "{piece:?}");
            assert!(ground.water_depth < 0.6, "{piece:?}");
            assert!(terrain.mesh_patch(at, at).grade_at(at) < 1.0, "{piece:?}");
            assert!(piece.row.look.solid().is_none(), "{piece:?}");
            assert!(
                pillars
                    .iter()
                    .all(|p| at.distance(Vec2::new(p.x, p.z)) > p.radius + 1.09),
                "{piece:?}"
            );
            let pose = piece.pose(&terrain);
            let lift = if matches!(piece.row.look, Look::Symbol(_)) {
                SCORCH_LIFT
            } else {
                0.0
            };
            assert!((pose.translation.y - terrain.mesh_height_at(at) - lift).abs() < 0.001);
            for (index, anomaly) in anomalies.iter().enumerate() {
                let own = index == usize::from(piece.id.0);
                let exception = own
                    && matches!(
                        (anomaly.kind, piece.row.look),
                        (AnomalyKind::MeatGrinder, Look::Prop(ZoneProp::CandleFigure))
                            | (AnomalyKind::HeatPatch, Look::Prop(ZoneProp::BirdCarcass))
                    );
                let link = anomaly.link.map(|i| anomalies[usize::from(i)].at.xz());
                let (offset, _) = footprint_offset(anomaly.at, link, at.extend(0.0).xzy());
                let edge = anomaly.footprint().edge(offset);
                assert!(
                    exception || edge >= 0.99,
                    "{piece:?} edge {edge} from row {index}"
                );
                if own && !exception {
                    assert!(
                        edge <= 4.01,
                        "{piece:?} too far from owning footprint: {edge}"
                    );
                }
                if own && anomaly.kind == AnomalyKind::HeatPatch && exception {
                    assert!(edge < 0.0, "heat carcass must lie inside: {piece:?}");
                }
            }
        }
    }

    #[test]
    fn seeded_grinders_keep_six_candles() {
        let terrain = Terrain::new();
        let anomalies = placements(&terrain);
        for index in [2, 15] {
            let anomaly = &anomalies[index];
            assert_eq!(anomaly.kind, AnomalyKind::MeatGrinder);
            let candles: Vec<_> = PIECES
                .iter()
                .filter(|p| usize::from(p.id.0) == index)
                .collect();
            assert_eq!(candles.len(), 6);
            let offset = |slot: usize| {
                let angle = slot as f32 * 1.9 + index as f32;
                let reach = 0.6 + crate::world::lattice_hash(slot as i32, index as i32, 41) * 1.6;
                Vec2::from_angle(angle) * reach
            };
            let origin = candles[0].row.at - offset(0);
            assert!(origin.distance(anomaly.at.xz()) <= 10.01);
            for (slot, candle) in candles.iter().enumerate() {
                assert_eq!(usize::from(candle.id.1), slot);
                assert!(
                    (candle.row.yaw
                        - (slot as f32 * 1.9 + index as f32).rem_euclid(std::f32::consts::TAU))
                    .abs()
                        < 0.001
                );
                assert_eq!(candle.row.look, Look::Prop(ZoneProp::CandleFigure));
                let expected = origin + offset(slot);
                assert!(candle.row.at.distance(expected) < 0.002, "{candle:?}");
            }
        }
    }
}
