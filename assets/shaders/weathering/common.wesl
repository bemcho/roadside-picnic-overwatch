// The weathering library: what the families of weathered paint share. The cordon's concrete
// (`cordon.wesl`) is the first; the site buildings (masonry), the vehicles (hull) and the wrecks
// reuse every function here, so each is a whole, general function with nothing of the cordon in it.
//
// The rules a weathered shader keeps (the hangar's `cutaway.wesl` breaks them, and pays for it):
//  * The derivatives are taken first, of the world position only (`footprint`), in uniform control
//    flow, so every layer after it may branch. Never `dpdx` a computed value: it forces the layer
//    that computes it to run for every fragment.
//  * A layer is skipped where its weight or its fade is 0, and samples with `textureSampleGrad`.
//  * No function here holds an `@if`; a variant is a whole function.
//
// Imported as `package::shaders::weathering::common`.
import bevy_pbr::render::mesh_functions::get_world_from_local;
import gt_surface::plugin::noise::{fbm, hash2};
import gt_surface::plugin::wet::{Wetted, wet_surface};

const LUMA: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);

// A plane whose share of the surface is under this is not sampled (its share fades out to 0 there).
const PLANE_CUTOFF: f32 = 0.02;
// The power the normal's components are raised to for the planes' shares: high, so the planes
// cross over in a narrow band and a curved surface shows little of the blend.
const PLANE_SHARPNESS: f32 = 8.0;
// How far a modulating set may lighten or darken the paint it modulates, as a ratio.
const RATIO_RANGE: vec2<f32> = vec2<f32>(0.25, 4.0);

// Vertical faces drink less of the rain than the faces that look up: how much they keep.
const VERTICAL_WET: f32 = 0.75;
// How much of the film's gloss a vertical face keeps (the water runs off it).
const VERTICAL_GLOSS: f32 = 0.35;

// A rain streak's width across the face, and how many times as long it is as wide.
const STREAK_WIDTH: f32 = 0.12;
const STREAK_STRETCH: f32 = 12.0;

// The height up a wall's foot that grime and splash reach, in meters.
const FOOT_REACH: f32 = 0.6;

// The pixel's size on the surface: the world position's screen derivatives and the larger of
// their lengths, in meters. Take it at the top of the fragment, in uniform control flow, before
// anything branches or discards; every sampling function below takes it.
struct Footprint {
    dx: vec3<f32>,
    dy: vec3<f32>,
    width: f32,
}

fn footprint(world: vec3<f32>) -> Footprint {
    let dx = dpdx(world);
    let dy = dpdy(world);
    return Footprint(dx, dy, max(length(dx), length(dy)));
}

// The shares of the two world axes a surface faces most, as a vector that sums to 1 (the weakest
// axis has 0, and so has any plane under `PLANE_CUTOFF`): the planes a map is projected on. It is
// continuous in the normal, so no line shows where one plane takes over from another:
//  * the weakest axis's power is taken off all three, so the middle axis's weight is 0 where it ties
//    the weakest (a plane picked by a comparison would hand its whole share to the other one there);
//  * the cutoff is taken off every share and the rest renormalised, so a plane fades out to 0 at
//    `PLANE_CUTOFF` instead of dropping out with the share it holds.
// A caller taps the planes whose share is above 0. The tiny constant keeps the weights positive
// where the three axes tie (a diagonal of the cube), where the shares are a third each.
fn plane_shares(normal: vec3<f32>) -> vec3<f32> {
    let power = pow(abs(normal), vec3<f32>(PLANE_SHARPNESS));
    let weight = power - vec3<f32>(min(power.x, min(power.y, power.z))) + vec3<f32>(1.0e-6);
    let share = max(weight / (weight.x + weight.y + weight.z) - vec3<f32>(PLANE_CUTOFF), vec3<f32>(0.0));
    return share / (share.x + share.y + share.z);
}

// A tiling map projected on the world, on the two planes the surface faces most (two taps, none
// for a plane under `PLANE_CUTOFF`), with no frame or UVs of the model needed: it serves a scan,
// a stretched panel and a bent wreck alike. `tile_m` is the map's tile in meters; the taps use
// the footprint's gradients, so they may sit in a branch. Meant for the courseless sets, whose
// planes show no ghost where they cross.
fn biplanar_grad(
    tex: texture_2d<f32>, samp: sampler, world: vec3<f32>, normal: vec3<f32>, tile_m: f32,
    fp: Footprint,
) -> vec4<f32> {
    let share = plane_shares(normal);
    let scale = 1.0 / tile_m;
    var sum = vec4<f32>(0.0);
    var used = 0.0;
    if share.x > 0.0 {
        sum += share.x * textureSampleGrad(tex, samp, world.zy * scale, fp.dx.zy * scale, fp.dy.zy * scale);
        used += share.x;
    }
    if share.y > 0.0 {
        sum += share.y * textureSampleGrad(tex, samp, world.xz * scale, fp.dx.xz * scale, fp.dy.xz * scale);
        used += share.y;
    }
    if share.z > 0.0 {
        sum += share.z * textureSampleGrad(tex, samp, world.xy * scale, fp.dx.xy * scale, fp.dy.xy * scale);
        used += share.z;
    }
    return sum / max(used, 1.0e-6);
}

// Fractal noise laid on the surface the way the maps are (`plane_shares`: the two world planes the
// surface faces most, none for a plane under `PLANE_CUTOFF`), 0 around 0.5 as `fbm`'s `x` is. The
// coordinates are the world's own, so they are continuous across a faceted or curved surface:
// unlike an "along the face" coordinate built from the normal, nothing in them turns with the
// normal (the lever of that one is the position's size, hundreds of meters, times a normal's
// tiny turn, which cuts a car into straight-edged chevrons and scatters a stipple on a tyre).
// `shift` offsets the lattice, so two layers on one surface differ. No derivative is taken here.
fn biplanar_fbm(
    world: vec3<f32>, normal: vec3<f32>, shift: f32, period: f32, octaves: i32, w: f32,
) -> f32 {
    let share = plane_shares(normal);
    let at = vec2<f32>(shift);
    var sum = 0.0;
    var used = 0.0;
    if share.x > 0.0 {
        sum += share.x * fbm(world.zy + at, period, octaves, w).x;
        used += share.x;
    }
    if share.y > 0.0 {
        sum += share.y * fbm(world.xz + at, period, octaves, w).x;
        used += share.y;
    }
    if share.z > 0.0 {
        sum += share.z * fbm(world.xy + at, period, octaves, w).x;
        used += share.z;
    }
    return sum / max(used, 1.0e-6);
}

// Toksvig's variance of a tangent-space normal texel `n` (not renormalised): what its length lost
// to filtering, `(1 - l) / l`, with `l` held to at least a half so a near-zero texel stays finite.
fn toksvig(n: vec3<f32>) -> f32 {
    let l = clamp(length(n), 0.5, 1.0);
    return (1.0 - l) / l;
}

// A tangent-space normal map projected the same way, as the world-space tilt it gives: how far
// each plane's normal leans along that plane's own axes (the map's +x along the first axis, its
// +y, which points up the image, against the second). Feed it to `whiteout`. The fourth channel
// is Toksvig's variance of the filtered normals (`(1 - l) / l` of the texel's length `l`, from the
// same tap's `.xyz`, so no extra read; 0 where the pixel resolves the map, as a mip's average
// shortens it), for `roughen`.
fn biplanar_tilt_toksvig_grad(
    tex: texture_2d<f32>, samp: sampler, world: vec3<f32>, normal: vec3<f32>, tile_m: f32,
    fp: Footprint,
) -> vec4<f32> {
    let share = plane_shares(normal);
    let scale = 1.0 / tile_m;
    var tilt = vec3<f32>(0.0);
    var variance = 0.0;
    var used = 0.0;
    if share.x > 0.0 {
        let n = textureSampleGrad(tex, samp, world.zy * scale, fp.dx.zy * scale, fp.dy.zy * scale).xyz * 2.0 - 1.0;
        tilt += share.x * vec3<f32>(0.0, -n.y, n.x);
        variance += share.x * toksvig(n);
        used += share.x;
    }
    if share.y > 0.0 {
        let n = textureSampleGrad(tex, samp, world.xz * scale, fp.dx.xz * scale, fp.dy.xz * scale).xyz * 2.0 - 1.0;
        tilt += share.y * vec3<f32>(n.x, 0.0, -n.y);
        variance += share.y * toksvig(n);
        used += share.y;
    }
    if share.z > 0.0 {
        let n = textureSampleGrad(tex, samp, world.xy * scale, fp.dx.xy * scale, fp.dy.xy * scale).xyz * 2.0 - 1.0;
        tilt += share.z * vec3<f32>(n.x, -n.y, 0.0);
        variance += share.z * toksvig(n);
        used += share.z;
    }
    let norm = 1.0 / max(used, 1.0e-6);
    return vec4<f32>(tilt * norm, variance * norm);
}

// The tilt alone, for a caller that keeps its own guard against sparkle.
fn biplanar_tilt_grad(
    tex: texture_2d<f32>, samp: sampler, world: vec3<f32>, normal: vec3<f32>, tile_m: f32,
    fp: Footprint,
) -> vec3<f32> {
    return biplanar_tilt_toksvig_grad(tex, samp, world, normal, tile_m, fp).xyz;
}

// `base` made lighter or darker by how much lighter or darker the set's texel is than the set's
// average (`set_mean_luma`, its mean albedo's luminance): the luminance ratio only, never the
// set's hue, so the model's own colour stays what it is. `k` is how much of the ratio is let in,
// `fade` (0 to 1, from `shows`) how much of the detail the pixel can resolve.
fn modulate(
    base: vec3<f32>, set_albedo: vec3<f32>, set_mean_luma: f32, k: f32, fade: f32,
) -> vec3<f32> {
    let ratio = clamp(dot(set_albedo, LUMA) / max(set_mean_luma, 1.0e-4), RATIO_RANGE.x, RATIO_RANGE.y);
    return base * mix(1.0, ratio, k * fade);
}

// `normal` leaned by `tilt` (a world-space tilt, as `biplanar_tilt_grad` gives it) at `strength`:
// the detail's lean, taken into the surface's tangent plane, added to the normal. It is the
// whiteout blend for a detail that is already in world space.
fn whiteout(normal: vec3<f32>, tilt: vec3<f32>, strength: f32) -> vec3<f32> {
    let flat_tilt = tilt - normal * dot(tilt, normal);
    return normalize(normal + flat_tilt * strength);
}

// What rain does to a surface by the way it faces: a face that looks up is wet and glossy, a
// vertical one drinks less and darkens by `porosity` (0 steel to 1 soil) without much gloss.
// No puddles: a standing film is the ground's. `wet` is 0 to 1.
fn facing_wet(
    color: vec3<f32>, roughness: f32, normal: vec3<f32>, porosity: f32, wet: f32,
) -> Wetted {
    let up = smoothstep(0.5, 0.9, normal.y);
    var wetted = wet_surface(color, roughness, normal, porosity, wet * mix(VERTICAL_WET, 1.0, up), 0.0);
    wetted.roughness = mix(roughness, wetted.roughness, mix(VERTICAL_GLOSS, 1.0, up));
    return wetted;
}

// Fractal noise laid on a vertical face the way `biplanar_fbm` lays it on any surface, for the
// layers that run down a wall (streaks, stain columns): the first coordinate is the world's own
// horizontal coordinate of the vertical plane the face looks at most (`plane_shares` of the normal
// with its height dropped: a face looking along x takes z, one looking along z takes x; a narrow
// band at a corner takes both and averages), plus `offset`; the second is `up`, the layer's own
// height coordinate. Nothing in the coordinate turns with the normal: one built from the normal's
// azimuth (the position along the face) moves by the position's size times a tiny turn, which at
// the Zone's distances is dozens of lattice cells and stipples a scanned wall of noisy normals
// (the round 1 review's chevrons on the Garage and the brick factory). 0 around 0.5 as `fbm`'s
// `x` is; one `fbm` per pixel, two in the corner band. No derivative is taken here.
fn vertical_fbm(
    world: vec3<f32>, normal: vec3<f32>, offset: f32, up: f32, period: f32, octaves: i32, w: f32,
) -> f32 {
    let share = plane_shares(vec3<f32>(normal.x, 0.0, normal.z));
    var sum = 0.0;
    var used = 0.0;
    if share.x > 0.0 {
        sum += share.x * fbm(vec2<f32>(world.z + offset, up), period, octaves, w).x;
        used += share.x;
    }
    if share.z > 0.0 {
        sum += share.z * fbm(vec2<f32>(world.x + offset, up), period, octaves, w).x;
        used += share.z;
    }
    return sum / max(used, 1.0e-6);
}

// Meters along a vertical face, for a layer that cuts the face into columns (`floor`) and so
// cannot blend two planes: the world's horizontal coordinate of the vertical plane the face looks
// at most, along z for a face that looks along x and along x for one that looks along z. A flat
// panel has one normal, so one coordinate; it is never built from the normal's azimuth (see
// `vertical_fbm`). A face at 45 degrees stretches its columns by up to 1.4.
fn across_the_face(world: vec3<f32>, normal: vec3<f32>) -> f32 {
    return select(world.x, world.z, abs(normal.x) >= abs(normal.z));
}

// Where rain has run down a vertical face: thin streaks a few to a dozen centimeters wide and a
// metre or more tall, 0 to 1, none on a face that looks up. Their octaves fade a whole octave
// early (the width is doubled), as thin, long features shimmer first. `w` is the footprint's
// width. The coordinate across the streaks is `vertical_fbm`'s. No derivative is taken here.
fn rain_streaks(world: vec3<f32>, normal: vec3<f32>, w: f32) -> f32 {
    let vertical = 1.0 - smoothstep(0.3, 0.6, abs(normal.y));
    if vertical <= 0.0 {
        return 0.0;
    }
    let streaks = vertical_fbm(world, normal, 0.0, world.y / STREAK_STRETCH, STREAK_WIDTH, 2, 2.0 * w) + 0.5;
    return vertical * smoothstep(0.45, 0.7, streaks);
}

// The grime and splash at a wall's foot: 1 on the ground and gone `FOOT_REACH` meters up, more
// where it is damp (`damp` 0 to 1). `height` is the height above the surface's ground, in meters.
fn foot_grime(height: f32, damp: f32) -> f32 {
    return saturate((1.0 - smoothstep(0.0, FOOT_REACH, height)) * (0.6 + 0.6 * damp));
}

// Two random numbers from 0 to 1 for the instance the fragment belongs to, from where it stands:
// every instance sharing one material (the 23 station wagons of a look) gets its own, with no
// material of its own. Needs `VERTEX_OUTPUT_INSTANCE_INDEX`, which Bevy's mesh pipeline always
// defines; pass `in.instance_index`.
fn instance_seed(instance_index: u32) -> vec2<f32> {
    let at = get_world_from_local(instance_index)[3].xyz;
    return hash2(round(at.xz * 8.0));
}

// The height in the world of a model-space height `floor_y` (a building's floor, in the units of
// its scan) for the instance the fragment belongs to: its transform's scale and translation say
// where that floor stands wherever the instance was put, so one material serves every placement of
// a kind. Assumes the mesh's own transform carries no rotation about a horizontal axis. Needs
// `VERTEX_OUTPUT_INSTANCE_INDEX`; pass `in.instance_index`.
fn instance_floor(instance_index: u32, floor_y: f32) -> f32 {
    return (get_world_from_local(instance_index) * vec4<f32>(0.0, floor_y, 0.0, 1.0)).y;
}
