// Sampling the tiled maps that surfaces are layered from.
import package::shaders::surface::noise::patch_hash;

// A tiling map without a visible lattice: every lattice point of the tiling has its own random
// offset into the map, and the four around the pixel blend bilinearly. Independent copies lose
// contrast where they blend, so the blend is rescaled from the map's average (`mean`) by the
// weights' energy. The offsets are hashed per pixel because they follow the world position:
// a baked offset map would be larger than the grain maps themselves.
fn stochastic(
    tex: texture_2d<f32>, samp: sampler, uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, mean: vec4<f32>,
) -> vec4<f32> {
    let cell = floor(uv);
    let t = fract(uv);
    let w = t * t * (3.0 - 2.0 * t);
    var blend = vec4<f32>(0.0);
    var energy = 0.0;
    for (var j = 0; j < 2; j++) {
        for (var i = 0; i < 2; i++) {
            let lattice = cell + vec2<f32>(f32(i), f32(j));
            let weight = select(1.0 - w.x, w.x, i == 1) * select(1.0 - w.y, w.y, j == 1);
            let offset = vec2<f32>(
                patch_hash(lattice + vec2<f32>(7.0, 19.0)), patch_hash(lattice + vec2<f32>(31.0, 2.0)),
            );
            blend += textureSampleGrad(tex, samp, uv + offset, dx, dy) * weight;
            energy += weight * weight;
        }
    }
    return mean + (blend - mean) / sqrt(energy);
}

// The averages of the grain maps, from the last mip level. They are not computed here: the shipped KTX2
// maps already carry each average as their 1 x 1 mip (baked once by `ctt`), so this is one texel fetch,
// and no per-map constant has to be kept in step with the bake (Precalculate once).
fn map_mean(tex: texture_2d<f32>, samp: sampler) -> vec4<f32> {
    return textureSampleLevel(tex, samp, vec2<f32>(0.5), 16.0);
}
