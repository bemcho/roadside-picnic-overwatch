//! Golden trace of Roadside's drawn ground, recorded on today's code before the
//! `gt_terrain` swap and compared bit for bit after it.
//!
//! [`trace_rows`] keeps, one row each: the rendered surface's height at seeded
//! points (on tile lines, at the 1,792 m and 2,048 m rings, on the 2 m and 8 m
//! lattices), six vertex patches (their heights, grades, the lattice's digest and
//! the steep rims), the directly sampled and size-limited patches, the geometry
//! of every kind of tile (a digest, then every edge vertex in full), the heights
//! a patch reads after a tile is built, and the noise functions the ground uses.
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline before the gt_terrain swap" --nocapture --ignored record_terrain_trace
//! grep -h '^TRACE terrain ' <job log> | cut -d' ' -f3- > tests/fixtures/terrain_trace.csv
//! ```
//!
//! and compares it with `pwq test terrain_trace_matches_the_fixture`. The
//! comparison is of strings, exact by design: the crate must give the same `f32`s,
//! to the last bit. The file reads only items that keep their name and signature
//! through the swap, so it needs no port.

use std::collections::HashSet;
use std::sync::OnceLock;

use bevy::mesh::{Indices, MeshVertexAttribute, VertexAttributeValues};
use bevy::prelude::*;

use super::{
    DISTANT_SPACING, MeshPatch, SPACING, TILE_SIZE, Terrain, TerrainGrid, WaterVertex, base_tile,
    lattice_hash, smoothstep,
};

/// The surface's seeded points: anywhere in ±4,800 m; a tile line in x (or in z)
/// and anywhere in ±2,300 m in the other; beside the 1,792 m and 2,048 m rings;
/// on each lattice.
const RANDOM_POINTS: usize = 5_000;
const TILE_LINE_POINTS: usize = 1_000;
const RING_POINTS: usize = 400;
const LATTICE_POINTS: usize = 300;
/// How many points of each patch's box (plus 3 m) are read in full.
const PATCH_POINTS: usize = 200;
/// The rims written out in full, per patch and grade.
const RIMS_KEPT: usize = 5;

/// A linear congruential generator: the same points every run.
struct Lcg(u32);

impl Lcg {
    fn draw(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0
    }

    /// One of `0..n` (from the high bits: the low ones of this generator alternate).
    fn pick(&mut self, n: u32) -> u32 {
        (self.draw() >> 8) % n
    }

    fn bit(&mut self) -> bool {
        self.draw() >> 31 == 1
    }

    /// In `[0, 1)`.
    fn unit(&mut self) -> f32 {
        (self.draw() >> 8) as f32 / 16_777_216.0
    }

    /// Within `±half` metres in hundredths, off any grid's lines.
    fn spread(&mut self, half: f32) -> f32 {
        self.pick((half * 200.0) as u32) as f32 * 0.01 - half + 0.013
    }

    /// A multiple of `step` within `±reach`.
    fn lattice(&mut self, step: f32, reach: f32) -> f32 {
        let steps = (reach / step) as i32;
        (self.pick(2 * steps as u32 + 1) as i32 - steps) as f32 * step
    }

    /// A multiple of the tile size, a tile index within ±37 (inside ±4,800 m).
    fn tile_line(&mut self) -> f32 {
        (self.pick(74) as i32 - 37) as f32 * TILE_SIZE
    }
}

/// FNV-1a 64 over each value's little-endian bytes; floats by `to_bits()`.
fn fnv(bits: impl IntoIterator<Item = u32>) -> u64 {
    bits.into_iter()
        .flat_map(u32::to_le_bytes)
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

fn point(at: Vec2) -> String {
    format!("{};{}", at.x, at.y)
}

/// Every row, in order. Computed once: the tests share it.
fn trace_rows() -> &'static [String] {
    static ROWS: OnceLock<Vec<String>> = OnceLock::new();
    ROWS.get_or_init(|| {
        [
            surface_rows(&Terrain::new()),
            patch_rows(&Terrain::new()),
            tile_rows(&Terrain::new()),
            cache_rows(),
            noise_rows(),
        ]
        .concat()
    })
}

// --- The rendered surface ---------------------------------------------------

fn surface_points() -> Vec<Vec2> {
    let mut rng = Lcg(0x9E37_79B9);
    let mut points = Vec::new();
    for _ in 0..RANDOM_POINTS {
        points.push(Vec2::new(rng.spread(4800.0), rng.spread(4800.0)));
    }
    for _ in 0..TILE_LINE_POINTS {
        points.push(Vec2::new(rng.tile_line(), rng.spread(2300.0)));
    }
    for _ in 0..TILE_LINE_POINTS {
        points.push(Vec2::new(rng.spread(2300.0), rng.tile_line()));
    }
    // The detail tiles' reach and the horizon ring, each side and exactly on it.
    for _ in 0..RING_POINTS {
        let ring = [1792.0, 2048.0][rng.pick(2) as usize];
        let sign = if rng.bit() { 1.0 } else { -1.0 };
        let beside = [0.0, 0.001, -0.001, 0.5, -0.5][rng.pick(5) as usize];
        let (on, other) = (sign * ring + beside, rng.spread(2300.0));
        points.push(if rng.bit() {
            Vec2::new(on, other)
        } else {
            Vec2::new(other, on)
        });
    }
    for step in [SPACING, DISTANT_SPACING] {
        for _ in 0..LATTICE_POINTS {
            points.push(Vec2::new(
                rng.lattice(step, 2300.0),
                rng.lattice(step, 2300.0),
            ));
        }
    }
    points
}

fn surface_rows(terrain: &Terrain) -> Vec<String> {
    surface_points()
        .into_iter()
        .map(|at| format!("surface,{},{},{}", at.x, at.y, terrain.mesh_height_at(at)))
        .collect()
}

// --- Vertex patches ----------------------------------------------------------

/// A named box for a patch.
struct Case {
    name: &'static str,
    low: Vec2,
    high: Vec2,
}

fn around(name: &'static str, centre: Vec2, reach: f32) -> Case {
    Case {
        name,
        low: centre - reach,
        high: centre + reach,
    }
}

fn cases() -> [Case; 6] {
    [
        around("wall", Vec2::new(40.0, -60.0), 30.0),
        Case {
            name: "crater",
            low: Vec2::new(-1291.3, 1.7),
            high: Vec2::new(-1150.2, 140.9),
        },
        around("yard", Vec2::new(844.6, -40.0), 30.0),
        around("quarry_rim", Vec2::new(-952.0, 19.0), 40.0),
        around("ridge", Vec2::new(-744.0, 400.0), 25.0),
        Case {
            name: "fine_edge",
            low: Vec2::new(1770.0, 100.0),
            high: Vec2::new(1810.0, 140.0),
        },
    ]
}

/// The count and digest of `height_at` at every 2 m vertex point of the box the
/// patch covers (the lattice, from a vertex outside the box to one past it).
fn covered_vertices(patch: &MeshPatch, low: Vec2, high: Vec2) -> (usize, u64) {
    let first = |v: f32| (v / SPACING).floor() as i32 - 1;
    let last = |v: f32| (v / SPACING).floor() as i32 + 2;
    let mut heights = Vec::new();
    for z in first(low.y)..=last(high.y) {
        for x in first(low.x)..=last(high.x) {
            let at = Vec2::new(x as f32 * SPACING, z as f32 * SPACING);
            if patch.covers(at) {
                heights.push(patch.height_at(at).to_bits());
            }
        }
    }
    (heights.len(), fnv(heights))
}

fn patch_rows(terrain: &Terrain) -> Vec<String> {
    let mut rows = Vec::new();
    for (k, case) in cases().iter().enumerate() {
        rows.extend(case_rows(terrain, case, 0xC0FF_EE00 + k as u32));
    }
    rows.extend(sampled_rows(terrain));
    rows.extend(small_rows(terrain));
    rows
}

/// One case: its points, its lattice's digest and its steep rims.
fn case_rows(terrain: &Terrain, case: &Case, seed: u32) -> Vec<String> {
    let Case { name, low, high } = *case;
    let patch = terrain.mesh_patch(low, high);
    let mut rng = Lcg(seed);
    let mut rows = Vec::new();
    for i in 0..PATCH_POINTS {
        let at = low - 3.0 + Vec2::new(rng.unit(), rng.unit()) * (high - low + 6.0);
        let covers = patch.covers(at);
        let height = if covers {
            patch.height_at(at).to_string()
        } else {
            "-".to_string()
        };
        rows.push(format!(
            "patch,{name},{i},{},{},{covers},{height},{}",
            at.x,
            at.y,
            patch.grade_at(at)
        ));
    }
    let (count, hash) = covered_vertices(&patch, low, high);
    rows.push(format!("vertices,{name},{count},{hash:016x}"));
    for max_grade in [0.6, 1.2] {
        let rims = patch.steep_rims(max_grade);
        let corners = rims
            .iter()
            .flatten()
            .flat_map(|c| [c.x.to_bits(), c.y.to_bits()]);
        rows.push(format!(
            "rims,{name},{max_grade},{},{:016x}",
            rims.len(),
            fnv(corners)
        ));
        for (k, rim) in rims.iter().take(RIMS_KEPT).enumerate() {
            let corners: Vec<_> = rim.iter().map(|&c| point(c)).collect();
            rows.push(format!("rim,{name},{max_grade},{k},{}", corners.join(" ")));
        }
    }
    rows
}

/// Small boxes sampled directly, one past the detail tiles' reach.
fn sampled_rows(terrain: &Terrain) -> Vec<String> {
    [(-1199.5, -563.5), (-1280.0, 128.0), (1793.0, 1793.0)]
        .map(|(x, z)| {
            let centre = Vec2::new(x, z);
            let found = terrain
                .sampled_mesh_patch(centre - 2.0, centre + 2.0)
                .map(|patch| covered_vertices(&patch, centre - 2.0, centre + 2.0).1);
            let (answer, hash) = digest(found);
            format!("sampled,{},{answer},{hash}", point(centre))
        })
        .to_vec()
}

/// `small_mesh_patch` within its limit, past it, and past the detail tiles.
fn small_rows(terrain: &Terrain) -> Vec<String> {
    let yard = Vec2::new(844.6, -40.0);
    let edge = Vec2::new(1800.0, 0.0);
    [
        ("yard_30", yard, 30.0),
        ("yard_100", yard, 100.0),
        ("past_reach", edge, 30.0),
    ]
    .map(|(name, centre, reach)| {
        let (low, high) = (centre - reach, centre + reach);
        let found = terrain
            .small_mesh_patch(low, high, 4_096)
            .map(|patch| covered_vertices(&patch, low, high).1);
        let (answer, hash) = digest(found);
        format!("small,{name},{answer},{hash}")
    })
    .to_vec()
}

/// `some` and the digest, or `none` and `-`.
fn digest(found: Option<u64>) -> (&'static str, String) {
    match found {
        Some(hash) => ("some", format!("{hash:016x}")),
        None => ("none", "-".to_string()),
    }
}

// --- Tile geometry -----------------------------------------------------------

#[derive(Clone, Copy)]
enum Kind {
    Detail,
    Distant,
    Horizon,
    Collision,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Detail => "detail",
            Kind::Distant => "distant",
            Kind::Horizon => "horizon",
            Kind::Collision => "collision",
        }
    }
}

/// The tiles built: both sides of tile lines, the detail tiles' last ring, the
/// hangar's tile, the marsh pair (-3,-4) and (-2,-4), the lake's detail tile
/// (-14,5) and the distant one beside it (-15,5), a far tile beyond the scenic
/// ring and the ragdoll's small ones. What the water rows carry: the marsh
/// pair's shared line (x = -256) is saturated (marsh 1, wetness 1, one flow),
/// and marsh, flow and wetness vary on (-2,-4)'s other three edges. The lake's
/// fine-coarse seam (x = -1792, 65 rows) varies only in depth, with wetness 1;
/// its wetness varies on the tile's three inner tile lines. `Rings::stitch`
/// treats every tile line alike, so those lines cover the stitch's code.
fn tiles() -> Vec<(Kind, IVec2)> {
    let at = |kind, tiles: &[(i32, i32)]| {
        tiles
            .iter()
            .map(|&(x, z)| (kind, IVec2::new(x, z)))
            .collect::<Vec<_>>()
    };
    [
        at(
            Kind::Detail,
            &[
                (-10, 0),
                (-1, 2),
                (0, 2),
                (-14, 2),
                (-3, -4),
                (-2, -4),
                (-14, 5),
            ],
        ),
        vec![(Kind::Detail, base_tile())],
        at(Kind::Distant, &[(-15, 2), (-16, 2), (0, 0), (-15, 5)]),
        at(Kind::Horizon, &[(-5, 0), (4, -4)]),
        at(Kind::Collision, &[(-80, 0), (52, -8)]),
    ]
    .concat()
}

/// A built tile, read back from its mesh.
struct Built {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u16>,
    /// None for a collision tile, which builds without water.
    water: Option<Vec<WaterVertex>>,
}

fn attribute_3(mesh: &Mesh, attribute: MeshVertexAttribute) -> Vec<[f32; 3]> {
    match mesh.attribute(attribute) {
        Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
        _ => panic!("the tile mesh has no Float32x3 {}", attribute.name),
    }
}

fn build_tile(terrain: &Terrain, kind: Kind, tile: IVec2) -> Built {
    let (mesh, water) = match kind {
        Kind::Detail => terrain.build_grid(TerrainGrid::detail(tile)),
        Kind::Distant => terrain.build_grid(TerrainGrid::distant(tile)),
        Kind::Horizon => terrain.build_grid(TerrainGrid::horizon(tile)),
        Kind::Collision => (terrain.collision_ground_mesh(tile), Vec::new()),
    };
    let colors = match mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
        Some(VertexAttributeValues::Float32x4(values)) => values.clone(),
        _ => panic!("the tile mesh has no Float32x4 colours"),
    };
    let indices = match mesh.indices() {
        Some(Indices::U16(indices)) => indices.clone(),
        _ => panic!("the tile mesh has no u16 indices"),
    };
    Built {
        positions: attribute_3(&mesh, Mesh::ATTRIBUTE_POSITION),
        normals: attribute_3(&mesh, Mesh::ATTRIBUTE_NORMAL),
        colors,
        indices,
        water: (!matches!(kind, Kind::Collision)).then_some(water),
    }
}

fn water_bits(water: &WaterVertex) -> [u32; 4] {
    [
        water.depth.to_bits(),
        water.marsh.to_bits(),
        water.flow.x.to_bits(),
        water.flow.y.to_bits(),
    ]
}

fn tile_rows(terrain: &Terrain) -> Vec<String> {
    let mut rows = Vec::new();
    for (kind, tile) in tiles() {
        let built = build_tile(terrain, kind, tile);
        let bits = |values: &[f32]| fnv(values.iter().map(|v| v.to_bits()));
        let water = built.water.as_ref().map_or("-".to_string(), |water| {
            format!("{:016x}", fnv(water.iter().flat_map(water_bits)))
        });
        rows.push(format!(
            "tile,{},{},{},{},{:016x},{:016x},{:016x},{water},{},{:016x}",
            kind.name(),
            tile.x,
            tile.y,
            built.positions.len(),
            bits(built.positions.as_flattened()),
            bits(built.normals.as_flattened()),
            bits(built.colors.as_flattened()),
            built.indices.len(),
            fnv(built.indices.iter().map(|&i| u32::from(i))),
        ));
        rows.extend(edge_rows(kind, tile, &built));
    }
    rows
}

/// Every vertex on the tile's edge, in full: where tiles meet.
fn edge_rows(kind: Kind, tile: IVec2, built: &Built) -> Vec<String> {
    let side = (built.positions.len() as f64).sqrt().round() as usize;
    let mut rows = Vec::new();
    for (i, ([x, y, z], [nx, ny, nz])) in built.positions.iter().zip(&built.normals).enumerate() {
        let (ix, iz) = (i % side, i / side);
        if ix != 0 && iz != 0 && ix != side - 1 && iz != side - 1 {
            continue;
        }
        let [c0, c1, c2, c3] = built.colors[i];
        let water = built.water.as_ref().map_or("-,-,-,-".to_string(), |water| {
            let water = &water[i];
            format!(
                "{},{},{},{}",
                water.depth, water.marsh, water.flow.x, water.flow.y
            )
        });
        rows.push(format!(
            "edge,{},{},{},{i},{x},{y},{z},{nx},{ny},{nz},{c0},{c1},{c2},{c3},{water}",
            kind.name(),
            tile.x,
            tile.y,
        ));
    }
    rows
}

// --- The detail tile's kept heights -------------------------------------------

/// A patch over a tile that was just built, on a fresh terrain each: whatever the
/// build keeps for it, it must read what a fresh sample gives.
fn cache_rows() -> Vec<String> {
    [IVec2::new(-10, 0), base_tile()]
        .map(|tile| {
            let terrain = Terrain::new();
            terrain.build_grid(TerrainGrid::detail(tile));
            let low = tile.as_vec2() * TILE_SIZE;
            let high = low + TILE_SIZE;
            let patch = terrain.mesh_patch(low, high);
            let (_, hash) = covered_vertices(&patch, low, high);
            format!("cache,{},{},{hash:016x}", tile.x, tile.y)
        })
        .to_vec()
}

// --- The noise the ground uses -------------------------------------------------

fn noise_rows() -> Vec<String> {
    let mut rng = Lcg(0x5EED_0001);
    let mut rows = Vec::new();
    for _ in 0..1_000 {
        let (ix, iz, seed) = (rng.draw() as i32, rng.draw() as i32, rng.draw());
        let value = lattice_hash(ix, iz, seed);
        rows.push(format!("hash,{ix},{iz},{seed},{:08x}", value.to_bits()));
    }
    // Both edge orders, and `x` on either side of the edges.
    for i in 0..1_000 {
        let (a, b) = (rng.spread(100.0), rng.spread(100.0));
        let x = a + (b - a) * (rng.unit() * 1.4 - 0.2);
        let (e0, e1) = if i % 2 == 0 { (a, b) } else { (b, a) };
        rows.push(format!("smooth,{e0},{e1},{x},{}", smoothstep(e0, e1, x)));
    }
    rows
}

// --- Tests ---------------------------------------------------------------------

/// Prints the trace for the controller to commit as the fixture.
#[test]
#[ignore]
fn record_terrain_trace() {
    // The harness may have left its own words on the line.
    println!();
    for row in trace_rows() {
        println!("TRACE terrain {row}");
    }
}

fn count(section: &str) -> usize {
    trace_rows()
        .iter()
        .filter(|row| row.starts_with(&format!("{section},")))
        .count()
}

/// The trace meets what it was laid out to meet: a trace of flat ground, or of
/// tiles of another size, would compare equal and prove nothing.
#[test]
fn the_trace_covers_what_it_claims() {
    assert_eq!(count("surface"), RANDOM_POINTS + 3_000);
    assert_eq!(count("patch"), 6 * PATCH_POINTS);
    assert_eq!(count("vertices"), 6);
    assert_eq!(count("rims"), 12);
    assert_eq!(count("sampled"), 3);
    assert_eq!(count("small"), 3);
    assert_eq!(count("tile"), 16);
    // 4 (cells) rows round each tile: 8 detail (64), 4 distant (16), 2 horizon (32), 2 collision (8).
    assert_eq!(count("edge"), 4 * (8 * 64 + 4 * 16 + 2 * 32 + 2 * 8));
    assert_eq!(count("cache"), 2);
    assert_eq!(count("hash"), 1_000);
    assert_eq!(count("smooth"), 1_000);

    let tile_vertices: Vec<_> = trace_rows()
        .iter()
        .filter(|row| row.starts_with("tile,"))
        .map(|row| row.split(',').nth(4).expect("the vertex count").to_string())
        .collect();
    let expected = [
        4225, 4225, 4225, 4225, 4225, 4225, 4225, 4225, 289, 289, 289, 289, 1089, 1089, 81, 81,
    ];
    assert_eq!(tile_vertices, expected.map(|n| n.to_string()));

    let small: Vec<_> = trace_rows()
        .iter()
        .filter(|row| row.starts_with("small,"))
        .map(|row| row.split(',').nth(2).expect("some or none"))
        .collect();
    assert_eq!(small, ["some", "none", "none"]);

    // Ground steep enough for rims, or the rims' digests prove nothing.
    for case in ["ridge", "quarry_rim"] {
        let prefix = format!("rims,{case},0.6,");
        let row = trace_rows()
            .iter()
            .find(|row| row.starts_with(&prefix))
            .expect("the rims row");
        assert_ne!(row.split(',').nth(3), Some("0"), "{case} has no rims");
    }

    // Edge vertices that carry marsh, wetness and a changing flow, or
    // the trace would not tell a neighbour's wetlands from the vertex's own.
    // Edge row fields: 0 "edge", 1 kind, 2-3 tile, 4 index, 5-7 position,
    // 8-10 normal, 11-14 colour (c0..c3), 15-18 depth, marsh, flow x, flow z
    // (all four "-" on the collision tiles, which carry no water).
    let edges: Vec<Vec<&str>> = trace_rows()
        .iter()
        .filter(|row| row.starts_with("edge,"))
        .map(|row| row.split(',').collect())
        .collect();
    let wet: Vec<&Vec<&str>> = edges.iter().filter(|f| f[15] != "-").collect();
    let marsh: HashSet<_> = wet.iter().map(|f| f[16]).filter(|v| *v != "0").collect();
    assert!(
        marsh.len() > 1,
        "the marsh along the edges is one value or none"
    );
    let wetness: HashSet<_> = wet
        .iter()
        .map(|f| f[12])
        .filter(|v| v.parse::<f32>().is_ok_and(|c1| c1 > 0.0 && c1 < 1.0))
        .collect();
    assert!(
        wetness.len() > 1,
        "the wetness along the edges is one value or none"
    );
    let flows: HashSet<_> = wet.iter().map(|f| (f[17], f[18])).collect();
    assert!(flows.len() > 1, "the flow along the edges never changes");
}

/// Today's ground against the committed recording, line for line.
#[test]
fn terrain_trace_matches_the_fixture() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/terrain_trace.csv"
    );
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "no terrain trace at {path} ({error}). Record it with:\n\
             pwq test --single \"golden baseline before the gt_terrain swap\" --nocapture \
             --ignored record_terrain_trace"
        )
    });
    let recorded: Vec<&str> = text.lines().collect();
    let replayed = trace_rows();
    for (line, (golden, new)) in recorded.iter().zip(replayed).enumerate() {
        assert_eq!(new, golden, "terrain_trace.csv, line {}", line + 1);
    }
    assert_eq!(
        replayed.len(),
        recorded.len(),
        "the lines of terrain_trace.csv"
    );
}
