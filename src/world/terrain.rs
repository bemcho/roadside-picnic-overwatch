//! Procedural terrain for the Zone.
//!
//! Topography inspired by the Zone from *Roadside Picnic*: rolling, overgrown
//! hills around Harmont, the old quarry, a mountain range, and a river basin.
//!
//! Everything is deterministic — same seed, same Zone on every run.

use std::sync::{Arc, OnceLock};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::footing::Footing;
use super::hydrology::Wetlands;
use super::roads::{RoadNetwork, RoadSample};

const PLAYABLE_HALF_METRES: u32 = 1720;
/// The traversal limit; visible terrain extends past it.
pub const HALF_SIZE: f32 = PLAYABLE_HALF_METRES as f32;

pub(crate) const TILE_SIZE: f32 = 128.0;
pub(crate) const TILE_RADIUS: i32 = PLAYABLE_HALF_METRES.div_ceil(TILE_SIZE as u32) as i32;
pub(super) const CELLS: usize = 64;
pub(super) const SPACING: f32 = TILE_SIZE / CELLS as f32;
pub(super) const SCENIC_TILE_RADIUS: i32 = 16;
pub(super) const HORIZON_TILE_SIZE: f32 = TILE_SIZE * 4.0;
pub(super) const HORIZON_TILE_RADIUS: i32 = 9;
const SCENIC_HALF_SIZE: f32 = TILE_SIZE * SCENIC_TILE_RADIUS as f32;
const DISTANT_SPACING: f32 = 8.0;
const HORIZON_SPACING: f32 = 16.0;

#[derive(Clone, Copy)]
pub(super) struct TerrainGrid {
    pub origin: Vec2,
    pub spacing: f32,
    pub cells: usize,
}

impl TerrainGrid {
    pub fn detail(tile: IVec2) -> Self {
        Self {
            origin: tile.as_vec2() * TILE_SIZE,
            spacing: SPACING,
            cells: CELLS,
        }
    }

    pub fn distant(tile: IVec2) -> Self {
        Self {
            origin: tile.as_vec2() * TILE_SIZE,
            spacing: DISTANT_SPACING,
            cells: (TILE_SIZE / DISTANT_SPACING) as usize,
        }
    }

    pub fn horizon(tile: IVec2) -> Self {
        Self {
            origin: tile.as_vec2() * HORIZON_TILE_SIZE,
            spacing: HORIZON_SPACING,
            cells: (HORIZON_TILE_SIZE / HORIZON_SPACING) as usize,
        }
    }
}

/// Fixed noise seed.
const SEED: u32 = 0x1972_2016;

/// The quarry at the map's east edge (map px 1235, 375): a terraced oval pit
/// holding the Meat Grinder on its west rim and the Golden Sphere below.
pub(super) const QUARRY_CENTER: (f32, f32) = (-1272.0, 19.0);
pub(super) const QUARRY_RADII: (f32, f32) = (320.0, 530.0);
const QUARRY_DEPTH: f32 = 32.0;
const QUARRY_BENCHES: f32 = 3.0;

/// The bald hill: a scorched, bare mound among the industrial ruins.
pub(super) const BALD_CENTER: (f32, f32) = (288.0, 283.0);
const BALD_HEIGHT: f32 = 12.0;
pub(super) const BALD_SIGMA: f32 = 22.0;

/// The marsh: a broad, stagnant lowland between the railway and the hills,
/// south of the Chapter 4 track.
pub(super) const MARSH_CENTER: (f32, f32) = (-330.0, -420.0);
pub(super) const MARSH_RADII: (f32, f32) = (280.0, 250.0);
const MARSH_DEPTH: f32 = 2.5;

/// The Institute's hangar in Harmont, south of the Institute by the Perimeter
/// gate (map px 355, 430), on a levelled pad that fades back into the land.
pub const BASE: (f32, f32) = (840.0, -113.0);

/// The terrain tile holding the hangar, for test fixtures.
#[cfg(test)]
pub(super) fn base_tile() -> IVec2 {
    (Vec2::from(BASE) / TILE_SIZE).floor().as_ivec2()
}

/// Where the stalker starts and respawns: inside the hangar, facing its bay.
pub const SPAWN: (f32, f32) = (840.0, -108.0);

/// Deterministic terrain model. Pure math until [`Terrain::build_grid`] is
/// called — insert as a resource so any system can sample the ground.
#[derive(Resource, Clone)]
pub struct Terrain {
    pub(super) roads: RoadNetwork,
    /// Shared by every clone, so a tile sampled once serves them all.
    detail: Arc<DetailHeights>,
}

/// The detail mesh's vertex heights over the playable tiles, each tile's
/// sampled once a session: when its mesh is built (`build_grid` has them at
/// hand) or else when `mesh_patch` first reads them. A click order's search
/// reads tens of thousands of them, at about 2 µs a sample.
struct DetailHeights {
    /// The `(CELLS + 1)²` heights of each playable tile, row by row.
    tiles: Box<[OnceLock<Box<[f32]>>]>,
}

impl DetailHeights {
    fn new() -> Self {
        let side = 2 * TILE_RADIUS as usize;
        Self {
            tiles: (0..side * side).map(|_| OnceLock::new()).collect(),
        }
    }

    /// The heights of playable tile `tile`, once known.
    fn slot(&self, tile: IVec2) -> Option<&OnceLock<Box<[f32]>>> {
        let side = 2 * TILE_RADIUS;
        let at = tile + TILE_RADIUS;
        (at.cmpge(IVec2::ZERO).all() && at.cmplt(IVec2::splat(side)).all())
            .then(|| &self.tiles[(at.y * side + at.x) as usize])
    }
}

impl Terrain {
    pub fn new() -> Self {
        Self {
            roads: RoadNetwork::new(|at| sited_height(at.x, at.y)),
            detail: Arc::new(DetailHeights::new()),
        }
    }

    /// Height of the terrain surface at world position `(x, z)`.
    pub fn height_at(&self, x: f32, z: f32) -> f32 {
        self.sample(x, z).0
    }

    /// Height on the rendered tile triangles, including between grid vertices.
    pub(crate) fn mesh_height_at(&self, at: Vec2) -> f32 {
        if at.abs().max_element() > TILE_RADIUS as f32 * TILE_SIZE {
            self.scenic_height_at(at)
        } else {
            self.interpolated_height(at, SPACING)
        }
    }

    pub(super) fn scenic_height_at(&self, at: Vec2) -> f32 {
        let spacing = if at.abs().max_element() > SCENIC_HALF_SIZE {
            HORIZON_SPACING
        } else {
            DISTANT_SPACING
        };
        self.interpolated_height(at, spacing)
    }

    fn interpolated_height(&self, at: Vec2, spacing: f32) -> f32 {
        let grid = at / spacing;
        let cell = grid.floor() * spacing;
        let uv = grid - grid.floor();
        let x = cell.x + spacing;
        let z = cell.y + spacing;
        let b = self.vertex_height(Vec2::new(x, cell.y), self.height_at(x, cell.y));
        let c = self.vertex_height(Vec2::new(cell.x, z), self.height_at(cell.x, z));
        if uv.x + uv.y <= 1.0 {
            let a = self.vertex_height(cell, self.height_at(cell.x, cell.y));
            a + (b - a) * uv.x + (c - a) * uv.y
        } else {
            let d = self.vertex_height(Vec2::new(x, z), self.height_at(x, z));
            d + (c - d) * (1.0 - uv.x) + (b - d) * (1.0 - uv.y)
        }
    }

    fn vertex_height(&self, at: Vec2, sampled: f32) -> f32 {
        edge_segment(at).map_or(sampled, |(a, b, t)| {
            lerp(self.height_at(a.x, a.y), self.height_at(b.x, b.y), t)
        })
    }

    fn stitched_sample(&self, at: Vec2, sampled: f32, wet: &Wetlands) -> (f32, WaterVertex) {
        let water_at = |height, wet: &Wetlands| WaterVertex {
            depth: wet.depth(height),
            marsh: wet.marsh(),
            flow: wet.flow(),
        };
        let Some((a, b, t)) = edge_segment(at) else {
            return (sampled, water_at(sampled, wet));
        };
        let (ha, wa) = self.sample(a.x, a.y);
        let (hb, wb) = self.sample(b.x, b.y);
        let wa = water_at(ha, &wa);
        let wb = water_at(hb, &wb);
        (
            lerp(ha, hb, t),
            WaterVertex {
                depth: lerp(wa.depth, wb.depth, t),
                marsh: lerp(wa.marsh, wb.marsh, t),
                flow: wa.flow.lerp(wb.flow, t),
            },
        )
    }

    pub(crate) fn water_depth_at(&self, x: f32, z: f32) -> f32 {
        let wetlands = Wetlands::at(x, z);
        // Most of the map can hold no water: skip its height there, the
        // costly part (a click order asks for every cell of its search).
        if wetlands.deepest() <= 0.0 {
            return 0.0;
        }
        let h = self.land_height(x, z, &wetlands);
        wetlands.depth(h).max(0.0)
    }

    /// The detail mesh's vertices over `low..high`, for many queries of the
    /// rendered ground's height and slope in there (a click order's search),
    /// read from the heights each playable tile samples once. The playable
    /// map lies wholly on the detail tiles.
    pub(crate) fn mesh_patch(&self, low: Vec2, high: Vec2) -> MeshPatch {
        Self::gather_mesh_patch(low, high, |vertex| self.detail_vertex(vertex))
    }

    fn gather_mesh_patch(low: Vec2, high: Vec2, height: impl Fn(IVec2) -> f32) -> MeshPatch {
        let origin = (low / SPACING).floor().as_ivec2();
        let size = (high / SPACING).floor().as_ivec2() + 2 - origin;
        let heights = (0..size.y)
            .flat_map(|z| (0..size.x).map(move |x| origin + IVec2::new(x, z)))
            .map(height)
            .collect();
        MeshPatch {
            origin,
            size,
            heights,
        }
    }

    /// Samples just the vertices of a small patch, without filling a whole
    /// detail tile's cache. Outside the detail tiles, use `mesh_height_at`.
    pub(crate) fn sampled_mesh_patch(&self, low: Vec2, high: Vec2) -> Option<MeshPatch> {
        let detail = TILE_RADIUS as f32 * TILE_SIZE;
        (low.abs().max_element() <= detail && high.abs().max_element() <= detail)
            .then(|| Self::gather_mesh_patch(low, high, |vertex| self.sample_vertex(vertex)))
    }

    /// The detail mesh's height at lattice vertex `vertex` (`SPACING` apart),
    /// sampling its whole tile the first time one of its vertices is read.
    fn detail_vertex(&self, vertex: IVec2) -> f32 {
        let cells = CELLS as i32;
        let tile = vertex.div_euclid(IVec2::splat(cells));
        let local = vertex - tile * cells;
        match self.detail.slot(tile) {
            Some(slot) => {
                let heights = slot.get_or_init(|| self.sample_detail_tile(tile));
                heights[(local.y * (cells + 1) + local.x) as usize]
            }
            None => self.sample_vertex(vertex),
        }
    }

    fn sample_detail_tile(&self, tile: IVec2) -> Box<[f32]> {
        let first = tile * CELLS as i32;
        let side = CELLS as i32 + 1;
        (0..side)
            .flat_map(|z| (0..side).map(move |x| first + IVec2::new(x, z)))
            .map(|vertex| self.sample_vertex(vertex))
            .collect()
    }

    fn sample_vertex(&self, vertex: IVec2) -> f32 {
        let at = vertex.as_vec2() * SPACING;
        self.vertex_height(at, self.height_at(at.x, at.y))
    }

    /// `mesh_patch` over `low..high`, unless that box holds more than `limit`
    /// vertices or leaves the detail tiles.
    pub(crate) fn small_mesh_patch(
        &self,
        low: Vec2,
        high: Vec2,
        limit: usize,
    ) -> Option<MeshPatch> {
        let detail = TILE_RADIUS as f32 * TILE_SIZE;
        let cells = ((high - low) / SPACING).ceil() + 2.0;
        (low.abs().max_element() <= detail
            && high.abs().max_element() <= detail
            && cells.x * cells.y <= limit as f32)
            .then(|| self.mesh_patch(low, high))
    }

    pub(crate) fn can_wade(&self, from: Vec2, to: Vec2, limit: f32) -> bool {
        let depth = self.water_depth_at(to.x, to.y);
        depth <= limit || depth < self.water_depth_at(from.x, from.y)
    }

    fn sample(&self, x: f32, z: f32) -> (f32, Wetlands) {
        let wetlands = Wetlands::at(x, z);
        (self.land_height(x, z, &wetlands), wetlands)
    }

    fn land_height(&self, x: f32, z: f32, wetlands: &Wetlands) -> f32 {
        let mut h = sited_height(x, z);

        // Road: the track is flattened toward a gentle ramp between its ends,
        // over pads and up to the dioramas' fronts alike.
        let road = self.roads.sample(Vec2::new(x, z));
        if let Some(road) = &road {
            h = lerp(h, road.height, road.mask());
        }
        h = wetlands.soil_height(x, z, h);
        if let Some(ground) = super::sites::diorama_ground(Vec2::new(x, z)) {
            h = ground;
            // A diorama's own ground hides every road but a ramp, which is
            // cut into it (or built up on it) after the override.
            if let Some(ramp) = road.filter(RoadSample::is_ramp) {
                h = lerp(h, ramp.height, ramp.mask());
            }
        }

        // Base: levelled flat for the yard.
        let pad = self.base_mask(x, z);
        if pad > 0.0 {
            h = lerp(h, hills(BASE.0, BASE.1), pad);
        }

        h - super::cordon::hole_depth(Vec2::new(x, z))
    }

    /// 1.0 in the level staging yard, fading into the surrounding terrain.
    pub(crate) fn base_mask(&self, x: f32, z: f32) -> f32 {
        super::cordon::yard_grade(Vec2::new(x, z))
    }

    /// 1.0 on the road centerline, 0.0 away from it.
    pub(crate) fn road_mask(&self, x: f32, z: f32) -> f32 {
        self.roads
            .sample(Vec2::new(x, z))
            .map_or(0.0, |road| road.mask())
    }

    /// How far `at` lies from the nearest road's (or the railway bed's)
    /// middle line, where that road's shoulder reaches it.
    #[cfg(test)]
    pub(super) fn road_distance(&self, at: Vec2) -> Option<f32> {
        self.roads.sample(at).map(|road| road.distance())
    }

    pub(super) fn normal_at(&self, x: f32, z: f32) -> Vec3 {
        let e = 0.25;
        let hx = (self.height_at(x + e, z) - self.height_at(x - e, z)) / (2.0 * e);
        let hz = (self.height_at(x, z + e) - self.height_at(x, z - e)) / (2.0 * e);
        Vec3::new(-hx, 1.0, -hz).normalize()
    }

    /// How readily trees grow at `(x, z)`, from 0.0 (never) to 1.0: none on
    /// the road, in the quarry, at the base, or on steep ground; few on the
    /// scorched hill.
    pub fn woodland_at(&self, x: f32, z: f32) -> f32 {
        let qdx = (x - QUARRY_CENTER.0) / QUARRY_RADII.0;
        let qdz = (z - QUARRY_CENTER.1) / QUARRY_RADII.1;
        let outside_quarry = smoothstep(1.1, 1.3, (qdx * qdx + qdz * qdz).sqrt());

        let bdx = x - BALD_CENTER.0;
        let bdz = z - BALD_CENTER.1;
        let ash = (-(bdx * bdx + bdz * bdz) / (2.0 * BALD_SIGMA * BALD_SIGMA)).exp();

        let off_road = 1.0 - smoothstep(0.05, 0.3, self.road_mask(x, z));
        let off_base = 1.0 - self.base_mask(x, z);
        if outside_quarry * off_road * off_base == 0.0
            || super::sites::clear_footprint(Vec2::new(x, z), 0.0)
        {
            return 0.0;
        }
        let (h, wetlands) = self.sample(x, z);
        let dry = smoothstep(0.05, -0.5, wetlands.depth(h));
        let normal = self.normal_at(x, z);
        let soil = smoothstep(1.05, 0.54, normal.xz().length() / normal.y);
        let alpine = smoothstep(119.0, 75.0, h);

        outside_quarry * soil * dry * alpine * off_road * off_base * (1.0 - 0.85 * ash)
    }

    /// What a foot lands on at `at`, from the layers the terrain shader paints
    /// there: water, the road mask, the helipad's steel plates, paving, rock
    /// on steep ground, then the vertex weights (wetness, exposed earth), else
    /// grass.
    pub(crate) fn footing_at(&self, at: Vec2) -> Footing {
        let (x, z) = (at.x, at.y);
        if self.water_depth_at(x, z) > 0.03 {
            return Footing::Mud;
        }
        if super::dressing::in_bog(at) {
            return Footing::Mud;
        }
        if let Some(footing) = self.roads.sample(at).and_then(|road| road.footing()) {
            return footing;
        }
        if super::rescue::on_pad(at) {
            return Footing::Metal;
        }
        if super::town::paved(at) || self.base_mask(x, z) > 0.5 {
            return Footing::Asphalt;
        }
        let normal = self.normal_at(x, z);
        // Halfway into the shader's rock blend (ROCK_FROM 0.3 to ROCK_FULL 0.42).
        if 1.0 - normal.y > 0.36 {
            return Footing::Rock;
        }
        let (h, wetlands) = self.sample(x, z);
        let slope = normal.xz().length() / normal.y;
        let [exposed, wetness, ..] = self.surface_weights_at(x, z, h, slope, &wetlands);
        if wetness > 0.5 {
            Footing::Mud
        } else if quarry_distance(x, z) < 0.85 {
            Footing::Gravel
        } else if exposed > 0.5 {
            Footing::Earth
        } else {
            Footing::Weeds
        }
    }

    /// Shader data, not a tint: exposed earth, wetness, ash, macro variation.
    fn surface_weights_at(
        &self,
        x: f32,
        z: f32,
        h: f32,
        slope: f32,
        wetlands: &Wetlands,
    ) -> [f32; 4] {
        let quarry = smoothstep(1.12, 0.85, quarry_distance(x, z));

        let marsh = smoothstep(1.0, 0.6, marsh_distance(x, z));

        let bdx = x - BALD_CENTER.0;
        let bdz = z - BALD_CENTER.1;
        let ash = (-(bdx * bdx + bdz * bdz) / (2.0 * BALD_SIGMA * BALD_SIGMA)).exp();

        let exposed = smoothstep(0.35, 0.85, slope)
            .max(self.road_mask(x, z))
            .max(quarry)
            .max(ash * 0.95)
            .max(smoothstep(42.0, 110.0, h) * 0.92)
            .max(self.base_mask(x, z));
        let wetness = wetlands.wetness().max(marsh * 0.72);
        let variation = lerp(0.78, 1.12, value_noise(x * 0.04, z * 0.04, SEED + 5));
        [exposed, wetness, ash, variation]
    }

    /// Small patches of the actual detail grid for the isolated ragdoll scene.
    #[cfg(all(feature = "experimental-ragdoll", not(target_arch = "wasm32")))]
    pub(crate) const EXPERIMENT_TILE_SIZE: f32 = TILE_SIZE / 8.0;

    #[cfg(all(feature = "experimental-ragdoll", not(target_arch = "wasm32")))]
    pub(crate) fn experiment_ground_mesh(&self, tile: IVec2) -> Mesh {
        self.build_grid(TerrainGrid {
            origin: tile.as_vec2() * Self::EXPERIMENT_TILE_SIZE,
            spacing: SPACING,
            cells: CELLS / 8,
        })
        .0
    }

    /// A shared lattice and normal halo make neighboring chunks meet exactly.
    pub(super) fn build_grid(&self, grid: TerrainGrid) -> (Mesh, Vec<WaterVertex>) {
        let TerrainGrid {
            origin,
            spacing,
            cells,
        } = grid;
        let n = cells + 1;
        let halo = n + 2;
        let samples: Vec<_> = (0..halo)
            .flat_map(|z| {
                (0..halo).map(move |x| {
                    self.sample(
                        origin.x + (x as f32 - 1.0) * spacing,
                        origin.y + (z as f32 - 1.0) * spacing,
                    )
                })
            })
            .collect();
        let mut positions = Vec::with_capacity(n * n);
        let mut normals = Vec::with_capacity(n * n);
        let mut colors = Vec::with_capacity(n * n);
        let mut water = Vec::with_capacity(n * n);

        for iz in 0..n {
            let z = origin.y + iz as f32 * spacing;
            for ix in 0..n {
                let x = origin.x + ix as f32 * spacing;
                let i = (iz + 1) * halo + ix + 1;
                let (sampled, wet) = &samples[i];
                let (h, wet_vertex) = self.stitched_sample(Vec2::new(x, z), *sampled, wet);
                let normal =
                    if spacing != SPACING && (ix == 0 || iz == 0 || ix == cells || iz == cells) {
                        Vec3::new(
                            self.height_at(x - SPACING, z) - self.height_at(x + SPACING, z),
                            2.0 * SPACING,
                            self.height_at(x, z - SPACING) - self.height_at(x, z + SPACING),
                        )
                        .normalize()
                    } else {
                        Vec3::new(
                            samples[i - 1].0 - samples[i + 1].0,
                            2.0 * spacing,
                            samples[i - halo].0 - samples[i + halo].0,
                        )
                        .normalize()
                    };
                let slope = normal.xz().length() / normal.y;
                positions.push([x, h, z]);
                normals.push(normal.to_array());
                colors.push(self.surface_weights_at(x, z, h, slope, wet));
                water.push(wet_vertex);
            }
        }
        // A detail tile's heights are the ones `mesh_patch` reads: keep them.
        if (spacing, cells) == (SPACING, CELLS)
            && let Some(slot) = self.detail.slot((origin / TILE_SIZE).round().as_ivec2())
        {
            let _ = slot.set(positions.iter().map(|position| position[1]).collect());
        }

        let mut indices = Vec::with_capacity(cells * cells * 6);
        for iz in 0..cells {
            for ix in 0..cells {
                let a = (iz * n + ix) as u16;
                let b = a + 1;
                let c = a + n as u16;
                let d = c + 1;
                indices.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }

        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        );
        mesh.insert_indices(Indices::U16(indices));
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
        (mesh, water)
    }
}

#[derive(Clone, Copy)]
pub(super) struct WaterVertex {
    pub depth: f32,
    pub marsh: f32,
    pub flow: Vec2,
}

/// The rendered detail mesh's vertex heights over a box (`Terrain::mesh_patch`).
pub(crate) struct MeshPatch {
    origin: IVec2,
    size: IVec2,
    heights: Vec<f32>,
}

impl MeshPatch {
    /// The slope (rise over run) of the rendered triangle under `at`, which
    /// lies inside the patch's box.
    pub(crate) fn grade_at(&self, at: Vec2) -> f32 {
        let grid = at / SPACING - self.origin.as_vec2();
        let square = grid.floor().as_ivec2().clamp(IVec2::ZERO, self.size - 2);
        let uv = grid - square.as_vec2();
        self.grade(square, uv.x + uv.y > 1.0)
    }

    /// Whether `at` lies on the patch's triangles, so that `height_at` holds there.
    pub(crate) fn covers(&self, at: Vec2) -> bool {
        let square = (at / SPACING).floor().as_ivec2() - self.origin;
        square.cmpge(IVec2::ZERO).all() && square.cmple(self.size - 2).all()
    }

    /// The rendered ground's height at `at`, inside the patch's box: what
    /// `Terrain::mesh_height_at` gives, from vertices sampled once.
    pub(crate) fn height_at(&self, at: Vec2) -> f32 {
        let grid = at / SPACING - self.origin.as_vec2();
        let square = grid.floor().as_ivec2().clamp(IVec2::ZERO, self.size - 2);
        let uv = grid - square.as_vec2();
        let height = |dx: i32, dz: i32| {
            let vertex = square + IVec2::new(dx, dz);
            self.heights[(vertex.y * self.size.x + vertex.x) as usize]
        };
        let (b, c) = (height(1, 0), height(0, 1));
        if uv.x + uv.y <= 1.0 {
            let a = height(0, 0);
            a + (b - a) * uv.x + (c - a) * uv.y
        } else {
            let d = height(1, 1);
            d + (c - d) * (1.0 - uv.x) + (b - d) * (1.0 - uv.y)
        }
    }

    /// The rendered triangles steeper than `max_grade` that share an edge
    /// with a gentler one, by their corners: the rims of the ground too steep
    /// for a mover, so that every point within some reach of steep ground is
    /// within that reach of a rim.
    pub(crate) fn steep_rims(&self, max_grade: f32) -> Vec<[Vec2; 3]> {
        let squares = self.size - 1;
        let inside = |square: IVec2| square.cmpge(IVec2::ZERO).all() && square.cmplt(squares).all();
        let gentle =
            |square: IVec2, upper| inside(square) && self.grade(square, upper) <= max_grade;
        let mut rims = Vec::new();
        for z in 0..squares.y {
            for x in 0..squares.x {
                let square = IVec2::new(x, z);
                let corner =
                    |dx, dz| (self.origin + square + IVec2::new(dx, dz)).as_vec2() * SPACING;
                // A lower triangle borders the upper ones of its own, the
                // previous and the lower square; an upper one the lower ones
                // of its own, the next and the upper square.
                if !gentle(square, false)
                    && (gentle(square, true)
                        || gentle(square - IVec2::X, true)
                        || gentle(square - IVec2::Y, true))
                {
                    rims.push([corner(0, 0), corner(1, 0), corner(0, 1)]);
                }
                if !gentle(square, true)
                    && (gentle(square, false)
                        || gentle(square + IVec2::X, false)
                        || gentle(square + IVec2::Y, false))
                {
                    rims.push([corner(1, 1), corner(0, 1), corner(1, 0)]);
                }
            }
        }
        rims
    }

    /// The slope of one of a lattice square's two triangles (as in
    /// `interpolated_height`): the lower one at its corner (0, 0), or the upper.
    fn grade(&self, square: IVec2, upper: bool) -> f32 {
        let height = |dx: i32, dz: i32| {
            let vertex = square + IVec2::new(dx, dz);
            self.heights[(vertex.y * self.size.x + vertex.x) as usize]
        };
        let rise = if upper {
            Vec2::new(height(1, 1) - height(0, 1), height(1, 1) - height(1, 0))
        } else {
            Vec2::new(height(1, 0) - height(0, 0), height(0, 1) - height(0, 0))
        };
        rise.length() / SPACING
    }
}

// Intermediate land and water vertices share the straight segments of the coarser tile.
fn edge_segment(at: Vec2) -> Option<(Vec2, Vec2, f32)> {
    let (axis, coordinate) = if at.x % TILE_SIZE == 0.0 {
        (Vec2::Y, at.y)
    } else if at.y % TILE_SIZE == 0.0 {
        (Vec2::X, at.x)
    } else {
        return None;
    };
    let step = if at.abs().max_element() >= SCENIC_HALF_SIZE {
        HORIZON_SPACING
    } else {
        DISTANT_SPACING
    };
    let offset = coordinate.rem_euclid(step);
    if offset == 0.0 {
        return None;
    }
    let a = at - axis * offset;
    Some((a, a + axis * step, offset / step))
}

fn regional_height(x: f32, z: f32) -> f32 {
    let lowland = 1.0 - 0.85 * smoothstep(1.3, 0.6, marsh_distance(x, z));
    hills(x, z) * lowland + mountains(x, z) + frontier_relief(x, z)
}

/// Distance from the marsh's middle, in marsh radii.
pub(super) fn marsh_distance(x: f32, z: f32) -> f32 {
    Vec2::new(
        (x - MARSH_CENTER.0) / MARSH_RADII.0,
        (z - MARSH_CENTER.1) / MARSH_RADII.1,
    )
    .length()
}

/// The land with the sites' level pads and the dioramas' own ground on it,
/// before roads and water: what the roads are graded over.
fn sited_height(x: f32, z: f32) -> f32 {
    let h = landform_height(x, z);
    match super::sites::foundation(Vec2::new(x, z)) {
        Some((height, weight)) => lerp(h, height, weight),
        None => h,
    }
}

/// The land before roads, water and sites shape it: the hills and mountains
/// with the bald hill, the marsh hollow and the quarry.
pub(super) fn landform_height(x: f32, z: f32) -> f32 {
    let mut h = regional_height(x, z);

    // Bald hill: a smooth scorched mound.
    let bdx = x - BALD_CENTER.0;
    let bdz = z - BALD_CENTER.1;
    let bd2 = bdx * bdx + bdz * bdz;
    h += BALD_HEIGHT * (-bd2 / (2.0 * BALD_SIGMA * BALD_SIGMA)).exp();

    // Marsh: a broad lowland, flattened and sunk.
    let marsh_d = marsh_distance(x, z);
    h -= MARSH_DEPTH * smoothstep(1.0, 0.35, marsh_d);

    // Quarry: benches stepping down to the floor, a raised lip and
    // micro-relief on the floor.
    let qdx = (x - QUARRY_CENTER.0) / QUARRY_RADII.0;
    let qdz = (z - QUARRY_CENTER.1) / QUARRY_RADII.1;
    let quarry_d = (qdx * qdx + qdz * qdz).sqrt();
    let benches = smoothstep(1.06, 0.3, quarry_d) * QUARRY_BENCHES;
    let cut =
        QUARRY_DEPTH * (benches.floor() + smoothstep(0.62, 1.0, benches.fract())) / QUARRY_BENCHES;
    let lip = 0.9 * (-((quarry_d - 1.08) / 0.13).powi(2)).exp();
    let floor_noise = if quarry_d < 0.9 {
        (value_noise(x * 0.3, z * 0.3, SEED + 11) - 0.5) * 0.9 * smoothstep(0.9, 0.2, quarry_d)
    } else {
        0.0
    };
    h - cut + lip + floor_noise
}

/// Rolling country: flat-ish town land in Harmont, the suburbs' low hills in
/// the Zone, and higher ground north and south of the map's frame.
fn hills(x: f32, z: f32) -> f32 {
    let wild = smoothstep(730.0, 640.0, x).max(smoothstep(820.0, 980.0, z.abs()));
    let local = lerp(3.0, 6.5, wild) * fbm(x, z, SEED, 3, 1.0 / 48.0);
    let rolling = lerp(0.15, 0.6, wild).max(smoothstep(820.0, 980.0, z.abs()));
    local + rolling * 17.0 * fbm(x, z, SEED + 4, 3, 1.0 / 225.0)
}

/// Hills beyond the map's frame, north and south, clear of the railway and
/// the Perimeter.
fn frontier_relief(x: f32, z: f32) -> f32 {
    let p = Vec2::new(x, z);
    if z.abs() < 1000.0 {
        return 0.0;
    }
    [
        (Vec2::new(-1500.0, 1350.0), Vec2::new(360.0, 330.0), 118.0),
        (Vec2::new(250.0, 1450.0), Vec2::new(420.0, 290.0), 99.0),
        (Vec2::new(1350.0, 1330.0), Vec2::new(380.0, 320.0), 107.0),
        (Vec2::new(-1150.0, -1350.0), Vec2::new(420.0, 330.0), 104.0),
        (Vec2::new(-250.0, -1450.0), Vec2::new(330.0, 270.0), 86.0),
        (Vec2::new(1300.0, -1350.0), Vec2::new(380.0, 330.0), 96.0),
    ]
    .into_iter()
    .map(|(center, radii, height)| {
        height * smoothstep(1.0, 0.0, ((p - center) / radii).length_squared()).powi(2)
    })
    .sum()
}

/// The Hills / Ridge between the railway and the quarry, north and south of
/// the pass the Chapter 4 track climbs: center, radii and summit height.
const MOUNTAINS: [(Vec2, Vec2, f32); 2] = [
    (Vec2::new(-744.0, 400.0), Vec2::new(180.0, 270.0), 130.0),
    (Vec2::new(-805.0, -440.0), Vec2::new(140.0, 290.0), 120.0),
];

fn mountains(x: f32, z: f32) -> f32 {
    let p = Vec2::new(x, z);
    let mut summit: f32 = 0.0;
    for (center, radii, height) in MOUNTAINS {
        let d2 = ((p - center) / radii).length_squared();
        let profile = smoothstep(1.0, 0.0, d2).powf(1.85);
        summit = smooth_max(summit, profile * height);
    }
    if summit < 0.001 {
        return 0.0;
    }
    let ridges = 1.0 - fbm(x + z * 0.4, z, SEED + 23, 4, 1.0 / 92.0).abs();
    summit * (0.67 + 0.32 * ridges.powi(3))
        + smoothstep(0.0, 60.0, summit) * 8.5 * fbm(x, z, SEED + 24, 3, 1.0 / 33.0)
}

fn smooth_max(a: f32, b: f32) -> f32 {
    let overlap = (1.0 - (a - b).abs() / 12.0).max(0.0);
    a.max(b) + 3.0 * overlap * overlap * smoothstep(0.0, 10.0, a.min(b))
}

impl Default for Terrain {
    fn default() -> Self {
        Self::new()
    }
}

pub(super) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub(super) fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Deterministic integer-lattice hash in `[0, 1)`.
/// The quarry's elliptical distance: 1.0 on its rim.
fn quarry_distance(x: f32, z: f32) -> f32 {
    let qdx = (x - QUARRY_CENTER.0) / QUARRY_RADII.0;
    let qdz = (z - QUARRY_CENTER.1) / QUARRY_RADII.1;
    (qdx * qdx + qdz * qdz).sqrt()
}

pub(crate) fn lattice_hash(ix: i32, iz: i32, seed: u32) -> f32 {
    let mut h = (ix as u32).wrapping_mul(0x8da6_b343)
        ^ (iz as u32).wrapping_mul(0xd816_3841)
        ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h as f32 / u32::MAX as f32
}

/// Bilinearly interpolated value noise in `[0, 1)`.
pub(super) fn value_noise(x: f32, z: f32, seed: u32) -> f32 {
    let ix = x.floor();
    let iz = z.floor();
    let fx = x - ix;
    let fz = z - iz;
    let (ix, iz) = (ix as i32, iz as i32);

    let a = lattice_hash(ix, iz, seed);
    let b = lattice_hash(ix + 1, iz, seed);
    let c = lattice_hash(ix, iz + 1, seed);
    let d = lattice_hash(ix + 1, iz + 1, seed);

    // Quintic interpolation keeps curvature continuous across lattice boundaries.
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let ux = fade(fx);
    let uz = fade(fz);
    let ab = a + (b - a) * ux;
    let cd = c + (d - c) * ux;
    ab + (cd - ab) * uz
}

/// Fractal Brownian motion: octaves of value noise, normalized to `[-1, 1]`.
pub(super) fn fbm(x: f32, z: f32, seed: u32, octaves: u32, base_freq: f32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut norm = 0.0;
    let mut freq = base_freq;

    for octave in 0..octaves {
        // Per-octave offsets decorrelate the lattice sampling.
        let ox = octave as f32 * 7.13;
        let oz = octave as f32 * 3.17;
        sum += amp * (value_noise(x * freq + ox, z * freq + oz, seed) * 2.0 - 1.0);
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }

    sum / norm
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{roads, sites};

    #[test]
    fn a_small_directly_sampled_patch_matches_the_rendered_triangles() {
        let terrain = Terrain::new();
        for center in [Vec2::new(-1199.5, -563.5), Vec2::new(-1280.0, 128.0)] {
            let patch = terrain
                .sampled_mesh_patch(center - 2.0, center + 2.0)
                .unwrap();
            for x in 0..=16 {
                for z in 0..=16 {
                    let at = center - 2.0 + Vec2::new(x as f32, z as f32) * 0.25;
                    assert_eq!(patch.height_at(at), terrain.mesh_height_at(at), "at {at}");
                }
            }
        }
        let outside = Vec2::splat(TILE_RADIUS as f32 * TILE_SIZE + 1.0);
        assert!(terrain.sampled_mesh_patch(outside, outside).is_none());
    }

    #[test]
    // The route planner reads the ground its solids are reached from off a
    // patch: exactly what `mesh_height_at` gives, wherever the patch covers.
    // Round the crater, over two tile edges.
    fn a_patch_gives_the_rendered_ground() {
        let terrain = Terrain::new();
        let (low, high) = (Vec2::new(-1291.3, 1.7), Vec2::new(-1150.2, 140.9));
        let patch = terrain.mesh_patch(low, high);
        let mut covered = 0;
        for i in 0..=400 {
            for j in 0..=400 {
                let at = low - 3.0 + Vec2::new(i as f32, j as f32) * (high - low + 6.0) / 400.0;
                if patch.covers(at) {
                    covered += 1;
                    assert_eq!(patch.height_at(at), terrain.mesh_height_at(at), "at {at}");
                } else {
                    assert!(
                        at.cmplt(low).any() || at.cmpge(high).any(),
                        "{at} is in the box"
                    );
                }
            }
        }
        assert!(covered > 150_000, "{covered} points covered");
    }

    #[test]
    // A detail tile's mesh keeps the heights `mesh_patch` would sample, so
    // the route planner reads the streamed-in ground for free: the crater's
    // tile, whose edges are stitched to the coarser tiles' segments.
    fn a_built_detail_tile_keeps_the_heights_a_patch_samples() {
        let built = Terrain::new();
        let tile = IVec2::new(-10, 0);
        built.build_grid(TerrainGrid::detail(tile));
        let kept = built.detail.slot(tile).and_then(OnceLock::get);
        let sampled = Terrain::new().sample_detail_tile(tile);
        assert_eq!(kept, Some(&sampled));
    }

    #[test]
    // `water_depth_at` skips the land's height where no water can be: that
    // never changes a depth, over the map and past its edges into the lake
    // and the sea, every 7 m.
    fn dry_ground_skips_no_water() {
        let terrain = Terrain::new();
        let edge = HALF_SIZE + 300.0;
        let steps = (2.0 * edge / 7.0) as i32;
        let mut wet = 0;
        for i in 0..=steps {
            for j in 0..=steps {
                let (x, z) = (-edge + i as f32 * 7.0, -edge + j as f32 * 7.0);
                let wetlands = Wetlands::at(x, z);
                let full = wetlands
                    .depth(terrain.land_height(x, z, &wetlands))
                    .max(0.0);
                assert_eq!(terrain.water_depth_at(x, z), full, "at ({x}, {z})");
                wet += usize::from(full > 0.0);
            }
        }
        assert!(wet > 1000, "only {wet} wet samples");
    }

    #[test]
    fn the_playable_area_is_fivefold_with_landscape_past_the_far_plane() {
        let area_ratio = (2.0 * HALF_SIZE / 1536.0).powi(2);
        assert!((4.95..=5.1).contains(&area_ratio));
        let horizon = HORIZON_TILE_SIZE * HORIZON_TILE_RADIUS as f32;
        assert!(horizon - HALF_SIZE > 2700.0 + 20.0);
    }

    #[test]
    fn terrain_is_deterministic() {
        let terrain = Terrain::new();
        let a = terrain.height_at(12.3, -45.6);
        let b = terrain.height_at(12.3, -45.6);
        assert_eq!(a, b);
    }

    #[test]
    fn value_noise_is_in_unit_range() {
        for i in 0..100 {
            let v = value_noise(i as f32 * 0.7, -i as f32 * 0.3, SEED);
            assert!((0.0..1.0).contains(&v), "value {v} out of range");
        }
    }

    #[test]
    fn quarry_floor_is_deeper_than_rim() {
        // Just inside the quarry wall vs. just outside it, before the dioramas
        // in it lay their own ground.
        let floor = landform_height(QUARRY_CENTER.0, QUARRY_CENTER.1 - 0.64 * QUARRY_RADII.1);
        let rim = landform_height(QUARRY_CENTER.0, QUARRY_CENTER.1 - 1.05 * QUARRY_RADII.1);
        assert!(floor < rim - 5.0, "floor {floor} vs rim {rim}");
    }

    #[test]
    fn road_is_flatter_than_its_surroundings() {
        let terrain = Terrain::new();
        let mid = (577.2, 78.0); // on the highway's centerline
        let off = (577.2, 40.0); // well off the road
        let normal_on = terrain.normal_at(mid.0, mid.1);
        let normal_off = terrain.normal_at(off.0, off.1);
        let slope_on = normal_on.xz().length() / normal_on.y;
        let slope_off = normal_off.xz().length() / normal_off.y;
        assert!(
            slope_on < slope_off * 0.5,
            "road slope {slope_on} vs {slope_off}"
        );
    }

    #[test]
    fn road_entrance_meets_the_surrounding_hills() {
        let terrain = Terrain::new();
        let road_height = terrain.height_at(39.0, -38.0);
        let hill_height = landform_height(39.0, -38.0);
        assert!(
            (road_height - hill_height).abs() < 0.1,
            "road entrance should not form a raised platform"
        );
    }

    #[test]
    fn adjacent_chunks_share_positions_normals_and_surface_weights() {
        let terrain = Terrain::new();
        let (mesh, _) = terrain.build_grid(TerrainGrid::detail(IVec2::new(-1, 2)));
        let (neighbor, _) = terrain.build_grid(TerrainGrid::detail(IVec2::new(0, 2)));
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .expect("positions present");
        assert_eq!(positions.len(), (CELLS + 1) * (CELLS + 1));
        assert_eq!(
            mesh.indices().expect("shared grid indices").len(),
            CELLS * CELLS * 6
        );
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(normals)) =
            mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
        else {
            panic!("smooth normals present");
        };
        for normal in normals {
            let normal = Vec3::from_array(*normal);
            assert!((normal.length() - 1.0).abs() < 1e-5);
            assert!(normal.y > 0.0);
        }

        let n = CELLS + 1;
        use bevy::mesh::VertexAttributeValues::{Float32x3, Float32x4};
        for attribute in [
            Mesh::ATTRIBUTE_POSITION,
            Mesh::ATTRIBUTE_NORMAL,
            Mesh::ATTRIBUTE_COLOR,
        ] {
            match (mesh.attribute(attribute), neighbor.attribute(attribute)) {
                (Some(Float32x3(left)), Some(Float32x3(right))) => {
                    for z in 0..n {
                        assert_eq!(left[z * n + CELLS], right[z * n]);
                    }
                }
                (Some(Float32x4(left)), Some(Float32x4(right))) => {
                    for z in 0..n {
                        assert_eq!(left[z * n + CELLS], right[z * n]);
                    }
                }
                _ => panic!("missing terrain seam attributes"),
            }
        }
    }

    #[test]
    fn mixed_resolution_terrain_and_water_share_their_edge() {
        use bevy::mesh::VertexAttributeValues::Float32x3;

        let terrain = Terrain::new();
        for (finer, coarser) in [
            (
                TerrainGrid::detail(IVec2::new(-14, 2)),
                TerrainGrid::distant(IVec2::new(-15, 2)),
            ),
            (
                TerrainGrid::distant(IVec2::new(-16, 2)),
                TerrainGrid::horizon(IVec2::new(-5, 0)),
            ),
        ] {
            let (finer_mesh, finer_water) = terrain.build_grid(finer);
            let (coarser_mesh, coarser_water) = terrain.build_grid(coarser);
            let (Some(Float32x3(finer_pos)), Some(Float32x3(coarser_pos))) = (
                finer_mesh.attribute(Mesh::ATTRIBUTE_POSITION),
                coarser_mesh.attribute(Mesh::ATTRIBUTE_POSITION),
            ) else {
                panic!("both grids have positions");
            };
            for row in 0..=finer.cells {
                let i = row * (finer.cells + 1);
                let [x, y, z] = finer_pos[i];
                let skip = (z - coarser.origin.y) / coarser.spacing;
                let lower = skip.floor() as usize;
                let upper = skip.ceil() as usize;
                let at_edge = |j| j * (coarser.cells + 1) + coarser.cells;
                let a = at_edge(lower);
                let b = at_edge(upper);
                let t = skip.fract();
                assert_eq!(x, coarser_pos[a][0]);
                assert!((y - lerp(coarser_pos[a][1], coarser_pos[b][1], t)).abs() < 1e-5);
                let depth = lerp(coarser_water[a].depth, coarser_water[b].depth, t);
                assert!((finer_water[i].depth - depth).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn mountain_range_rises_above_the_traversable_lowlands() {
        let terrain = Terrain::new();
        for (summit, _, height) in MOUNTAINS {
            assert!(terrain.height_at(summit.x, summit.y) > height * 0.6);
        }
        assert!(terrain.height_at(SPAWN.0, SPAWN.1).abs() < 5.0);
        assert!(terrain.height_at(35.0, 340.0) < 10.0);
    }

    #[test]
    fn terrain_normals_are_continuous_across_noise_and_quarry_boundaries() {
        let terrain = Terrain::new();
        for (x, z) in [
            (48.0, -48.0),
            (0.0, 0.0),
            (BALD_CENTER.0, BALD_CENTER.1),
            (QUARRY_CENTER.0 + QUARRY_RADII.0 * 1.08, QUARRY_CENTER.1),
            (QUARRY_CENTER.0 + QUARRY_RADII.0 * 0.64, QUARRY_CENTER.1),
        ] {
            for offset in [Vec2::X, Vec2::Y] {
                let before = terrain.normal_at(x - offset.x * 0.01, z - offset.y * 0.01);
                let after = terrain.normal_at(x + offset.x * 0.01, z + offset.y * 0.01);
                assert!(before.dot(after) > 0.999, "normal seam near ({x}, {z})");
            }
        }
    }

    #[test]
    fn surface_layers_blend_continuously_with_slope_and_elevation() {
        let terrain = Terrain::new();
        for slope in [0.35, 0.55, 0.85] {
            let wet = Wetlands::at(100.0, -100.0);
            let before = terrain.surface_weights_at(100.0, -100.0, 1.499, slope - 0.001, &wet);
            let after = terrain.surface_weights_at(100.0, -100.0, 1.501, slope + 0.001, &wet);
            for channel in 0..4 {
                assert!((before[channel] - after[channel]).abs() < 0.01);
            }
        }
    }

    #[test]
    fn base_stands_on_a_level_pad_clear_of_trees() {
        let terrain = Terrain::new();
        let level = terrain.height_at(BASE.0, BASE.1);
        for (dx, dz) in [(-17.5, -19.5), (17.5, 19.5), (0.0, 22.0), (-10.0, 12.0)] {
            let h = terrain.height_at(BASE.0 + dx, BASE.1 + dz);
            assert!((h - level).abs() < 1e-4, "pad not level at ({dx}, {dz})");
            assert_eq!(terrain.woodland_at(BASE.0 + dx, BASE.1 + dz), 0.0);
        }
    }

    /// The quarry's haul road in the pit's own ground, with its graded level.
    fn ramp_in_the_diorama(terrain: &Terrain) -> Vec<(Vec2, f32, f32)> {
        sites::quarry_ramp()
            .into_iter()
            .filter_map(|at| {
                let ground = sites::diorama_ground(at)?;
                let level = terrain.roads.sample(at).expect("the ramp is a road").height;
                Some((at, ground, level))
            })
            .collect()
    }

    #[test]
    fn the_ramp_cuts_into_the_quarry() {
        let terrain = Terrain::new();
        let inside = ramp_in_the_diorama(&terrain);
        assert!(inside.len() > 50, "the ramp lies in the diorama");
        for (at, _, level) in inside {
            let height = terrain.mesh_height_at(at);
            assert!(
                (height - level).abs() < 0.3,
                "ground {height} vs ramp {level} at {at}"
            );
        }
    }

    /// How far the render mesh's steepest step along `path`, on the centerline
    /// and 1.8 m either side, lies over the limit of drivability: the excess in
    /// grade, the limit and where.
    ///
    /// The centerline holds the ramp's grade; on a bend the inner lane is
    /// shorter by R / (R - lane), and the 2 m mesh adds to it.
    fn worst_grade_excess(path: &[Vec2]) -> (f32, f32, Vec2) {
        const CENTERLINE: f32 = 0.25;
        const LANES: f32 = 0.35;
        let terrain = Terrain::new();
        let mut worst = (0.0, 0.0, Vec2::ZERO);
        for &[a, b] in path.array_windows() {
            let steps = a.distance(b).ceil() as usize;
            let step_length = a.distance(b) / steps as f32;
            let across = (b - a).normalize().perp();
            for lane in [-1.8, 0.0, 1.8] {
                let limit = if lane == 0.0 { CENTERLINE } else { LANES };
                let mut last = terrain.mesh_height_at(a + across * lane);
                for step in 1..=steps {
                    let at = a.lerp(b, step as f32 / steps as f32) + across * lane;
                    let height = terrain.mesh_height_at(at);
                    let excess = (height - last).abs() / step_length - limit;
                    if excess > worst.0 {
                        worst = (excess, limit, at);
                    }
                    last = height;
                }
            }
        }
        worst
    }

    #[test]
    fn the_ramp_grade_stays_drivable() {
        // The quarry's road level is exactly 0.191; the render mesh strays up
        // to 0.11 m from it in a bend.
        let (excess, limit, at) = worst_grade_excess(&sites::quarry_ramp());
        assert!(
            excess <= 0.0,
            "grade over its limit of {limit} by {excess} at {at}"
        );
    }

    #[test]
    fn a_mesh_patch_holds_the_rendered_slope() {
        // Over the crater's walls and road, across the 128 m tile edge at
        // z = 128 where the mesh is stitched to the coarser tile.
        let terrain = Terrain::new();
        let (low, high) = (Vec2::new(-1290.0, 90.0), Vec2::new(-1230.0, 140.0));
        let patch = terrain.mesh_patch(low, high);
        let mut steep = 0;
        for z in 0..50 {
            for x in 0..60 {
                // Inside a triangle, off its edges.
                let at = Vec2::new(low.x + x as f32 + 0.3, low.y + z as f32 + 0.6);
                let e = 0.02;
                let slope = |axis: Vec2| {
                    (terrain.mesh_height_at(at + axis * e) - terrain.mesh_height_at(at - axis * e))
                        / (2.0 * e)
                };
                let rendered = Vec2::new(slope(Vec2::X), slope(Vec2::Y)).length();
                let grade = patch.grade_at(at);
                assert!(
                    (grade - rendered).abs() < 0.02 * rendered.max(1.0),
                    "{grade} against the mesh's {rendered} at {at}"
                );
                steep += (grade > 1.0) as usize;
            }
        }
        assert!(steep > 100, "the box holds the crater's walls ({steep})");
    }

    #[test]
    fn a_mesh_patch_holds_the_rendered_height() {
        // Same box: crater walls, the road and the stitched tile edge.
        let terrain = Terrain::new();
        let (low, high) = (Vec2::new(-1290.0, 90.0), Vec2::new(-1230.0, 140.0));
        let patch = terrain.mesh_patch(low, high);
        for z in 0..100 {
            for x in 0..120 {
                let at = low + Vec2::new(x as f32 * 0.5 + 0.13, z as f32 * 0.5 + 0.21);
                let (held, rendered) = (patch.height_at(at), terrain.mesh_height_at(at));
                assert!(
                    (held - rendered).abs() < 1e-3,
                    "{held} against the mesh's {rendered} at {at}"
                );
            }
        }
    }

    #[test]
    fn the_crater_ramp_grade_stays_drivable() {
        // The ramp from the Sphere's junction falls at about 0.17. Where a deep
        // cut crosses a 128 m tile edge, the 8 m edge stitch pulls the 2 m mesh
        // up to 0.17 m off the road and breaks the grade, so the bake keeps the
        // centerline 6.7 m or more off the tile edges.
        let (excess, limit, at) = worst_grade_excess(&sites::crater_ramp());
        assert!(
            excess <= 0.0,
            "grade over its limit of {limit} by {excess} at {at}"
        );
    }

    #[test]
    fn the_ramp_crest_is_rounded() {
        // A 24 m vertical curve over the grade change at the crest, 0.27 at
        // the quarry's entrance and 0.30 at the Golden Sphere's junction;
        // a sharper break launches a car at full throttle.
        let terrain = Terrain::new();
        for (grade_change, path) in [(0.27, sites::quarry_ramp()), (0.30, sites::crater_ramp())] {
            let curvature = grade_change / 24.0 * 1.1;
            let crest = path[0].distance(path[1]);
            // The road's level at each metre along the track, 20 m either side of the crest.
            let mut levels = Vec::new();
            let mut start = 0.0;
            for &[a, b] in path.array_windows() {
                let leg = a.distance(b);
                let mut run = (crest - 20.0).max(start).ceil();
                while run < start + leg && run <= crest + 20.0 {
                    let at = a.lerp(b, (run - start) / leg);
                    levels.push(terrain.roads.sample(at).expect("a road").height);
                    run += 1.0;
                }
                start += leg;
            }
            assert!(levels.len() >= 40, "{} samples", levels.len());
            for (i, window) in levels.array_windows::<3>().enumerate() {
                let change = (window[2] - 2.0 * window[1] + window[0]).abs();
                assert!(
                    change <= curvature,
                    "grade changes by {change} per metre at sample {} of the ramp from {}",
                    i + 1,
                    path[0]
                );
            }
        }
    }

    #[test]
    fn the_ramp_ends_on_the_floor() {
        let terrain = Terrain::new();
        let (end, floor, _) = *ramp_in_the_diorama(&terrain)
            .last()
            .expect("the ramp lies in the diorama");
        let height = terrain.mesh_height_at(end);
        assert!(
            (height - floor).abs() < 1.0,
            "ramp end {height} vs floor {floor} at {end}"
        );
    }

    #[test]
    fn the_ramp_stays_near_the_scan() {
        let terrain = Terrain::new();
        for (at, ground, level) in ramp_in_the_diorama(&terrain) {
            // Raw relief has clefts a ramp may span or cut, which the scan's
            // cutaway hides. The drive's 7 m before the front edge already
            // lower the ramp by 1.4 m there, deepening its cuts.
            assert!(
                (-5.0..=8.0).contains(&(level - ground)),
                "ramp {level} vs scan {ground} at {at}"
            );
        }
    }

    /// Lines across the quarry's gate, a metre apart from 5 m before its
    /// entrance to 6 m past it, where the drive and the ramp's first leg run
    /// straight; on each, points every 0.25 m out to `half_width` either side.
    fn lines_across_the_gate(half_width: f32) -> Vec<Vec<Vec2>> {
        let site = sites::LANDMARKS
            .iter()
            .find(|site| site.junction == roads::QUARRY)
            .expect("the quarry is a landmark");
        let entrance = site.entrance();
        let axis = (entrance - site.junction).normalize();
        let steps = (half_width / 0.25) as i32;
        (-5..=6)
            .map(|metre| {
                let line = entrance + axis * metre as f32;
                (-steps..=steps)
                    .map(|step| line + axis.perp() * step as f32 * 0.25)
                    .collect()
            })
            .collect()
    }

    #[test]
    fn the_quarry_gate_road_has_no_step_across_it() {
        let terrain = Terrain::new();
        for line in lines_across_the_gate(roads::RAMP_HALF_WIDTH) {
            let heights: Vec<f32> = line
                .iter()
                .map(|&at| {
                    terrain
                        .roads
                        .sample(at)
                        .expect("the gate is on the road")
                        .height
                })
                .collect();
            for (&[a, b], at) in heights.array_windows().zip(&line[1..]) {
                assert!((a - b).abs() <= 0.1, "road height steps {a} to {b} at {at}");
            }
        }
    }

    #[test]
    fn the_quarry_gate_ground_is_level_across_it() {
        // The axis is straight there, so each line across it lies at one level,
        // give or take the 2 m mesh.
        let terrain = Terrain::new();
        for line in lines_across_the_gate(3.0) {
            let (low, high) = line
                .iter()
                .map(|&at| terrain.mesh_height_at(at))
                .fold((f32::MAX, f32::MIN), |(low, high), h| {
                    (low.min(h), high.max(h))
                });
            assert!(
                high - low <= 0.05,
                "ground spans {low} to {high} across the line at {}",
                line[0]
            );
        }
    }
}
