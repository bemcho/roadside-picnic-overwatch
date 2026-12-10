// The cordon's concrete in a procedural detail: the baked box (its atlas colour, normal map and relief
// parallax, all kept) given what 1,266 identical panels lack: a tone and stains of its own on each,
// grime and moss at the foot, the baked `concrete` set's grain, and the weather. The set only
// lightens and darkens the box's own colour (`modulate`), never recolours it.
//
// Only a procedural detail draws this shader (a classic cordon keeps its plain material), so there
// is no classic variant; `SURFACE_UNFILTERED` reaches it through the library's `shows`.
//
// The vertex's second UV lane is written once by `WallModel::batch` (`cordon.rs`): x the panel's
// number (a Perimeter panel's carries `TALL_PANELS` more), y the vertex's height above the panel's
// foot, in meters.
import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
};
import gt_surface::plugin::filter::{line_cover, shows};
import gt_surface::plugin::noise::{fbm, hash2};
import package::shaders::weathering::common::{
    biplanar_grad, biplanar_tilt_grad, facing_wet, foot_grime, footprint, modulate, rain_streaks, whiteout,
};

// The wall's chunks fade out over a distance by a dither (`VisibilityRange`); the stock shader
// does the discard, so this one must.
@if(VISIBILITY_RANGE_DITHER)
import bevy_pbr::render::pbr_functions::visibility_range_dither;

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};

// x: how wet the weather leaves the ground, z: 1 while it rains (`surface_sync` writes it).
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> surface_weather: vec4<f32>;
// The `concrete` set of the baked surfaces (4 m tile): colour, tangent normal, then AO, roughness,
// height and the crack field.
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var concrete_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var concrete_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var concrete_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var concrete_surface: texture_2d<f32>;

// The lane's panel numbers: a Perimeter panel's number is its place in the wall plus this
// (`TALL_PANEL_FLAG` in `cordon.rs`). The height of the standard wall's top and how many times as
// high the Perimeter stands (`WALL_TOP`, `PERIMETER_RISE` there); tests pin all three.
const TALL_PANELS: f32 = 4096.0;
const WALL_TOP: f32 = 3.0370;
const PERIMETER_RISE: f32 = 3.0;

// The concrete set: its tile in meters and its mean albedo's luminance (`gt_surface::bake::CONCRETE`;
// a test pins it).
const CONCRETE_TILE: f32 = 4.0;
const CONCRETE_MEAN_LUMA: f32 = 0.1561;
// The finest grain worth showing, in meters: it fades before a pixel is as wide as half of it.
const GRAIN: f32 = 0.02;
// How much of the set's lightness, roughness and lean the box takes.
const GRAIN_TONE: f32 = 0.3;
const GRAIN_ROUGHNESS: f32 = 0.35;
const GRAIN_TILT: f32 = 0.35;
// Concrete drinks rain: it is as porous as soil.
const CONCRETE_POROSITY: f32 = 1.0;

// Each panel's tone varies by this much in all (plus or minus half of it).
const PANEL_TONE: f32 = 0.12;
// Water stains hang from the wall's top in columns this wide.
const STAIN_COLUMN: f32 = 0.45;
const STAIN_TINT: vec3<f32> = vec3<f32>(0.55, 0.52, 0.47);
// Moss on the Zone's face (the Perimeter's west one), a hair greener than the concrete.
const MOSS_TINT: vec3<f32> = vec3<f32>(0.70, 0.86, 0.50);

// The panel number and the height above its foot that `WallModel::batch` wrote, or 0 and 0 on a
// mesh without them.
@if(VERTEX_UVS_B)
fn wall_lane(in: VertexOutput) -> vec2<f32> {
    return in.uv_b;
}
@else
fn wall_lane(in: VertexOutput) -> vec2<f32> {
    return vec2<f32>(0.0);
}

// Drops the fragments of a chunk in the middle of fading out over its visibility range.
@if(VISIBILITY_RANGE_DITHER)
fn fade_with_distance(in: VertexOutput) {
    visibility_range_dither(in.position, in.visibility_range_dither);
}
@else
fn fade_with_distance(in: VertexOutput) {}

// A water stain hanging from the wall's top at `across` meters along the wall, `below_top` meters
// down from the top: some columns carry one, of its own width and length, fading toward its end.
// 0 to 1. No derivative is taken here.
fn stain_streaks(across: f32, below_top: f32, panel: f32, w: f32) -> f32 {
    let column = floor(across / STAIN_COLUMN);
    let luck = hash2(vec2<f32>(column, panel + 31.0));
    let present = step(0.55, hash2(vec2<f32>(column + 7.0, panel)).x);
    let reach = mix(0.25, 2.2, luck.x * luck.x);
    let half_width = mix(0.02, 0.09, luck.y);
    let off_middle = (fract(across / STAIN_COLUMN) - 0.5) * STAIN_COLUMN;
    let hanging = smoothstep(0.0, 0.05, below_top) * (1.0 - smoothstep(0.3 * reach, reach, below_top));
    return present * line_cover(off_middle, half_width, w) * hanging;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    // The derivatives first, in uniform control flow; every layer after this may branch.
    let fp = footprint(in.world_position.xyz);
    fade_with_distance(in);
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );

    let world = in.world_position.xyz;
    let normal = normalize(in.world_normal);
    let lane = wall_lane(in);
    let panel = round(lane.x);
    let height = lane.y;
    let tall = step(0.5 * TALL_PANELS, panel);
    let top = WALL_TOP * mix(1.0, PERIMETER_RISE, tall);
    let vertical = 1.0 - smoothstep(0.3, 0.6, abs(normal.y));
    // Meters along a vertical face, where the stains and the moss are laid out.
    let side = vec2<f32>(-normal.z, normal.x);
    let across = dot(world.xz, side) / max(length(side), 1.0e-3);
    let wet = surface_weather.x;

    // The box's own colour, its panel's tone on it: 1,266 panels, each a little lighter or darker.
    let luck = hash2(vec2<f32>(panel, 17.0));
    var color = pbr_input.material.base_color.rgb * (1.0 + PANEL_TONE * (luck.x - 0.5));
    var roughness = pbr_input.material.perceptual_roughness;
    var lit_normal = pbr_input.N;

    // The concrete's grain, only where a pixel can resolve it.
    let grain = shows(GRAIN, fp.width);
    if grain > 0.0 {
        let set_color = biplanar_grad(concrete_albedo, concrete_sampler, world, normal, CONCRETE_TILE, fp).rgb;
        let set_surface = biplanar_grad(concrete_surface, concrete_sampler, world, normal, CONCRETE_TILE, fp);
        let tilt = biplanar_tilt_grad(concrete_normal, concrete_sampler, world, normal, CONCRETE_TILE, fp);
        color = modulate(color, set_color, CONCRETE_MEAN_LUMA, GRAIN_TONE, grain);
        roughness = mix(roughness, set_surface.g, GRAIN_ROUGHNESS * grain);
        lit_normal = whiteout(lit_normal, tilt, GRAIN_TILT * grain);
    }

    // The wall's own weathering: water stains from its top edge, grime and splash at its foot, and
    // moss on the Zone's face where the foot is damp. Faces that look up have none of them.
    if vertical > 0.0 {
        // The blotch breaks a stain up: it is taken only where a stain hangs (most columns carry
        // none, and below its reach there is none).
        let hanging = stain_streaks(across, top - height, panel, fp.width) * vertical;
        if hanging > 0.0 {
            let blotch = fbm(vec2<f32>(across, height), 1.8, 2, fp.width).x;
            color = mix(color, color * STAIN_TINT, 0.6 * hanging * smoothstep(-0.12, 0.2, blotch));
        }
        let foot = foot_grime(height, wet) * vertical;
        color = color * (1.0 - 0.35 * foot);
        let zone_face = smoothstep(0.35, 0.8, -normal.x);
        if zone_face * foot > 0.0 {
            let patches = smoothstep(-0.05, 0.2, fbm(vec2<f32>(across, height) + 53.0, 0.9, 2, fp.width).x);
            color = mix(color, color * MOSS_TINT, 0.7 * zone_face * foot * patches);
        }
    }

    // The weather: concrete darkens in the damp, and the rain runs down its vertical faces.
    if wet > 0.0 {
        var streaks = 0.0;
        if surface_weather.z > 0.0 {
            streaks = rain_streaks(world, normal, fp.width) * surface_weather.z;
        }
        let wetted = facing_wet(color, roughness, lit_normal, CONCRETE_POROSITY, saturate(wet * (1.0 + 0.4 * streaks)));
        color = wetted.albedo;
        roughness = wetted.roughness;
        lit_normal = wetted.normal;
    }

    pbr_input.material.base_color = vec4<f32>(color, pbr_input.material.base_color.a);
    pbr_input.material.perceptual_roughness = roughness;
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
