//! The world's dumps (see `crate::dump`): the terrain and placement masks on a
//! grid, and the Perimeter guns' posts.

use std::fs;

use bevy::prelude::*;

use crate::dump::{out_dir, source, write_csv};
use crate::player::ON_FOOT_MAX_GRADE;

use super::canopy;
use super::sites;
use super::terrain::{HALF_SIZE, SPACING, Terrain};
use super::turrets::{Gun, Post, posts};

/// The placement masks after TerrainLab's three planes, in `masks.bin`.
const MASKS: [&str; 3] = ["base_mask", "canopy_wood", "site_clearance"];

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

/// `masks/`: over the playable square, row-major (z rows, x columns),
/// little-endian `f32` planes. `field.bin` holds TerrainLab's three: the
/// rendered height (`mesh_height_at`), water depth and road mask; `masks.bin`
/// holds `MASKS`: the yard's levelling, how deep into a dense wood, and 1.0
/// within a site's or building's footprint.
#[test]
#[ignore = "writes a world dump for the offline analysis tools"]
fn dump_masks() {
    let terrain = Terrain::new();
    let spacing = spacing();
    let cells = (2.0 * HALF_SIZE / spacing).round() as usize + 1;
    let origin = -HALF_SIZE;
    let mut planes = vec![Vec::with_capacity(cells * cells); 3 + MASKS.len()];
    for row in 0..cells {
        let z = origin + row as f32 * spacing;
        for column in 0..cells {
            let x = origin + column as f32 * spacing;
            let at = Vec2::new(x, z);
            let values = [
                terrain.mesh_height_at(at),
                terrain.water_depth_at(x, z),
                terrain.road_mask(x, z),
                terrain.base_mask(x, z),
                canopy::wood(at),
                f32::from(u8::from(sites::clear_footprint(at, 0.0))),
            ];
            for (plane, value) in planes.iter_mut().zip(values) {
                plane.push(value);
            }
        }
    }
    let dir = out_dir().join("masks");
    fs::create_dir_all(&dir).expect("create the masks directory");
    fs::write(dir.join("field.bin"), planes_bytes(&planes[..3])).expect("write field.bin");
    fs::write(dir.join("masks.bin"), planes_bytes(&planes[3..])).expect("write masks.bin");
    let meta = format!(
        "{{\n  \"source\": \"{}\",\n  \"spacing\": {spacing},\n  \"origin_x\": {origin},\n  \
         \"origin_z\": {origin},\n  \"dim_x\": {cells},\n  \"dim_z\": {cells},\n  \
         \"half_size\": {HALF_SIZE},\n  \"max_grade\": {ON_FOOT_MAX_GRADE},\n  \
         \"height\": \"Terrain::mesh_height_at\",\n  \
         \"field_planes\": [\"height\", \"water_depth\", \"road_mask\"],\n  \
         \"mask_planes\": [{}]\n}}\n",
        source(),
        MASKS.map(|name| format!("\"{name}\"")).join(", "),
    );
    fs::write(dir.join("meta.json"), meta).expect("write meta.json");
    println!(
        "wrote {cells} x {cells} cells at {spacing} m to {}",
        dir.display()
    );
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
