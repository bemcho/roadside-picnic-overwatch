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

fn bake_mask(rows: &[Placement]) -> Vec<[u8; 4]> {
    let mut mask = vec![[0; 4]; SIZE * SIZE];
    for (index, row) in rows.iter().enumerate() {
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
}
