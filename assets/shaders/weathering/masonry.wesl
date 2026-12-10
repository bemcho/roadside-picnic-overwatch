// The site buildings' and the checkpoints' scans in a procedural detail: the scan's own colour
// (one atlas, with its bricks, courses and windows already in it) with the grain of a baked set
// projected on the world, stains, grime and moss, and the weather by the way each face looks. The
// sets are courseless (`concrete`, `plaster` on the walls, `bitumen` on the roofs) and only
// lighten and darken the colour the scan has (`modulate`), never recolour it.
//
// Only a procedural detail draws this shader (a classic building keeps its plain material), so
// there is no classic variant; `SURFACE_UNFILTERED` reaches it through the library's `shows`.
//
// The layers follow the rules in `common.wesl`: the derivatives first (`footprint`), every layer
// after it skipped where its weight or its fade is 0, the maps sampled with their gradients.
import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
};
import gt_surface::plugin::filter::{roughen, shows, specular_aa};
import gt_surface::plugin::noise::fbm;
import package::shaders::weathering::common::{
    Footprint, biplanar_grad, biplanar_tilt_toksvig_grad, facing_wet, foot_grime, footprint, instance_floor,
    instance_seed, modulate, rain_streaks, whiteout,
};

// A checkpoint's meshes fade out over a distance by a dither (`VisibilityRange`); the stock
// shader does the discard, so this one must.
@if(VISIBILITY_RANGE_DITHER)
import bevy_pbr::render::pbr_functions::visibility_range_dither;

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};

// x: how wet the weather leaves the ground, z: 1 while it rains (`surface_weather` in `surface_sync`).
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> surface_weather: vec4<f32>;
// x: where the building's floor lies, in the scan's own units; y: 1 for plaster walls, 0 for concrete.
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> site: vec4<f32>;
// The walls' set: colour, tangent normal, then AO, roughness, height and the extra channel.
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var wall_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var set_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var wall_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var wall_surface: texture_2d<f32>;
// The roofs' set, `bitumen`, read through the same sampler.
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var roof_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var roof_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var roof_surface: texture_2d<f32>;

// Each set's tile in meters and its mean albedo's luminance (`gt_surface::bake::CONCRETE`,
// `surface/sets.rs`; a test pins them).
const CONCRETE_TILE: f32 = 4.0;
const CONCRETE_MEAN_LUMA: f32 = 0.1561;
const PLASTER_TILE: f32 = 2.0;
const PLASTER_MEAN_LUMA: f32 = 0.42;
const BITUMEN_TILE: f32 = 2.0;
const BITUMEN_MEAN_LUMA: f32 = 0.05;
// How porous each is (`facing_wet`: 0 steel to 1 soil).
const CONCRETE_POROSITY: f32 = 1.0;
const PLASTER_POROSITY: f32 = 0.8;
const BITUMEN_POROSITY: f32 = 0.3;

// A face is a roof when it looks up and stands above the floor: the facing's ramp (the normal's
// y) and the height's ramp (meters above the floor), so a scan's ground pad and its steps keep
// the wall set and no seam is a step.
const ROOF_FACING: vec2<f32> = vec2<f32>(0.55, 0.8);
const ROOF_HEIGHT: vec2<f32> = vec2<f32>(1.0, 2.0);
// A set is not sampled where its share of the face is under this.
const SET_CUTOFF: f32 = 0.02;

// The finest grain worth showing, in meters: it fades before a pixel is as wide as half of it.
const GRAIN: f32 = 0.02;
// How much of the set's lightness, roughness and lean the scan takes.
const GRAIN_TONE: f32 = 0.35;
const GRAIN_ROUGHNESS: f32 = 0.35;
const GRAIN_TILT: f32 = 0.5;

// Each building's tone varies by this much in all (plus or minus half of it): the spec says 5 %
// each way, the walks' check of a crop's mean colour says within 3 %, so 3 %.
const INSTANCE_TONE: f32 = 0.06;
// Dirt streaks down vertical faces in columns this wide; they start this far above the floor.
const STAIN_COLUMN: f32 = 0.35;
const STAIN_STRETCH: f32 = 10.0;
const STAIN_TINT: vec3<f32> = vec3<f32>(0.62, 0.60, 0.55);
// Moss and damp, a hair greener than the wall, low on it and on faces that look up.
const MOSS_TINT: vec3<f32> = vec3<f32>(0.72, 0.86, 0.52);

// What one set gives a pixel: the set's colour, its roughness, the lean of its normal map and the
// variance of its filtered normals (Toksvig, from the length of the same taps).
struct Grain {
    color: vec3<f32>,
    roughness: f32,
    tilt: vec3<f32>,
    variance: f32,
}

// A set read at the pixel, on the two planes the face looks along.
fn set_grain(
    albedo: texture_2d<f32>, normal_map: texture_2d<f32>, surface: texture_2d<f32>,
    world: vec3<f32>, normal: vec3<f32>, tile: f32, fp: Footprint,
) -> Grain {
    let color = biplanar_grad(albedo, set_sampler, world, normal, tile, fp).rgb;
    let rough = biplanar_grad(surface, set_sampler, world, normal, tile, fp).g;
    let tilt = biplanar_tilt_toksvig_grad(normal_map, set_sampler, world, normal, tile, fp);
    return Grain(color, rough, tilt.xyz, tilt.w);
}

// How much of a face is roof: it looks up and stands above the floor. `normal` is the face's own
// (unit) normal, `height` meters above the floor.
fn roof_share(normal: vec3<f32>, height: f32) -> f32 {
    return smoothstep(ROOF_FACING.x, ROOF_FACING.y, normal.y) * smoothstep(ROOF_HEIGHT.x, ROOF_HEIGHT.y, height);
}

// Dirt that has run down a vertical face: columns of varying width a metre or more long, 0 to 1,
// none on a face that looks up and none low at the foot (grime has that). A scan has no top edge
// in its data to hang them from, so they come from a stretched noise, as a wall's rain marks do.
// `seed` keeps one building's columns from another's; `w` is the footprint's width. No derivative
// is taken here.
fn dirt_streaks(world: vec3<f32>, normal: vec3<f32>, height: f32, seed: f32, w: f32) -> f32 {
    let vertical = 1.0 - smoothstep(0.3, 0.6, abs(normal.y));
    if vertical <= 0.0 {
        return 0.0;
    }
    let side = vec2<f32>(-normal.z, normal.x);
    let across = dot(world.xz, side) / max(length(side), 1.0e-3);
    let columns = fbm(vec2<f32>(across + 61.0 * seed, height / STAIN_STRETCH), STAIN_COLUMN, 2, 2.0 * w).x + 0.5;
    return vertical * smoothstep(0.55, 0.8, columns) * smoothstep(0.6, 1.6, height);
}

// Drops the fragments of a mesh in the middle of fading out over its visibility range.
@if(VISIBILITY_RANGE_DITHER)
fn fade_with_distance(in: VertexOutput) {
    visibility_range_dither(in.position, in.visibility_range_dither);
}
@else
fn fade_with_distance(in: VertexOutput) {}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    // The derivatives first, in uniform control flow; every layer after this may branch.
    let fp = footprint(in.world_position.xyz);
    let normal_dx = dpdx(in.world_normal);
    let normal_dy = dpdy(in.world_normal);
    fade_with_distance(in);
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );

    let world = in.world_position.xyz;
    let normal = normalize(in.world_normal);
    let wet = surface_weather.x;
    let plaster = site.y > 0.5;
    let height = world.y - instance_floor(in.instance_index, site.x);
    let roof = roof_share(normal, height);
    let vertical = 1.0 - smoothstep(0.3, 0.6, abs(normal.y));
    let seed = instance_seed(in.instance_index);

    // The scan's own colour, this building's tone on it: no two of one kind look the same.
    var color = pbr_input.material.base_color.rgb * (1.0 + INSTANCE_TONE * (seed.x - 0.5));
    var roughness = pbr_input.material.perceptual_roughness;
    var lit_normal = pbr_input.N;
    // The normals' variance the set's micro-normals leave unresolved, as the lean takes them.
    var variance = 0.0;

    // The sets' grain, only where a pixel can resolve it: the wall set on the faces that are
    // walls, bitumen on the roofs, each sampled only where it has a share.
    let grain = shows(GRAIN, fp.width);
    if grain > 0.0 {
        let wall_share = select(1.0 - roof, 0.0, roof >= 1.0 - SET_CUTOFF);
        let roof_part = select(0.0, roof, roof > SET_CUTOFF);
        let wall_tile = select(CONCRETE_TILE, PLASTER_TILE, plaster);
        let wall_mean = select(CONCRETE_MEAN_LUMA, PLASTER_MEAN_LUMA, plaster);
        var gain = 0.0;
        var rough = 0.0;
        var tilt = vec3<f32>(0.0);
        var unresolved = 0.0;
        if wall_share > 0.0 {
            let grained = set_grain(wall_albedo, wall_normal, wall_surface, world, normal, wall_tile, fp);
            gain += wall_share * modulate(vec3<f32>(1.0), grained.color, wall_mean, GRAIN_TONE, grain).x;
            rough += wall_share * grained.roughness;
            tilt += wall_share * grained.tilt;
            unresolved += wall_share * grained.variance;
        }
        if roof_part > 0.0 {
            let grained = set_grain(roof_albedo, roof_normal, roof_surface, world, normal, BITUMEN_TILE, fp);
            gain += roof_part * modulate(vec3<f32>(1.0), grained.color, BITUMEN_MEAN_LUMA, GRAIN_TONE, grain).x;
            rough += roof_part * grained.roughness;
            tilt += roof_part * grained.tilt;
            unresolved += roof_part * grained.variance;
        }
        let used = max(wall_share + roof_part, 1.0e-3);
        color = color * (gain / used);
        roughness = mix(roughness, rough / used, GRAIN_ROUGHNESS * grain);
        lit_normal = whiteout(lit_normal, tilt / used, GRAIN_TILT * grain);
        variance = GRAIN_TILT * GRAIN_TILT * grain * unresolved / used;
    }

    // The building's own weathering: dirt down its vertical faces, grime and damp at its foot,
    // moss in the damp on the faces that look up.
    let streaks = shows(STAIN_COLUMN, fp.width);
    if streaks > 0.0 {
        let stain = dirt_streaks(world, normal, height, seed.y, fp.width) * streaks;
        color = mix(color, color * STAIN_TINT, 0.5 * stain);
    }
    let foot = foot_grime(height, wet) * vertical;
    color = color * (1.0 - 0.3 * foot);
    color = mix(color, color * MOSS_TINT, 0.5 * foot * (0.3 + 0.7 * wet));
    if wet > 0.0 {
        let up = smoothstep(0.5, 0.9, normal.y);
        let patches = smoothstep(-0.05, 0.25, fbm(world.xz + 17.0 * seed, 0.8, 2, fp.width).x);
        color = mix(color, color * MOSS_TINT, 0.5 * up * wet * patches);
    }

    // The weather: the walls darken in the damp by their porosity, the roofs gloss, and the
    // rain runs down the vertical faces.
    if wet > 0.0 {
        let porosity = mix(select(CONCRETE_POROSITY, PLASTER_POROSITY, plaster), BITUMEN_POROSITY, roof);
        let runs = rain_streaks(world, normal, fp.width) * surface_weather.z;
        let wetted = facing_wet(color, roughness, lit_normal, porosity, saturate(wet * (1.0 + 0.4 * runs)));
        color = wetted.albedo;
        roughness = wetted.roughness;
        lit_normal = wetted.normal;
    }

    pbr_input.material.base_color = vec4<f32>(color, pbr_input.material.base_color.a);
    // Both guards against sparkle, after the weather (a wet roof is the glossy one): the set's
    // unresolved normals (Toksvig) and the geometry's own normal turning within a pixel.
    pbr_input.material.perceptual_roughness = specular_aa(roughen(roughness, variance), normal_dx, normal_dy);
    pbr_input.N = lit_normal;

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr_input);
} @else {
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
