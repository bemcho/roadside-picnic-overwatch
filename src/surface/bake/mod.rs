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

fn write_set(dir: &Path, recipe: &Recipe, maps: &Maps) -> io::Result<()> {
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

    /// 2048 texels over tiles of 2 to 4 m: 1 to 2 mm a texel.
    const SIZE: usize = 2048;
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
            write_set(&dir, &recipe, &recipe.bake(SIZE, SEED)).expect("write the set");
            println!("baked {} into {}", recipe.name, dir.display());
        }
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
