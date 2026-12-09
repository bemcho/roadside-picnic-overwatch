//! The surface maps' bake: periodic noise (`torus`), the patterns built on it
//! (`patterns`) and one recipe per set (`sets`), written as `.npy` arrays that
//! `tools/encode_surface_maps.py` turns into the game's KTX2 maps.
//!
//! ```text
//! SURFACE_BAKE_DIR=<dir> cargo test --profile playtest bake_surface_maps -- --ignored --nocapture
//! python3 tools/encode_surface_maps.py <dir> assets/textures/surface --sources <png dir>
//! ```
//!
//! For each set: `<set>_albedo.npy` (size, size, 3: linear colour),
//! `<set>_{height,roughness,occlusion,extra}.npy` (size, size: 0 to 1) and
//! `<set>.json` with the tile's width and the height map's span in meters.

mod npy;
mod patterns;
mod sets;
mod torus;

use std::fs;
use std::io;
use std::path::Path;

use sets::{Maps, Recipe};

// The golden trace (`surface/trace.rs`) reads the stock sets and the writer from here.
pub(super) use sets::RECIPES;

pub(super) fn write_set(dir: &Path, recipe: &Recipe, maps: &Maps) -> io::Result<()> {
    let square = [maps.size, maps.size];
    let path = |map: &str| dir.join(format!("{}_{map}.npy", recipe.name));
    npy::write(&path("albedo"), &[maps.size, maps.size, 3], &maps.albedo)?;
    npy::write(&path("height"), &square, &maps.height.data)?;
    npy::write(&path("roughness"), &square, &maps.roughness.data)?;
    npy::write(&path("occlusion"), &square, &maps.occlusion.data)?;
    npy::write(&path("extra"), &square, &maps.extra.data)?;
    let [low, high] = recipe.relief_m;
    fs::write(
        dir.join(format!("{}.json", recipe.name)),
        format!(
            "{{\"tile_m\": {}, \"height_m\": {}}}\n",
            recipe.tile_m,
            high - low
        ),
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    const SEED: u32 = 1972;

    #[test]
    #[ignore = "writes the surface maps' sources; see the module's doc"]
    fn bake_surface_maps() {
        let dir = std::env::var_os("SURFACE_BAKE_DIR").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/surface-bake"),
            PathBuf::from,
        );
        fs::create_dir_all(&dir).expect("create the bake directory");
        for recipe in sets::RECIPES {
            write_set(&dir, &recipe, &recipe.bake(recipe.size, SEED)).expect("write the set");
            println!("baked {} into {}", recipe.name, dir.display());
        }
    }

    /// The numbers of the procedural `GroundScale(...)` of the terrain shader (the first,
    /// which is the procedural one): grass tile, earth tile, grass warp, earth warp, relief.
    fn procedural_ground_scale() -> Vec<f32> {
        let source = include_str!("../../../assets/shaders/terrain.wesl");
        let (_, rest) = source
            .split_once("return GroundScale(")
            .expect("the shader returns a GroundScale");
        let (list, _) = rest.split_once(')').expect("the literal closes");
        list.split(',')
            .map(|number| number.trim().parse().expect("a number"))
            .collect()
    }

    #[test]
    fn the_terrain_shader_draws_the_ground_sets_at_their_tile() {
        let scale = procedural_ground_scale();
        let tile = |name: &str| {
            sets::RECIPES
                .iter()
                .find(|recipe| recipe.name == name)
                .unwrap_or_else(|| panic!("no set named {name}"))
                .tile_m
        };
        assert_eq!(scale[0], tile("grass"));
        assert_eq!(scale[1], tile("soil"));
    }

    #[test]
    fn the_ground_warp_never_folds_or_stretches_the_maps_past_twofold() {
        // The warp is value noise over 4 m cells: at most 0.375 m of shift per metre, so a
        // warp of k metres stretches the maps by 1 / (1 - 0.375 k): twofold at 1.33 m, a fold
        // (mirrored patches, streaks) from 2.67 m.
        let scale = procedural_ground_scale();
        for warp in &scale[2..4] {
            assert!(
                *warp <= 1.3,
                "a warp of {warp} m stretches the map past twofold"
            );
        }
        // Real-size pebbles and blades have no relief slide: it would smear with the camera.
        assert_eq!(scale[4], 0.0);
    }

    #[test]
    fn a_set_is_written_under_the_names_the_encoder_reads() {
        let dir = std::env::temp_dir().join(format!("surface-bake-test-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("create the test directory");
        let recipe = sets::RECIPES[0];
        write_set(&dir, &recipe, &recipe.bake(8, SEED)).expect("write the set");
        let length = |name: &str| {
            let file = dir.join(format!("{}{name}", recipe.name));
            fs::metadata(file).map(|m| m.len()).ok()
        };
        assert_eq!(length("_albedo.npy"), Some(128 + 8 * 8 * 3 * 4));
        for map in ["height", "roughness", "occlusion", "extra"] {
            assert_eq!(length(&format!("_{map}.npy")), Some(128 + 8 * 8 * 4));
        }
        assert!(length(".json").is_some());
        fs::remove_dir_all(&dir).expect("remove the test directory");
    }
}
