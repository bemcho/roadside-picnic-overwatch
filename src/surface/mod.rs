//! Roadside's side of the procedural surfaces; the bake, the WESL library, the detail key and the
//! wetness input are `gt_surface`'s, and the water ramps are `gt_atmos`'s. Here: the bake's entry,
//! Roadside's own sets (`sets`: plaster, bitumen and rust), the tests that pin Roadside's shaders
//! to the crate's sets, and the golden traces.

#[cfg(test)]
pub(crate) mod sets;
#[cfg(test)]
mod trace;

/// The numbers of `const NAME: type = value;` in a shader's source: one for a
/// scalar, a vector's components for `vecN<f32>(a, b, c)`. For the tests that
/// pin a shader's constants to the Rust that bakes or places the same thing.
#[cfg(test)]
pub(crate) fn shader_numbers(source: &str, name: &str) -> Vec<f32> {
    let declaration = format!("const {name}: ");
    let value = source
        .split_once(&declaration)
        .and_then(|(_, rest)| rest.split_once(" = "))
        .and_then(|(_, rest)| rest.split_once(';'))
        .unwrap_or_else(|| panic!("shader constant {name} is missing"))
        .0;
    let list = value.split_once('(').map_or(value, |(_, inner)| inner);
    list.trim_end_matches(')')
        .split(',')
        .map(|number| {
            number
                .trim()
                .parse()
                .unwrap_or_else(|_| panic!("shader constant {name} is not numbers: {value}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::fs;
    use std::path::PathBuf;

    use gt_surface::bake::{ASPHALT, MUD, RECIPES, Recipe, STEEL_PLATE, patterns, write_set};

    const SEED: u32 = 1972;

    /// Bakes `recipes` into `SURFACE_BAKE_DIR` (or `target/surface-bake`).
    fn bake_into_the_bake_directory(recipes: impl IntoIterator<Item = Recipe>) {
        let dir = std::env::var_os("SURFACE_BAKE_DIR").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/surface-bake"),
            PathBuf::from,
        );
        fs::create_dir_all(&dir).expect("create the bake directory");
        for recipe in recipes {
            write_set(&dir, &recipe, &recipe.bake(recipe.size, SEED)).expect("write the set");
            println!("baked {} into {}", recipe.name, dir.display());
        }
    }

    /// The bake runs only as this ignored test, as the world dumps do; the game loads the
    /// encoded maps. It bakes the stock sets, then Roadside's own (`sets::ROADSIDE`).
    ///
    /// ```text
    /// SURFACE_BAKE_DIR=<dir> cargo test --profile playtest bake_surface_maps -- --ignored --nocapture
    /// python3 tools/encode_surface_maps.py <dir> assets/textures/surface --sources <png dir>
    /// ```
    #[test]
    #[ignore = "writes the surface maps' sources; see the doc"]
    fn bake_surface_maps() {
        bake_into_the_bake_directory(RECIPES.into_iter().chain(sets::ROADSIDE));
    }

    /// Roadside's own sets alone, for when the stock maps stand (the encoder is not
    /// byte-deterministic, so re-encoding the stock sets only moves their files):
    ///
    /// ```text
    /// SURFACE_BAKE_DIR=<empty dir> cargo test --profile playtest bake_roadside_surface_maps -- --ignored --nocapture
    /// python3 tools/encode_surface_maps.py <dir> assets/textures/surface --sources <png dir>
    /// ```
    #[test]
    #[ignore = "writes the surface maps' sources; see the doc"]
    fn bake_roadside_surface_maps() {
        bake_into_the_bake_directory(sets::ROADSIDE);
    }

    /// The numbers of the procedural `GroundScale(...)` of the terrain shader (the first,
    /// which is the procedural one): grass tile, earth tile, grass warp, earth warp, relief.
    fn procedural_ground_scale() -> Vec<f32> {
        let source = include_str!("../../assets/shaders/terrain.wesl");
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
            RECIPES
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

    /// A `const NAME: f32 = value;` of the terrain shader (the first, which is
    /// the procedural one where it has two).
    fn terrain_shader_const(name: &str) -> f32 {
        let source = include_str!("../../assets/shaders/terrain.wesl");
        let declaration = format!("const {name}: f32 = ");
        let value = source
            .split_once(&declaration)
            .and_then(|(_, rest)| rest.split_once(';'))
            .unwrap_or_else(|| panic!("shader constant {name} is missing"))
            .0;
        value.trim().parse().expect("a number")
    }

    #[test]
    fn the_terrain_shader_reads_the_sets_at_their_tile_and_relief() {
        let relief = |recipe: gt_surface::bake::Recipe| recipe.relief_m[1] - recipe.relief_m[0];
        assert_eq!(terrain_shader_const("ASPHALT_TILE"), ASPHALT.tile_m);
        assert!((terrain_shader_const("GRAIN_DEPTH") - relief(ASPHALT)).abs() < 1.0e-6);
        assert_eq!(terrain_shader_const("MUD_TILE"), MUD.tile_m);
    }

    #[test]
    fn the_hangar_shader_lays_the_plates_out_as_the_bake_does() {
        let shader = include_str!("../../assets/shaders/cutaway.wesl");
        let numbers = |name| shader_numbers(shader, name);
        assert_eq!(numbers("PLATE_TILE"), [STEEL_PLATE.tile_m]);
        assert_eq!(numbers("PLATE_SIZE"), patterns::PLATE_M);
        assert_eq!(numbers("PLATE_STAGGER"), patterns::PLATE_STAGGER_M);
    }

    const SOURCE: &str = "const A: f32 = 3.0;\nconst B: vec3<f32> = vec3<f32>(0.0, 0.75, -1.5);\n";

    #[test]
    fn a_constant_is_read_as_its_numbers() {
        assert_eq!(shader_numbers(SOURCE, "A"), [3.0]);
        assert_eq!(shader_numbers(SOURCE, "B"), [0.0, 0.75, -1.5]);
    }
}
