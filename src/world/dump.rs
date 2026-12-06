//! The world's dumps (see `crate::dump`): the terrain and placement masks on a
//! grid, the Perimeter guns' posts and the railway and pylon alignments; and
//! the world's side of the offline bakes (`Ground`, the anomaly scatter's
//! inputs in `zone::bake`), so a bake reads exactly what the dump writes.

use std::fmt::Write as _;
use std::fs;

use bevy::prelude::*;

use crate::dump::{out_dir, snake_case, source, write_csv};
use crate::player::{ON_FOOT_MAX_GRADE, STANDING_BODY, TRAVERSAL_LIMITS};

use super::canopy;
use super::collision::STEP_HEIGHT;
use super::cordon;
use super::dressing::{self, Look};
use super::hydrology::Wetlands;
use super::map::RAILWAY;
use super::pylons::PYLON_LINE;
use super::sites;
use super::terrain::{HALF_SIZE, SPACING, TILE_SIZE, Terrain};
use super::turrets::{Gun, Post, posts};

/// The placement masks after TerrainLab's three planes, in `masks.bin`.
const MASKS: [&str; 3] = ["base_mask", "canopy_wood", "site_clearance"];
/// The `Wetlands` planes, in `wetlands.bin`: a file of their own, since the
/// labs reading `masks.bin` refuse a plane they do not know.
const WETLANDS: [&str; 1] = ["wetness"];

/// One spot of ground as the game builds it: the planes `dump_masks` writes,
/// and what the offline bakes read (the anomaly scatter, `zone::bake`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ground {
    /// The rendered surface (`Terrain::mesh_height_at`).
    pub height: f32,
    pub water_depth: f32,
    /// 1.0 on a road or the railway bed, fading to 0.0 across its shoulder.
    pub road_mask: f32,
    /// How far from the nearest road's middle line, where a shoulder reaches.
    pub road_distance: Option<f32>,
    /// The hangar yard's levelling: 1.0 in the yard.
    pub base_mask: f32,
    /// How deep into one of the dense woods, 0.0 to 1.0.
    pub wood: f32,
    /// Inside a site's or a building's footprint.
    pub in_site: bool,
    /// The marsh's, the lake's and the sea's wetness, fading over their banks.
    pub wetness: f32,
}

impl Ground {
    pub(crate) fn at(terrain: &Terrain, at: Vec2) -> Self {
        Self {
            height: terrain.mesh_height_at(at),
            water_depth: terrain.water_depth_at(at.x, at.y),
            road_mask: terrain.road_mask(at.x, at.y),
            road_distance: terrain.road_distance(at),
            base_mask: terrain.base_mask(at.x, at.y),
            wood: canopy::wood(at),
            in_site: sites::clear_footprint(at, 0.0),
            wetness: Wetlands::at(at.x, at.y).wetness(),
        }
    }
}

/// Posed static clearance available without loading scenes or streaming models.
pub(crate) fn seeded_clearance_pillars(
    terrain: &Terrain,
    spots: impl Iterator<Item = Vec2>,
) -> Vec<super::collision::Pillar> {
    let mut pillars = sites::posed_site_pillars();
    pillars.extend(super::rocks::posed_rock_pillars(terrain));
    pillars.extend(
        dressing::posed_rows(terrain)
            .into_iter()
            .flat_map(|(_, pillars)| pillars),
    );
    let tiles: std::collections::HashSet<_> = spots
        .flat_map(|at| {
            let tile = dressing::tile_of(at);
            (-1..=1).flat_map(move |z| (-1..=1).map(move |x| tile + IVec2::new(x, z)))
        })
        .collect();
    for tile in tiles {
        pillars.extend(super::scenery::posed_scenery_pillars(terrain, tile));
    }
    pillars
}

/// The rendered ground's slope (rise over run) at `at`.
pub(crate) fn grade(terrain: &Terrain, at: Vec2) -> f32 {
    let rise = |step: Vec2| terrain.mesh_height_at(at + step) - terrain.mesh_height_at(at - step);
    Vec2::new(rise(Vec2::X), rise(Vec2::Y)).length() / 2.0
}

/// Within `clearance` meters of a site's or a building's footprint.
pub(crate) fn near_site(at: Vec2, clearance: f32) -> bool {
    sites::clear_footprint(at, clearance)
}

/// Inside the hangar yard's walls.
pub(crate) fn in_yard(at: Vec2) -> bool {
    cordon::inside_yard(at)
}

/// The Zone's site footprints, each its middle and radius (what
/// `near_site` keeps clear): the corridors the anomaly scatter leaves open.
pub(crate) fn zone_footprints() -> impl Iterator<Item = (Vec2, f32)> {
    sites::zone_sites().map(|(_, center, footprint)| (center, footprint))
}

/// How far `at` lies from metal in the Zone (the substations, the rolling
/// stock, the derailed train): from its footprint's edge, 0.0 inside.
pub(crate) fn metal_distance(at: Vec2) -> f32 {
    sites::metal_sites()
        .map(|(center, footprint)| (at.distance(center) - footprint).max(0.0))
        .fold(f32::INFINITY, f32::min)
}

/// How far `at` lies from the polyline `points`, in meters.
pub(crate) fn polyline_distance(points: &[Vec2], at: Vec2) -> f32 {
    points
        .windows(2)
        .map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            let leg = b - a;
            let t = ((at - a).dot(leg) / leg.length_squared().max(f32::EPSILON)).clamp(0.0, 1.0);
            at.distance(a + leg * t)
        })
        .fold(f32::INFINITY, f32::min)
}

/// The grid spacing in meters: `$WORLD_DUMP_SPACING`, or the terrain mesh's.
fn spacing() -> f32 {
    std::env::var("WORLD_DUMP_SPACING")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|spacing: &f32| *spacing > 0.0)
        .unwrap_or(SPACING)
}

fn planes_bytes(planes: &[Vec<f32>]) -> Vec<u8> {
    planes
        .iter()
        .flatten()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn quoted(names: &[&str]) -> String {
    names
        .iter()
        .map(|name| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `masks/`: over the playable square, row-major (z rows, x columns),
/// little-endian `f32` planes, each cell a `Ground`. `field.bin` holds
/// TerrainLab's three: the rendered height (`mesh_height_at`), water depth
/// and road mask; `masks.bin` holds `MASKS`: the yard's levelling, how deep
/// into a dense wood, and 1.0 within a site's or building's footprint;
/// `wetlands.bin` holds `WETLANDS`: the `Wetlands` wetness.
#[test]
#[ignore = "writes a world dump for the offline analysis tools"]
fn dump_masks() {
    let terrain = Terrain::new();
    let spacing = spacing();
    let cells = (2.0 * HALF_SIZE / spacing).round() as usize + 1;
    let origin = -HALF_SIZE;
    let mut planes = vec![Vec::with_capacity(cells * cells); 3 + MASKS.len() + WETLANDS.len()];
    for row in 0..cells {
        let z = origin + row as f32 * spacing;
        for column in 0..cells {
            let x = origin + column as f32 * spacing;
            let ground = Ground::at(&terrain, Vec2::new(x, z));
            let values = [
                ground.height,
                ground.water_depth,
                ground.road_mask,
                ground.base_mask,
                ground.wood,
                f32::from(u8::from(ground.in_site)),
                ground.wetness,
            ];
            for (plane, value) in planes.iter_mut().zip(values) {
                plane.push(value);
            }
        }
    }
    let dir = out_dir().join("masks");
    fs::create_dir_all(&dir).expect("create the masks directory");
    let (field, rest) = planes.split_at(3);
    let (masks, wetlands) = rest.split_at(MASKS.len());
    fs::write(dir.join("field.bin"), planes_bytes(field)).expect("write field.bin");
    fs::write(dir.join("masks.bin"), planes_bytes(masks)).expect("write masks.bin");
    fs::write(dir.join("wetlands.bin"), planes_bytes(wetlands)).expect("write wetlands.bin");
    fs::write(dir.join("meta.json"), meta_json(spacing, cells)).expect("write meta.json");
    println!(
        "wrote {cells} x {cells} cells at {spacing} m to {}",
        dir.display()
    );
}

/// The masks' `meta.json`: the grid, the planes' names, and what the labs
/// need to walk and drive it the game's way: the stalker's steepest ground
/// (`max_grade`) and deepest wade, the car's deepest ford and steepest
/// grip, and the streaming tile's side.
fn meta_json(spacing: f32, cells: usize) -> String {
    let origin = -HALF_SIZE;
    let [wade_depth, ford_depth, car_max_grade] = TRAVERSAL_LIMITS;
    let [body_radius, body_height] = STANDING_BODY;
    format!(
        "{{\n  \"source\": \"{}\",\n  \"spacing\": {spacing},\n  \"origin_x\": {origin},\n  \
         \"origin_z\": {origin},\n  \"dim_x\": {cells},\n  \"dim_z\": {cells},\n  \
         \"half_size\": {HALF_SIZE},\n  \"max_grade\": {ON_FOOT_MAX_GRADE},\n  \
         \"wade_depth\": {wade_depth},\n  \"ford_depth\": {ford_depth},\n  \
         \"car_max_grade\": {car_max_grade},\n  \"tile_size\": {TILE_SIZE},\n  \
         \"body_radius\": {body_radius},\n  \"body_height\": {body_height},\n  \
         \"step_height\": {STEP_HEIGHT},\n  \
         \"height\": \"Terrain::mesh_height_at\",\n  \
         \"field_planes\": [\"height\", \"water_depth\", \"road_mask\"],\n  \
         \"mask_planes\": [{}],\n  \"wetland_planes\": [{}]\n}}\n",
        source(),
        quoted(&MASKS),
        quoted(&WETLANDS),
    )
}

/// `turrets.csv`: one row per gun, south to north, posed as the game spawns
/// it: the foot of its yaw axis (`x, z`), its muzzle's world height and that
/// height above the rendered ground under the foot, which with `x, z` is
/// TerrainLab's observer list (`--observers`: x, z, eye height above ground).
#[test]
#[ignore = "writes a world dump for the offline analysis tools"]
fn dump_turrets() {
    let terrain = Terrain::new();
    let (near, far) = Post::REACH;
    let rows: Vec<_> = posts(&terrain)
        .enumerate()
        .map(|(i, post)| {
            let kind = match post.gun {
                Gun::Gatling => "gatling",
                Gun::Naval => "naval",
            };
            let muzzle = post.muzzle_at_spawn();
            format!(
                "{i},{kind},{:.3},{:.3},{:.3},{:.3},{near},{far},{:.3}",
                post.base.x,
                post.base.z,
                muzzle.y,
                post.phase,
                muzzle.y - terrain.mesh_height_at(post.base.xz())
            )
        })
        .collect();
    let header = "gun,kind,x,z,muzzle_y,sweep_phase,reach_min_m,reach_max_m,muzzle_above_ground_m";
    let path = write_csv("turrets.csv", header, &rows);
    println!("wrote {} guns to {}", rows.len(), path.display());
}

/// `alignments.json`: the lines the dressing follows, as the game lays
/// them: the railway's polyline (`map::RAILWAY`), the planned pylon line
/// (`pylons::PYLON_LINE`) with its towers' nominal stations, and the
/// Perimeter wall with its two ways in, in world meters `[x, z]`.
#[test]
#[ignore = "writes a world dump for the offline analysis tools"]
fn dump_alignments() {
    let path = out_dir().join("alignments.json");
    fs::write(&path, alignments_json()).expect("write alignments.json");
    println!("wrote the railway and the pylon line to {}", path.display());
}

fn alignments_json() -> String {
    let xz = |p: &Vec2| format!("[{:.3}, {:.3}]", p.x, p.y);
    let list = |points: &[Vec2]| points.iter().map(xz).collect::<Vec<_>>().join(", ");
    let line = PYLON_LINE;
    let mut out = format!("{{\n  \"source\": \"{}\",\n", source());
    let _ = write!(
        out,
        "  \"railway\": {{\"points\": [{}]}},\n  \"pylons\": {{\"wall\": {}, \
         \"substation\": {}, \"substation_site\": \"landmark-substation\", \
         \"spacing_m\": {:.1}, \"towers\": [{}]}},\n  \"cordon\": {}\n}}\n",
        list(&RAILWAY),
        xz(&line.wall),
        xz(&line.substation),
        line.spacing,
        list(&line.towers()),
        cordon_json(),
    );
    out
}

/// The Perimeter wall, along `x` from `z[0]` to `z[1]`, and its ways into the
/// Zone: the Institute gate, wide enough for a car, and the crawl hole under
/// the walled-up breach, on foot.
fn cordon_json() -> String {
    let entry = |name: &str, at: Vec2, half_width: f32, mode: &str| {
        format!(
            "{{\"name\": \"{name}\", \"at\": [{:.3}, {:.3}], \"half_width_m\": {half_width:.3}, \
             \"mode\": \"{mode}\"}}",
            at.x, at.y
        )
    };
    format!(
        "{{\"x\": {:.3}, \"z\": [{:.3}, {:.3}], \"entries\": [{}, {}]}}",
        cordon::PERIMETER_X,
        -cordon::EDGE,
        cordon::EDGE,
        entry(
            "perimeter_gate",
            cordon::PERIMETER_GATE,
            cordon::PERIMETER_GATE_HALF,
            "car"
        ),
        entry("crawl_hole", cordon::CRAWL_HOLE, cordon::HOLE_RIM.y, "foot"),
    )
}

/// A graded path as the roads dump writes it (`roads::dumped_tracks`).
pub(super) struct Track {
    pub surface: &'static str,
    pub half_width: f32,
    pub shoulder: f32,
    pub points: Vec<Vec2>,
}

/// `roads.json`: every graded path, the road and trail graph the labs walk:
/// the routes, each site's drive, the railway bed and both haul ramps. Tracks
/// meet where one starts or ends on another's point.
#[test]
#[ignore = "writes a world dump for the offline analysis tools"]
fn dump_roads() {
    let tracks = super::roads::dumped_tracks();
    let path = out_dir().join("roads.json");
    fs::write(&path, roads_json(&tracks)).expect("write roads.json");
    println!("wrote {} tracks to {}", tracks.len(), path.display());
}

fn roads_json(tracks: &[Track]) -> String {
    let xz = |p: &Vec2| format!("[{:.3}, {:.3}]", p.x, p.y);
    let rows: Vec<_> = tracks
        .iter()
        .enumerate()
        .map(|(index, track)| {
            format!(
                "    {{\"index\": {index}, \"surface\": \"{}\", \"half_width_m\": {:.3}, \
                 \"shoulder_m\": {:.3}, \"points\": [{}]}}",
                track.surface,
                track.half_width,
                track.shoulder,
                track.points.iter().map(xz).collect::<Vec<_>>().join(", ")
            )
        })
        .collect();
    format!(
        "{{\n  \"source\": \"{}\",\n  \"tracks\": [\n{}\n  ]\n}}\n",
        source(),
        rows.join(",\n")
    )
}

const SITE_HEADER: &str =
    "site,kind,landmark,in_zone,x,z,footprint_m,entrance_x,entrance_z,junction_x,junction_z";

/// One row per site, in `LANDMARKS` order (the row is its index): its kind,
/// whether it is a named landmark, whether it is in the Zone, its middle,
/// footprint radius, entrance and the road junction its drive leaves from.
fn site_rows() -> Vec<String> {
    sites::dumped_sites()
        .enumerate()
        .map(|(index, (kind, landmark, in_zone, center, footprint, entrance, junction))| {
            format!(
                "{index},{},{landmark},{in_zone},{:.3},{:.3},{footprint:.3},{:.3},{:.3},{:.3},{:.3}",
                snake_case(&format!("{kind:?}")),
                center.x,
                center.y,
                entrance.x,
                entrance.y,
                junction.x,
                junction.y,
            )
        })
        .collect()
}

/// `sites.csv`: every site's footprint and entrance.
#[test]
#[ignore = "writes a world dump for the offline analysis tools"]
fn dump_sites() {
    let rows = site_rows();
    let path = write_csv("sites.csv", SITE_HEADER, &rows);
    println!("wrote {} sites to {}", rows.len(), path.display());
}

const DRESSING_HEADER: &str = "row,look,x,z,yaw,scale,solid,unclimbable";
/// The in-game collider dump's columns (`crate::collider_dump`), so a lab
/// reads both files with one reader.
const PILLAR_HEADER: &str = "model,pillar_index,x,z,radius,bottom,top,collider,moving";

/// A dressing look as the dumps name it: `sedan`, `glassy_tree`,
/// `symbol_arrow`.
fn look_name(look: Look) -> String {
    match look {
        Look::Prop(prop) => snake_case(&format!("{prop:?}")),
        Look::Symbol(decal) => format!("symbol_{}", snake_case(&format!("{decal:?}"))),
        other => snake_case(&format!("{other:?}")),
    }
}

/// One row per baked dressing row (`dressing/rows.rs`, the row is its index):
/// its look, spot, turn and scale, whether it is solid and whether it fences
/// the stalker out; and one row per pillar of the solid ones, posed in the
/// world as the game poses them (`model` is `dressing:<look>`, `collider` the
/// dressing row).
fn dressing_rows(terrain: &Terrain) -> (Vec<String>, Vec<String>) {
    let mut rows = Vec::new();
    let mut pillars = Vec::new();
    for (index, (row, posed)) in dressing::posed_rows(terrain).into_iter().enumerate() {
        let solid = row.look.solid();
        let look = look_name(row.look);
        rows.push(format!(
            "{index},{look},{:.3},{:.3},{:.4},{:.3},{},{}",
            row.at.x,
            row.at.y,
            row.yaw,
            row.scale,
            solid.is_some(),
            solid.is_some_and(|solid| solid.unclimbable),
        ));
        for (pillar_index, pillar) in posed.iter().enumerate() {
            pillars.push(format!(
                "dressing:{look},{pillar_index},{:.3},{:.3},{:.3},{:.3},{:.3},{index},0",
                pillar.x, pillar.z, pillar.radius, pillar.bottom, pillar.top
            ));
        }
    }
    (rows, pillars)
}

/// `dressing.csv` and `dressing_pillars.csv`: the baked Zone dressing and its
/// colliders, which the in-game collider dump older than the dressing lacks.
#[test]
#[ignore = "writes a world dump for the offline analysis tools"]
fn dump_dressing() {
    let terrain = Terrain::new();
    let (rows, pillars) = dressing_rows(&terrain);
    let path = write_csv("dressing.csv", DRESSING_HEADER, &rows);
    write_csv("dressing_pillars.csv", PILLAR_HEADER, &pillars);
    println!(
        "wrote {} dressing rows and {} pillars to {}",
        rows.len(),
        pillars.len(),
        path.display()
    );
}

#[test]
fn the_alignments_dump_names_the_frozen_lines() {
    let json = alignments_json();
    assert!(json.contains(&format!("\"spacing_m\": {:.1}", PYLON_LINE.spacing)));
    assert!(json.contains(&format!(
        "\"substation\": [{:.3}, {:.3}]",
        PYLON_LINE.substation.x, PYLON_LINE.substation.y
    )));
    assert_eq!(
        json.matches('[').count(),
        // The railway's, the pylons', the cordon's z span, entries and their spots.
        RAILWAY.len() + PYLON_LINE.towers().len() + 4 + 4
    );
}

#[test]
fn the_masks_dump_s_ground_carries_the_marsh_s_wetness() {
    let terrain = Terrain::new();
    let marsh = Ground::at(&terrain, crate::world::SWAMP);
    assert!(marsh.wetness > 0.9, "{marsh:?}");
    let dry = Ground::at(&terrain, Vec2::new(-400.0, 200.0));
    assert!(dry.wetness < 0.1, "{dry:?}");
}

#[test]
fn every_gun_stands_its_muzzle_above_the_ground() {
    let terrain = Terrain::new();
    let posts: Vec<_> = posts(&terrain).collect();
    assert_eq!(posts.len(), 12);
    for post in posts {
        let muzzle = post.muzzle_at_spawn();
        assert!(muzzle.y > terrain.height_at(post.base.x, post.base.z) + 1.0);
    }
}

#[test]
fn the_roads_dump_lists_every_graded_track_with_its_surface() {
    let tracks = super::roads::dumped_tracks();
    let json = roads_json(&tracks);
    assert_eq!(json.matches("\"surface\"").count(), tracks.len());
    for surface in ["asphalt", "dirt", "ballast", "ramp"] {
        assert!(
            json.contains(&format!("\"surface\": \"{surface}\"")),
            "{surface}"
        );
    }
    assert!(tracks.iter().all(|track| track.points.len() >= 2));
}

#[test]
fn the_sites_dump_gives_each_site_its_footprint_and_entrance() {
    let rows = site_rows();
    assert_eq!(rows.len(), 32);
    assert_eq!(SITE_HEADER.split(',').count(), 11);
    for row in &rows {
        assert_eq!(row.split(',').count(), 11, "{row}");
    }
    assert!(
        rows.iter()
            .any(|row| row.contains(",abandoned_substation,") && row.contains(",true,"))
    );
    assert!(
        rows[0].starts_with("0,institute,true,false,"),
        "{}",
        rows[0]
    );
}

#[test]
fn the_alignments_dump_names_the_cordon_s_ways_in() {
    let json = alignments_json();
    assert!(json.contains(&format!("\"cordon\": {{\"x\": {:.3}", cordon::PERIMETER_X)));
    for entry in ["\"perimeter_gate\"", "\"crawl_hole\""] {
        assert!(json.contains(entry), "{entry}");
    }
}

#[test]
fn the_masks_meta_carries_the_traversal_limits_and_tile_size() {
    let meta = meta_json(2.0, 3);
    for key in [
        "tile_size",
        "wade_depth",
        "ford_depth",
        "car_max_grade",
        "max_grade",
        "body_radius",
        "body_height",
        "step_height",
    ] {
        assert!(meta.contains(&format!("\"{key}\": ")), "{key}");
    }
}

#[test]
fn the_dressing_dump_poses_every_solid_row_s_pillars() {
    let terrain = Terrain::new();
    let (rows, pillars) = dressing_rows(&terrain);
    assert_eq!(rows.len(), dressing::posed_rows(&terrain).len());
    for row in &rows {
        assert_eq!(row.split(',').count(), 8, "{row}");
    }
    for pillar in &pillars {
        assert_eq!(pillar.split(',').count(), 9, "{pillar}");
        assert!(pillar.starts_with("dressing:"), "{pillar}");
    }
    let solid = rows.iter().filter(|row| row.contains(",true,")).count();
    assert!(solid > 0 && !pillars.is_empty());
    assert_eq!(look_name(Look::GlassyTree), "glassy_tree");
}
