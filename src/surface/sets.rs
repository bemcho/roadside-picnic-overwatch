//! Roadside's own surface sets, baked after the stock ones: `plaster`, `bitumen` and `rust`.
//!
//! They are courseless micro-detail for the model's own colour to be modulated by (the
//! shaders read only a set's relative brightness, so each `albedo` is the mean the bake
//! normalises to, not a colour to be seen). Each texel is made of the crate's public
//! `patterns` and `torus` functions only; `Sample::worley` is private, so grains, flakes,
//! pits and blisters are `stones`. Every function used repeats with the tile, so the maps
//! tile whatever the texel's size. The numbers are the spec's section 2.
//!
//! `bake_surface_maps` and the golden trace (`trace.rs`) bake [`ROADSIDE`] after
//! `gt_surface::bake::RECIPES`.

use gt_surface::bake::patterns::{Sample, Stone, Stones, crack_field, saturate, stones, trowel};
use gt_surface::bake::torus::mix;
use gt_surface::bake::{Recipe, Texel};

/// Roadside's sets, in the order they are baked and traced: appended after the stock ones, so
/// no stock row of the trace moves.
pub(crate) const ROADSIDE: [Recipe; 3] = [PLASTER, BITUMEN, RUST];

/// Rendered walls: sand grain, trowel swirl, mottle and crazing. Extra: the cracks (1 along a
/// crack, a gentle noise elsewhere), spread evenly so a shader's threshold is the share shown.
pub(crate) const PLASTER: Recipe = Recipe {
    name: "plaster",
    tile_m: 2.0,
    size: 2048,
    relief_m: [-0.0012, 0.0008],
    albedo: [0.42; 3],
    cavity_m: 0.0004,
    occlusion_mean: None,
    even_extra: true,
    texel: plaster,
};

/// Flat and felt roofs: mineral granules, low blisters, binder and mottle. Extra: the blisters
/// and splits, 0 elsewhere.
pub(crate) const BITUMEN: Recipe = Recipe {
    name: "bitumen",
    tile_m: 2.0,
    size: 1024,
    relief_m: [-0.0015, 0.007],
    albedo: [0.05; 3],
    cavity_m: 0.001,
    occlusion_mean: None,
    even_extra: false,
    texel: bitumen,
};

/// Rusted metal: flakes and scale in two sizes, pits and a bloom. Extra: the flake field (flakes
/// high, the bloom's noise under them), spread evenly so a shader's threshold is the share lost.
pub(crate) const RUST: Recipe = Recipe {
    name: "rust",
    tile_m: 1.5,
    size: 2048,
    relief_m: [-0.002, 0.003],
    albedo: [0.20, 0.10, 0.05],
    cavity_m: 0.001,
    occlusion_mean: None,
    even_extra: true,
    texel: rust,
};

/// One layer of rounded things, one to a cell.
fn layer(cell_m: f32, share: f32, radius: [f32; 2]) -> Stones {
    Stones {
        cell_m,
        share,
        radius,
    }
}

/// `crack_field` on slabs about 0.7 m wide. Its cells are 1.4 m, so a 2 m tile would hold one slab
/// and the cracks would run along the tile's edges: it is read from a sample of twice the size
/// (a 4 m tile of 3 cells), which still repeats with the real tile and halves the cracks' width
/// to 3 mm.
fn crazing(sample: &Sample, salt: u32) -> f32 {
    let doubled = Sample {
        tile_m: sample.tile_m * 2.0,
        at: sample.at.map(|v| v * 2.0),
        ..*sample
    };
    crack_field(&doubled, salt)
}

/// `color` lightened or darkened by `shade`, never to black.
fn shaded(color: [f32; 3], shade: f32) -> [f32; 3] {
    color.map(|channel| channel * shade.max(0.05))
}

// Salts are ten apart: a noise of n octaves takes the n salts from its own, and two noises
// of one salt would share a hash.

fn plaster(sample: &Sample) -> Texel {
    // Sand 1 to 3 mm across.
    let sand = stones(sample, layer(0.003, 0.75, [0.2, 0.5]), 211);
    let swirl = trowel(sample, 221);
    let mottle = sample.fbm(0.35, 4, 0.55, 231);
    let wash = sample.fbm(0.06, 3, 0.5, 241);
    let crack = crazing(sample, 251);

    let mut shade = 1.0 + 0.18 * mottle + 0.1 * wash + 0.05 * swirl;
    shade *= mix(1.0, mix(0.75, 1.25, sand.tone), sand.cover * 0.6);
    shade *= 1.0 - 0.5 * crack;
    Texel {
        albedo: shaded(PLASTER.albedo, shade),
        height_m: 0.00025 * sand.rise * sand.cover + 0.00012 * swirl + 0.0001 * wash
            - 0.0009 * crack,
        roughness: saturate(0.88 + 0.06 * wash - 0.08 * sand.cover),
        // The mottle under the crack keeps the values apart: a field flat at 0 away from the
        // cracks would be ranked by texel order when it is spread evenly.
        // The cracks are about 1 % of the texels and take the top ranks (A above about 0.99);
        // below that is mottle, which a shader must not threshold as cracks.
        extra: saturate(0.65 * crack + 0.35 * (0.5 + 0.5 * mottle)),
    }
}

fn bitumen(sample: &Sample) -> Texel {
    // Granules 2 to 4 mm across, packed close; blisters 2 to 6 cm across, few and low.
    let granules = stones(sample, layer(0.004, 0.9, [0.25, 0.5]), 311);
    let blisters = stones(sample, layer(0.04, 0.15, [0.25, 0.75]), 321);
    let binder = sample.fbm(0.03, 3, 0.55, 331);
    let mottle = sample.fbm(0.3, 4, 0.5, 341);
    let split = crazing(sample, 351);
    let blister = blisters.cover * blisters.rise;
    let granule_h = 0.0015 * granules.cover * granules.rise;

    let mut shade = 1.0 + 0.3 * binder + 0.4 * mottle;
    shade *= mix(1.0, mix(0.4, 2.2, granules.tone), granules.cover * 0.9);
    // A blister's top weathers pale, its seat is dark.
    shade *= 1.0 + 0.35 * blister - 0.4 * blisters.bed;
    shade *= 1.0 - 0.6 * split;
    Texel {
        albedo: shaded(BITUMEN.albedo, shade),
        height_m: granule_h.max(0.006 * blister) + 0.0005 * binder - 0.0008 * split,
        roughness: saturate(0.9 + 0.05 * binder - 0.12 * blister - 0.05 * granules.cover),
        extra: saturate(blister.max(0.7 * split)),
    }
}

/// How much of a flake layer a texel shows: its cover, most on the raised middle.
fn flaking(stone: Stone) -> f32 {
    stone.cover * (0.55 + 0.45 * stone.rise)
}

fn rust(sample: &Sample) -> Texel {
    // Scale plates 6 to 20 mm across, flakes 3 to 8 mm, pits 1 to 4 mm.
    let scale = stones(sample, layer(0.02, 0.7, [0.15, 0.5]), 411);
    let flakes = stones(sample, layer(0.008, 0.7, [0.2, 0.5]), 421);
    let pit = stones(sample, layer(0.005, 0.3, [0.15, 0.4]), 431);
    let bloom = sample.fbm(0.25, 4, 0.5, 441);
    let grain = sample.fbm(0.01, 3, 0.5, 451);
    let pitted = pit.cover * pit.rise;
    let flaked = flaking(scale).max(flaking(flakes));
    let tint = 0.5 + 0.5 * bloom;
    // Dark brown where the bloom is low, orange where it is high.
    let color = [
        mix(0.17, 0.26, tint),
        mix(0.08, 0.12, tint),
        mix(0.045, 0.05, tint),
    ];

    let mut shade = 1.0 + 0.25 * grain;
    shade *= mix(1.0, mix(0.55, 1.45, scale.tone), scale.cover * 0.7);
    shade *= mix(1.0, mix(0.7, 1.3, flakes.tone), flakes.cover * 0.5);
    shade *= 1.0 - 0.6 * pitted;
    let scale_h = 0.0025 * scale.cover * scale.rise;
    let flake_h = 0.0015 * flakes.cover * flakes.rise;
    Texel {
        albedo: shaded(color, shade),
        height_m: scale_h.max(flake_h) + 0.0004 * bloom - 0.0015 * pitted,
        roughness: saturate(0.82 + 0.1 * bloom + 0.06 * flaked + 0.05 * pitted),
        // The bloom under the flakes keeps the values apart (see plaster).
        extra: saturate(0.8 * flaked + 0.2 * tint),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: usize = 64;

    /// Points all over a tile.
    fn points(tile_m: f32) -> impl Iterator<Item = [f32; 2]> {
        (0..2000).map(move |k| {
            let k = k as f32;
            [(k * 0.618_034).fract(), (k * 0.414_214).fract()].map(|v| v * tile_m)
        })
    }

    /// The set's value at a point, at the texel its own bake has.
    fn at(recipe: &Recipe, point: [f32; 2]) -> Texel {
        recipe.at(point, recipe.tile_m / recipe.size as f32, 9)
    }

    fn mean_of(values: impl Iterator<Item = f32>) -> f32 {
        let (sum, count) = values.fold((0.0, 0), |(sum, count), v| (sum + v, count + 1));
        sum / count as f32
    }

    /// Fails without `sets.rs` (no set to bake) and, in a texel made of a function that does not
    /// repeat with the tile, by the seam it leaves: a point one tile over reads differently.
    #[test]
    fn each_roadside_set_tiles() {
        for recipe in ROADSIDE {
            let tile = recipe.tile_m;
            let span = recipe.relief_m[1] - recipe.relief_m[0];
            // A stone's edge can land either side of a tile's border by a rounding error: a
            // few steps may differ (the crate's own seam check allows one in fifty), a seam
            // makes most.
            let (mut steps, mut seams) = (0, 0);
            for [x, y] in points(tile).take(150) {
                for shifted in [[x + tile, y], [x, y + tile]] {
                    let (here, there) = (at(&recipe, [x, y]), at(&recipe, shifted));
                    let differences = [
                        here.albedo[0] - there.albedo[0],
                        (here.height_m - there.height_m) / span,
                        here.roughness - there.roughness,
                        here.extra - there.extra,
                    ];
                    steps += 1;
                    seams += usize::from(differences.iter().any(|d| d.abs() > 0.01));
                }
            }
            assert!(seams * 50 <= steps, "{}: {seams} of {steps}", recipe.name);
        }
    }

    /// Fails without `sets.rs`; and in a texel whose shade saturates or whose mean the match
    /// cannot reach, the mean falls off the plan's number the shaders normalise by.
    #[test]
    fn each_roadside_set_keeps_its_mean_albedo_within_two_percent() {
        for recipe in ROADSIDE {
            let maps = recipe.bake(SIZE, 9);
            for (channel, target) in recipe.albedo.into_iter().enumerate() {
                let mean = mean_of(maps.albedo.iter().skip(channel).step_by(3).copied());
                assert!(
                    (mean / target - 1.0).abs() < 0.02,
                    "{} channel {channel}: {mean} for {target}",
                    recipe.name
                );
            }
        }
    }

    /// Fails without `sets.rs`; and when a set's tile, size or texel moves off the spec's
    /// table, or its texel goes flat (no relative brightness, no relief, a dead A channel)
    /// or shiny (the whole catalogue is matte: a set's G mixes into a flat 0.9).
    #[test]
    fn each_roadside_set_texel_is_as_the_spec_says() {
        // (name, tile in metres, texels a side, texel in millimetres)
        let table = [
            ("plaster", 2.0, 2048, 0.98),
            ("bitumen", 2.0, 1024, 1.95),
            ("rust", 1.5, 2048, 0.73),
        ];
        for (recipe, (name, tile_m, size, texel_mm)) in ROADSIDE.into_iter().zip(table) {
            assert_eq!(recipe.name, name);
            assert_eq!(recipe.tile_m, tile_m, "{name}'s tile");
            assert_eq!(recipe.size, size, "{name}'s size");
            let texel = recipe.tile_m / recipe.size as f32 * 1000.0;
            assert!((texel - texel_mm).abs() < 0.01, "{name}: {texel} mm");

            let texels: Vec<Texel> = points(recipe.tile_m).map(|p| at(&recipe, p)).collect();
            // The shaders take a set's brightness relative to its mean: it must vary.
            let lumas: Vec<f32> = texels
                .iter()
                .map(|t| (t.albedo[0] + t.albedo[1] + t.albedo[2]) / 3.0)
                .collect();
            let mean = mean_of(lumas.iter().copied());
            let spread = mean_of(lumas.iter().map(|l| (l - mean).powi(2))).sqrt() / mean;
            assert!(
                (0.04..1.0).contains(&spread),
                "{name}'s brightness: {spread}"
            );
            // Relief enough for a normal.
            let heights = texels.iter().map(|t| t.height_m);
            let (low, high) = heights.fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
            let span = recipe.relief_m[1] - recipe.relief_m[0];
            assert!(
                (high - low) / span > 0.1,
                "{name}'s relief: {low} to {high}"
            );
            // Matte.
            let roughness = mean_of(texels.iter().map(|t| t.roughness));
            assert!(
                (0.7..=1.0).contains(&roughness),
                "{name}'s roughness: {roughness}"
            );
            // The A channel says something.
            let extra = texels.iter().map(|t| t.extra);
            let (low, high) = extra.fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
            assert!(high - low > 0.05, "{name}'s extra: {low} to {high}");
        }
    }

    /// Fails without `sets.rs`; and when a set a threshold reads goes without `even_extra`
    /// (the share under a threshold is then no longer the threshold), or its A channel has
    /// plateaus (a flat 0 away from the cracks or flakes would be ranked by texel order).
    #[test]
    fn each_roadside_sets_extra_is_spread_evenly_where_a_threshold_reads_it() {
        assert!(PLASTER.even_extra && RUST.even_extra && !BITUMEN.even_extra);
        for recipe in [PLASTER, RUST] {
            let extra = recipe.bake(SIZE, 9).extra.data;
            for threshold in [0.1, 0.25, 0.5, 0.75, 0.9] {
                let below = extra.iter().filter(|e| **e < threshold).count();
                let share = below as f32 / extra.len() as f32;
                assert!(
                    (share - threshold).abs() < 0.01,
                    "{}: {share} under {threshold}",
                    recipe.name
                );
            }
            let mut raw: Vec<u32> = points(recipe.tile_m)
                .map(|p| at(&recipe, p).extra.to_bits())
                .collect();
            raw.sort_unstable();
            raw.dedup();
            assert!(raw.len() >= 1900, "{}: {} values", recipe.name, raw.len());
        }
    }

    /// Fails without `sets.rs`; and when a texel's height leaves the relief the height map's
    /// 0 and 1 stand for (the normal's strength is read from that span).
    #[test]
    fn each_roadside_set_holds_its_relief() {
        for recipe in ROADSIDE {
            let [low, high] = recipe.relief_m;
            for point in points(recipe.tile_m) {
                let height = at(&recipe, point).height_m;
                assert!(
                    (low..=high).contains(&height),
                    "{}: {height} at {point:?}",
                    recipe.name
                );
            }
        }
    }

    /// Fails without `sets.rs`; and when a bake reads anything but its seed (a clock, a thread).
    /// The bytes themselves are pinned by the trace (`surface_bake_trace_roadside.csv`).
    #[test]
    fn each_roadside_set_is_deterministic() {
        for recipe in ROADSIDE {
            let first = recipe.bake(SIZE, 9);
            assert_eq!(first, recipe.bake(SIZE, 9), "{}", recipe.name);
            assert_ne!(first, recipe.bake(SIZE, 10), "{}", recipe.name);
        }
    }
}
