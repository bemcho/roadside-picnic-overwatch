//! Lasting physical effects of fixed anomalies on ground and vegetation.

use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::anomalies::{Anomaly, AnomalyKind, Placement, placements};
use super::field::footprint_offset;
use super::footprint_outline;
use crate::world::{TERRAIN_HALF_SIZE, Terrain};

const CELL: f32 = 2.0;
const SIZE: usize = (2.0 * TERRAIN_HALF_SIZE / CELL) as usize;
const OUTLINE_POINTS: usize = 64;

/// The byte codes used by `plant_wind.wesl` and `terrain.wesl`. Zero is clear.
#[derive(Clone, Copy)]
#[repr(u8)]
enum Signature {
    Bald = 1,
    Grinder = 2,
    Heat = 3,
    Lightning = 4,
}

/// One shared RGBA8 image: RG is the outward unit vector (the gap's
/// transverse axis for lightning), B is strength, A is the unfiltered kind.
/// Reeds use the same cells when their mesh is baked.
#[derive(Resource, Clone, Default)]
pub(crate) struct GroundInfluence {
    pub(crate) image: Handle<Image>,
    pixels: Arc<[[u8; 4]]>,
}

impl GroundInfluence {
    pub(crate) fn new(terrain: &Terrain, images: &mut Assets<Image>) -> Self {
        let pixels = bake_mask(&placements(terrain));
        let image = images.add(Image::new(
            Extent3d {
                width: SIZE as u32,
                height: SIZE as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            pixels.as_flattened().to_vec(),
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        ));
        Self {
            image,
            pixels: pixels.into(),
        }
    }

    /// Origin and inverse cell width in the same XZ axes as the terrain.
    pub(crate) fn grid() -> Vec4 {
        Vec4::new(
            -TERRAIN_HALF_SIZE,
            -TERRAIN_HALF_SIZE,
            1.0 / CELL,
            1.0 / CELL,
        )
    }

    /// The displacement per metre above the root (as in `plant_wind.wesl`).
    pub(crate) fn fold(&self, at: Vec2) -> Vec3 {
        let [x, z, strength, kind] = pixel(&self.pixels, at);
        if strength == 0 || !matches!(kind, 1 | 2) {
            return Vec3::ZERO;
        }
        let outward =
            (Vec2::new(f32::from(x), f32::from(z)) * (2.0 / 255.0) - 1.0).normalize_or(Vec2::X);
        let push = if kind == 1 {
            outward * 0.98
        } else {
            outward.rotate(Vec2::new(0.5, 0.866_025_4)) * 0.86
        } * (f32::from(strength) / 255.0);
        push.extend((1.0 - push.length_squared()).max(0.0).sqrt() - 1.0)
            .xzy()
    }
}

fn cell_at(at: Vec2) -> IVec2 {
    ((at + TERRAIN_HALF_SIZE) / CELL).floor().as_ivec2()
}

fn pixel(mask: &[[u8; 4]], at: Vec2) -> [u8; 4] {
    let cell = cell_at(at);
    if cell.min_element() < 0 || cell.max_element() >= SIZE as i32 {
        return [0; 4];
    }
    mask.get(cell.y as usize * SIZE + cell.x as usize)
        .copied()
        .unwrap_or_default()
}

/// Which rows are drawn plain, with no ground signature and no pressed
/// plants (a harder Zone): every third of a kind, `index % 3 == 2` counted
/// among that kind's rows in row order, so appended rows never change an
/// earlier pick. Only the look goes: the effect, the sounds, the air tells,
/// the nut's reveal and K are the kind's own and untouched. A linked pair of
/// bolts is plain or marked together, as its first pole is.
pub(crate) fn plain_rows(rows: &[Placement]) -> Vec<bool> {
    let mut seen = std::collections::HashMap::new();
    let mut plain: Vec<bool> = rows
        .iter()
        .map(|row| {
            let count = seen.entry(row.kind).or_insert(0usize);
            *count += 1;
            (*count - 1) % 3 == 2
        })
        .collect();
    for (index, row) in rows.iter().enumerate() {
        if let Some(first) = row.link.map(usize::from).filter(|&first| first < index) {
            plain[index] = plain[first];
        }
    }
    plain
}

fn bake_mask(rows: &[Placement]) -> Vec<[u8; 4]> {
    let mut mask = vec![[0; 4]; SIZE * SIZE];
    let plain = plain_rows(rows);
    for (index, row) in rows.iter().enumerate() {
        if plain[index] {
            continue;
        }
        let link = row.link.and_then(|id| rows.get(usize::from(id)));
        let (kind, partner) = match row.kind {
            AnomalyKind::MosquitoBald => (Signature::Bald, None),
            AnomalyKind::MeatGrinder => (Signature::Grinder, None),
            AnomalyKind::HeatPatch => (Signature::Heat, None),
            AnomalyKind::Lightning if link.is_some() => {
                (Signature::Lightning, link.map(|partner| partner.at.xz()))
            }
            _ => continue,
        };
        let anomaly = Anomaly {
            kind: row.kind,
            index: index as u16,
            radius: row.radius,
            shape: row.shape,
        };
        let across = partner.map(|partner| partner - row.at.xz());
        let outline = footprint_outline(&anomaly, across, OUTLINE_POINTS);
        let (low, high) = outline.iter().fold(
            (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
            |(low, high), &at| (at.min(low), at.max(high)),
        );
        let clamp = |at| cell_at(at).clamp(IVec2::ZERO, IVec2::splat(SIZE as i32 - 1));
        let low = clamp(row.at.xz() + low);
        let high = clamp(row.at.xz() + high);
        let footprint = anomaly.footprint();
        let fringe = CELL.min(row.radius * 0.5);
        // The two poles must agree on which way to draw their shared streaks.
        let axis = across.map(|along| {
            let along = if row.link.is_some_and(|id| usize::from(id) < index) {
                -along
            } else {
                along
            };
            along.perp().normalize_or(Vec2::X)
        });
        for z in low.y..=high.y {
            for x in low.x..=high.x {
                let at = (Vec2::new(x as f32, z as f32) + 0.5) * CELL - TERRAIN_HALF_SIZE;
                let (offset, _) = footprint_offset(row.at, partner, at.extend(row.at.y).xzy());
                let depth = -footprint.edge(offset);
                let t = (depth / fringe).clamp(0.0, 1.0);
                let strength = (t * t * (3.0 - 2.0 * t) * 255.0).round() as u8;
                let pixel = &mut mask[z as usize * SIZE + x as usize];
                // Where kinds overlap, keep the strongest physical effect.
                if strength > pixel[2] {
                    let out = (axis.unwrap_or_else(|| offset.normalize_or(Vec2::X)) + 1.0) * 127.5;
                    *pixel = [
                        out.x.round() as u8,
                        out.y.round() as u8,
                        strength,
                        kind as u8,
                    ];
                }
            }
        }
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zone::AnomalyKind;
    use crate::zone::footprint::Shape;

    #[test]
    fn bald_pressure_points_out_from_both_sides() {
        let bald = Placement {
            radius: 11.0,
            ..Placement::new(AnomalyKind::MosquitoBald, Vec3::new(-11.0, 0.0, 9.0))
        };
        let mask = bake_mask(&[bald]);
        let east = pixel(&mask, Vec2::new(-5.0, 9.0));
        let west = pixel(&mask, Vec2::new(-17.0, 9.0));
        assert_eq!(east, [255, 128, 255, 1]);
        assert_eq!(west, [0, 128, 255, 1]);
        assert_eq!(pixel(&mask, Vec2::new(3.0, 9.0)), [0; 4]);
    }

    #[test]
    fn heat_uses_its_baked_reach_on_each_bearing() {
        let heat = Placement {
            radius: 12.0,
            shape: Shape([0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
            ..Placement::new(AnomalyKind::HeatPatch, Vec3::new(-101.0, 0.0, 71.0))
        };
        let mask = bake_mask(&[heat]);
        let in_lobe = pixel(&mask, Vec2::new(-87.0, 71.0));
        assert_eq!(in_lobe[3], 3);
        assert!(in_lobe[2] > 100);
        assert_eq!(pixel(&mask, Vec2::new(-101.0, 81.0)), [0; 4]);
    }

    #[test]
    fn lightning_scars_the_gap_but_not_unlinked_poles() {
        let west = Placement {
            link: Some(1),
            ..Placement::new(AnomalyKind::Lightning, Vec3::new(-81.0, 0.0, 13.0))
        };
        let east = Placement {
            link: Some(0),
            at: Vec3::new(-51.0, 0.0, 13.0),
            ..west
        };
        let alone = Placement::new(AnomalyKind::Lightning, Vec3::new(-31.0, 0.0, 13.0));
        let mask = bake_mask(&[west, east, alone]);
        assert_eq!(pixel(&mask, Vec2::new(-65.0, 13.0))[2..], [255, 4]);
        let north = pixel(&mask, Vec2::new(-65.0, 15.0));
        let south = pixel(&mask, Vec2::new(-65.0, 11.0));
        assert_eq!(north, [128, 255, 255, 4]);
        assert_eq!(
            south, north,
            "glass streaks keep their axis across the link"
        );
        assert_eq!(pixel(&mask, Vec2::new(-65.0, 21.0)), [0; 4]);
        assert_eq!(pixel(&mask, alone.at.xz()), [0; 4]);
    }

    /// Every third row of a kind, counted over the baked and hand-placed rows
    /// together: the plain ones, listed by row id and kind.
    fn plain_by_kind(rows: &[Placement]) -> Vec<(AnomalyKind, Vec<usize>)> {
        let plain = plain_rows(rows);
        [
            AnomalyKind::MosquitoBald,
            AnomalyKind::MeatGrinder,
            AnomalyKind::HeatPatch,
            AnomalyKind::Lightning,
        ]
        .map(|kind| {
            let ids = (0..rows.len())
                .filter(|&id| id < PINNED_ROWS && rows[id].kind == kind && plain[id])
                .collect();
            (kind, ids)
        })
        .into()
    }

    #[test]
    fn every_third_row_of_a_kind_is_plain_and_the_picks_never_move() {
        let rows = placements(&Terrain::new());
        let plain = plain_by_kind(&rows);
        for (kind, ids) in &plain {
            let of_kind: Vec<usize> = (0..rows.len())
                .filter(|&id| rows[id].kind == *kind)
                .collect();
            if *kind != AnomalyKind::Lightning {
                let third: Vec<usize> = of_kind
                    .iter()
                    .copied()
                    .skip(2)
                    .step_by(3)
                    .filter(|&id| id < PINNED_ROWS)
                    .collect();
                assert_eq!(ids, &third, "{kind:?}");
            }
        }
        // Appending rows cannot change what is picked before them.
        let mut longer = rows.clone();
        longer.push(Placement::new(AnomalyKind::HeatPatch, Vec3::ZERO));
        longer.push(Placement::new(AnomalyKind::MosquitoBald, Vec3::ZERO));
        assert_eq!(plain_rows(&longer)[..rows.len()], plain_rows(&rows)[..]);
        assert_eq!(plain, pinned_plain(), "the pinned plain rows");
    }

    /// The rows below this are pinned; the scatter appends after them.
    const PINNED_ROWS: usize = 151;
    const PINNED: &[(AnomalyKind, &[usize])] = &[
        (
            AnomalyKind::MosquitoBald,
            &[
                12, 17, 23, 35, 38, 42, 45, 48, 89, 93, 98, 102, 108, 113, 123, 127, 132, 135, 139,
                144,
            ],
        ),
        (AnomalyKind::MeatGrinder, &[39, 53]),
        (
            AnomalyKind::HeatPatch,
            &[82, 85, 88, 96, 106, 111, 117, 121, 129, 141, 147, 150],
        ),
        (AnomalyKind::Lightning, &[33, 34, 80, 81]),
    ];

    /// The plain rows pinned per kind (row ids), as of the rows below
    /// `PINNED_ROWS`; later rows are appended after them.
    fn pinned_plain() -> Vec<(AnomalyKind, Vec<usize>)> {
        PINNED
            .iter()
            .map(|&(kind, ids)| (kind, ids.to_vec()))
            .collect()
    }

    #[test]
    fn plain_rows_leave_no_ground_signature_and_the_others_keep_theirs() {
        let rows = placements(&Terrain::new());
        let plain = plain_rows(&rows);
        let mask = bake_mask(&rows);
        for (id, row) in rows.iter().enumerate() {
            let anomaly = Anomaly {
                kind: row.kind,
                index: id as u16,
                radius: row.radius,
                shape: row.shape,
            };
            // The anomaly itself is the same either way: it still has its
            // footprint, which the nut, K and the effect read.
            assert!(anomaly.footprint().edge(Vec2::ZERO) < 0.0, "row {id}");
            let signed = matches!(
                row.kind,
                AnomalyKind::MosquitoBald | AnomalyKind::MeatGrinder | AnomalyKind::HeatPatch
            );
            let at = pixel(&mask, row.at.xz());
            if signed && plain[id] && row.radius > 4.0 {
                let here = placements_overlapping(&rows, id);
                if !here {
                    assert_eq!(at, [0; 4], "plain row {id} has bare ground");
                }
            }
        }
        let marked = rows
            .iter()
            .enumerate()
            .filter(|(id, row)| row.kind == AnomalyKind::HeatPatch && !plain[*id])
            .count();
        assert!(marked > 0);
    }

    /// Whether another row's footprint reaches the middle of row `id`.
    fn placements_overlapping(rows: &[Placement], id: usize) -> bool {
        rows.iter().enumerate().any(|(other, row)| {
            other != id && row.at.xz().distance(rows[id].at.xz()) < row.radius + rows[id].radius
        })
    }
}
