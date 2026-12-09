import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
};
import package::shaders::surface::filter::{
    band, grating, groove, line_cover, shows, specular_aa, stripes,
};
import package::shaders::surface::noise::{fbm, hash2};
import package::shaders::surface::wet::wet_surface;

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};

// x: world height above which the building is cut away for the tactical view.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> cutaway: vec4<f32>;
// xyz: the middle of the hall's floor in the world; the hall stands unrotated.
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> hall_floor: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var plate_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var plate_albedo_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var plate_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var plate_normal_sampler: sampler;
// AO, roughness and metallic.
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var plate_surface: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var plate_surface_sampler: sampler;
// The parked car's bay: x, z and yaw from the floor's middle.
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var<uniform> bay_pose: vec4<f32>;
// x: how wet the weather leaves the ground, y: how full its hollows are, z: 1 while it rains.
// The shell's own surfaces read it from the procedural detail on.
@group(constants::MATERIAL_BIND_GROUP) @binding(109) var<uniform> surface_weather: vec4<f32>;
// The wall paint's set (`painted_steel`): colour, tangent normal, then AO, roughness, height and
// the chip field. Bound from the procedural detail on; classic never reads them.
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var paint_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(111) var paint_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(112) var paint_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(113) var paint_surface: texture_2d<f32>;
// The shell's grime, in the shell's own UVs: its base colour's luminance, blurred and normalised
// (`tools/prepare_hangar_textures.py --shell-grime`).
@group(constants::MATERIAL_BIND_GROUP) @binding(114) var shell_grime: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(115) var grime_sampler: sampler;

// The floor paint, in meters from the floor's middle with +Z toward the door.
// The walkway lines follow the exhibit rows (base/artifacts.rs); move them
// together.
const PLATE_TILE: f32 = 3.0;
const LINE_HALF: f32 = 0.06;
// x, then the z range, of the walkway lines beside the exhibit rows.
const WEST_WALKWAY: vec3<f32> = vec3<f32>(-5.4, -16.0, 12.0);
const EAST_WALKWAY: vec3<f32> = vec3<f32>(11.4, -14.0, 4.0);
// The car's bay, half across and half along.
const BAY_HALF: vec2<f32> = vec2<f32>(1.8, 3.4);
const DOOR_HALF_WIDTH: f32 = 11.2;
// z ranges of the trench grate and the hazard band inside the door.
const GRATE: vec2<f32> = vec2<f32>(12.5, 13.2);
const HAZARD: vec2<f32> = vec2<f32>(13.3, 14.2);
// The walls' hazard band at their foot, in meters.
const KICK_BAND: f32 = 0.35;

const LUMA: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);
const SAFETY_YELLOW: vec3<f32> = vec3<f32>(0.80, 0.45, 0.01);
const HAZARD_BLACK: vec3<f32> = vec3<f32>(0.025, 0.025, 0.03);
const WALL_PAINT: vec3<f32> = vec3<f32>(0.20, 0.23, 0.25);

// The painted walls under the procedural detail (`wall_surface`). Lengths are meters.
// The paint set's tile, and the wall panels' grid (along, up).
const PAINT_TILE: f32 = 2.0;
const PANEL: vec2<f32> = vec2<f32>(2.4, 2.1);
const SEAM_HALF: f32 = 0.004;
const SEAM_DEPTH: f32 = 0.0015;
// The scan's grime keeps this share of the paint's tone, either way.
const GRIME_RANGE: f32 = 0.15;
// A paint layer's thickness: the step at a chip's edge.
const PAINT_THICKNESS: f32 = 0.0004;
// A chip's primer ring, in the chip field's units (it is equalised, 0 to 1), and the smallest
// footprint of the field's edge, one step of its 8 bits.
const PRIMER_RING: f32 = 0.02;
const CHIP_EDGE_MIN: f32 = 0.004;
// The finest chips: no smaller than this show, and averaged by the share chipped when finer.
const CHIP_GRAIN: f32 = 0.006;
const PRIMER_OXIDE: vec3<f32> = vec3<f32>(0.20, 0.07, 0.05);
const PRIMER_GREY: vec3<f32> = vec3<f32>(0.11, 0.11, 0.12);
const BARE_STEEL: vec3<f32> = vec3<f32>(0.36, 0.36, 0.38);
const RUST: vec3<f32> = vec3<f32>(0.26, 0.095, 0.03);
const STREAK_TINT: vec3<f32> = vec3<f32>(0.62, 0.38, 0.26);
// Rust streaks run in columns this wide.
const STREAK_COLUMN: f32 = 0.05;
// Paint barely drinks: how much the rain darkens it.
const PAINT_POROSITY: f32 = 0.2;

// A line along z at x = line.x, from z = line.y to line.z.
fn walkway(p: vec2<f32>, line: vec3<f32>) -> f32 {
    let along = band(p.y - 0.5 * (line.y + line.z), 0.5 * (line.z - line.y));
    return band(p.x - line.x, LINE_HALF) * along;
}

// The outline of the parked car's bay.
fn bay(p: vec2<f32>) -> f32 {
    let d = p - bay_pose.xy;
    let yaw = bay_pose.z;
    let q = vec2<f32>(d.x * cos(yaw) - d.y * sin(yaw), d.x * sin(yaw) + d.y * cos(yaw));
    let outside = abs(q) - BAY_HALF;
    let edge = length(max(outside, vec2<f32>(0.0))) + min(max(outside.x, outside.y), 0.0);
    return band(edge, LINE_HALF);
}

// A wall's look: colour, roughness, metallic, the lit normal and ambient occlusion.
struct Wall {
    color: vec3<f32>,
    roughness: f32,
    metallic: f32,
    normal: vec3<f32>,
    occlusion: f32,
}

// The kick band at the walls' foot: hazard stripes along the wall.
fn kick_band(along: f32, height: f32) -> vec3<f32> {
    return mix(HAZARD_BLACK, SAFETY_YELLOW * 0.8, stripes((along + height) / 0.5));
}

// The shell's own UVs, which the grime mask lies in.
@if(VERTEX_UVS_A)
fn shell_uv(in: VertexOutput) -> vec2<f32> {
    return in.uv;
}
@else
fn shell_uv(in: VertexOutput) -> vec2<f32> {
    return vec2<f32>(0.0);
}

// How damp the wall is at `q` (along, up) meters: patches of it, more near the floor. 0 to 1.
fn dampness(q: vec2<f32>, height: f32, octaves: i32, w: f32) -> f32 {
    let patches = fbm(q + vec2<f32>(41.0, 17.0), 3.0, octaves, w).x + 0.5;
    return smoothstep(0.5, 0.8, patches + 0.3 * (1.0 - smoothstep(0.0, 2.0, height)));
}

// How likely the paint has failed at `q`, 0 to 1: by the seams (`seam_gap` meters from the
// nearest), in the kick zone, round the door frame (`door`) and where it is damp. Chips cluster
// where `scatter` is high, and the rare large ones sit in its peaks.
fn chip_chance(
    q: vec2<f32>, height: f32, seam_gap: f32, door: f32, damp: f32, w: f32,
) -> f32 {
    let at_seam = 1.0 - smoothstep(0.0, 0.15, seam_gap);
    let kick = 1.0 - smoothstep(0.4, 0.9, height);
    let fray = max(max(0.6 * at_seam, 0.5 * kick), max(0.7 * door, 0.4 * damp));
    let scatter = fbm(q + vec2<f32>(7.0, 53.0), 0.35, 2, w).x + 0.5;
    let large = smoothstep(0.62, 0.8, scatter);
    return saturate((0.012 + 0.22 * fray) * mix(0.4, 1.6, scatter) + 0.4 * large * fray);
}

// One rust streak: a thin line running down from `origin_y` in the column holding `q`, as long as
// its hash says, fading toward its end. 1 on it.
fn streak_below(q: vec2<f32>, origin_y: f32, w: f32) -> f32 {
    let column = floor(q.x / STREAK_COLUMN);
    let h = hash2(vec2<f32>(column, floor(origin_y * 8.0)) + 5.0);
    let streak_length = mix(0.12, 0.9, h.x);
    let down = origin_y - q.y;
    let across = (fract(q.x / STREAK_COLUMN) - 0.5) * STREAK_COLUMN;
    let width = mix(0.0015, 0.004, h.y);
    let along_it = smoothstep(0.0, 0.03, down) * (1.0 - smoothstep(0.3 * streak_length, streak_length, down));
    return line_cover(across, width, w) * along_it;
}

// The share of rust streaks at `q`: from the damp stretches of the horizontal seam above it, and
// from the damp spots above it where the paint is likely to have chipped. Only a few columns
// carry one (their hash), and none runs where nothing is damp.
fn rust_streaks(q: vec2<f32>, w: f32) -> f32 {
    let column_x = (floor(q.x / STREAK_COLUMN) + 0.5) * STREAK_COLUMN;
    let seam_y = ceil(q.y / PANEL.y) * PANEL.y;
    let seam_gate = smoothstep(0.6, 0.75, dampness(vec2<f32>(column_x, seam_y), seam_y, 1, w))
        * step(0.6, hash2(vec2<f32>(floor(q.x / STREAK_COLUMN), seam_y) + 11.0).x);
    // A row of possible chips every 0.45 m up the wall.
    let chip_y = (floor(q.y / 0.45) + 1.0) * 0.45;
    let origin = vec2<f32>(column_x, chip_y);
    let origin_damp = dampness(origin, chip_y, 1, w);
    let chip_gate = smoothstep(0.35, 0.5, chip_chance(origin, chip_y, 1.0, 0.0, origin_damp, w))
        * smoothstep(0.5, 0.7, origin_damp)
        * step(0.7, hash2(vec2<f32>(floor(q.x / STREAK_COLUMN), chip_y) + 23.0).y);
    return max(seam_gate * streak_below(q, seam_y, w), chip_gate * streak_below(q, chip_y, w));
}

// The gradient of a quantity over the surface, from its screen derivatives (Mikkelsen's surface
// gradient): `dx` and `dy` are the world position's. Zero where the surface is edge-on.
fn surface_gradient(
    dx: vec3<f32>, dy: vec3<f32>, normal: vec3<f32>, d_value_x: f32, d_value_y: f32,
) -> vec3<f32> {
    let r1 = cross(dy, normal);
    let r2 = cross(normal, dx);
    let det = dot(dx, r1);
    return (d_value_x * r1 + d_value_y * r2) * (sign(det) / max(abs(det), 1.0e-12));
}

// The painted walls, the scan's lumps traded for the paint set and the live layers.
@if(SURFACE_PROCEDURAL)
fn wall_surface(
    in: VertexOutput, local: vec3<f32>, normal: vec3<f32>, lit_normal: vec3<f32>, base: vec3<f32>,
) -> Wall {
    // The derivatives first: all of this runs for every fragment, in uniform control flow.
    let along = select(local.x, local.z, abs(normal.x) > abs(normal.z));
    let q = vec2<f32>(along, local.y);
    let world_dx = dpdx(in.world_position.xyz);
    let world_dy = dpdy(in.world_position.xyz);
    let w = max(length(world_dx), length(world_dy));
    // Image rows run down, so the map's up is the wall's up.
    let uv = vec2<f32>(along, -local.y) / PAINT_TILE;
    let uv_dx = dpdx(uv);
    let uv_dy = dpdy(uv);
    let paint = textureSampleGrad(paint_albedo, paint_sampler, uv, uv_dx, uv_dy).rgb;
    let micro = textureSampleGrad(paint_normal, paint_sampler, uv, uv_dx, uv_dy).xy * 2.0 - 1.0;
    let maps = textureSampleGrad(paint_surface, paint_sampler, uv, uv_dx, uv_dy);
    let field = maps.a;
    let field_step = max(fwidth(field), CHIP_EDGE_MIN);

    // The scan's own tone survives only as a slow grime, plus or minus GRIME_RANGE; the foot of
    // the wall is darker still.
    let mask = textureSample(shell_grime, grime_sampler, shell_uv(in)).r;
    let toward_floor = 1.0 - 0.45 * (1.0 - smoothstep(0.2, 1.4, local.y));
    let grime = (1.0 + GRIME_RANGE * (2.0 * mask - 1.0)) * toward_floor;

    // Panel seams: filtered lines with a slight groove, on a grid of PANEL meters.
    let to_seam = (fract(q / PANEL + 0.5) - 0.5) * PANEL;
    let seam_gap = min(abs(to_seam.x), abs(to_seam.y));
    let seam = max(line_cover(to_seam.x, SEAM_HALF, w), line_cover(to_seam.y, SEAM_HALF, w));
    let seam_x = groove(to_seam.x, SEAM_HALF, SEAM_DEPTH, w);
    let seam_y = groove(to_seam.y, SEAM_HALF, SEAM_DEPTH, w);

    // Where the paint has failed: a chip is wherever the chance is above the baked field, so its
    // edge is as sharp as the map. Finer than a pixel it is the share chipped.
    let door = (1.0 - smoothstep(0.0, 1.5, abs(abs(local.x) - DOOR_HALF_WIDTH)))
        * smoothstep(12.0, 14.0, local.z);
    let damp = dampness(q, local.y, 2, w);
    let chance = chip_chance(q, local.y, seam_gap, door, damp, w);
    let excess = chance - field;
    let grain = shows(CHIP_GRAIN, w);
    let lost = mix(chance, smoothstep(-field_step, field_step, excess), grain);
    let bare = mix(
        saturate(chance - PRIMER_RING),
        smoothstep(PRIMER_RING - field_step, PRIMER_RING + field_step, excess),
        grain,
    );
    // The edge of the paint's layer, from the chip mask's own derivatives.
    let edge = surface_gradient(world_dx, world_dy, normal, dpdx(lost), dpdy(lost));

    // Colour: the paint, grimed, streaked by rust below damp chips and seams, over the kick band;
    // then the chips: a primer ring (oxide or grey, by place), bare steel, and rust in the large
    // chips of the damp.
    var color = paint * grime;
    color = mix(color, color * STREAK_TINT, 0.7 * rust_streaks(q, w));
    color = mix(color, kick_band(along, local.y), band(local.y - 0.5 * KICK_BAND, 0.5 * KICK_BAND));
    color *= 1.0 - 0.5 * seam;
    let rust = bare * damp * smoothstep(0.25, 0.5, chance);
    let primer = mix(PRIMER_GREY, PRIMER_OXIDE, step(0.5, hash2(floor(q / 0.6)).x));
    color = mix(color, primer, lost);
    color = mix(color, mix(BARE_STEEL, RUST, rust), bare);
    var roughness = mix(maps.g, 0.7, lost);
    roughness = mix(roughness, mix(0.35, 0.85, rust), bare);
    let metallic = bare * (1.0 - rust) * 0.9;

    // The lit normal: the scan's, the paint's grain, the seam grooves and the paint's edge.
    let across = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(normal.x) > abs(normal.z));
    let tangent = normalize(across - normal * dot(across, normal));
    let up_raw = vec3<f32>(0.0, 1.0, 0.0) - normal * normal.y;
    let up = up_raw * inverseSqrt(max(dot(up_raw, up_raw), 1.0e-4));
    var n = lit_normal + tangent * (micro.x - seam_x.y) + up * (micro.y - seam_y.y);
    n = normalize(n + PAINT_THICKNESS * edge);
    roughness = specular_aa(roughness, dpdx(n), dpdy(n));

    // Rain darkens the paint and glosses it on the shell's outer faces only: the hall is dry.
    let outer = smoothstep(0.1, 0.5, dot(normal.xz, local.xz) / max(length(local.xz), 1.0));
    let wetted = wet_surface(color, roughness, n, PAINT_POROSITY, surface_weather.x * outer, 0.0);

    var wall: Wall;
    wall.color = wetted.albedo;
    wall.roughness = wetted.roughness;
    wall.metallic = metallic;
    wall.normal = wetted.normal;
    wall.occlusion = mix(1.0, maps.r, 0.8) * (1.0 - 0.4 * seam);
    return wall;
}
@else
fn wall_surface(
    in: VertexOutput, local: vec3<f32>, normal: vec3<f32>, lit_normal: vec3<f32>, base: vec3<f32>,
) -> Wall {
    let along = select(local.x, local.z, abs(normal.x) > abs(normal.z));
    let grime = 1.0 - 0.45 * (1.0 - smoothstep(0.2, 1.4, local.y));
    let wall_color = WALL_PAINT * (0.5 + 2.0 * dot(base, LUMA)) * grime;
    var wall: Wall;
    wall.color = mix(wall_color, kick_band(along, local.y), band(local.y - 0.5 * KICK_BAND, 0.5 * KICK_BAND));
    wall.roughness = 0.55;
    wall.metallic = 0.0;
    wall.normal = lit_normal;
    wall.occlusion = 1.0;
    return wall;
}

// The wall's normal where it is a wall. Classic leaves the scan's.
@if(SURFACE_PROCEDURAL)
fn with_wall_detail(lit_normal: vec3<f32>, wall: Wall, on_wall: f32) -> vec3<f32> {
    return normalize(mix(lit_normal, wall.normal, on_wall));
}
@else
fn with_wall_detail(lit_normal: vec3<f32>, wall: Wall, on_wall: f32) -> vec3<f32> {
    return lit_normal;
}

@if(SURFACE_PROCEDURAL)
fn wall_occlusion(wall: Wall, on_wall: f32) -> f32 {
    return mix(1.0, wall.occlusion, on_wall);
}
@else
fn wall_occlusion(wall: Wall, on_wall: f32) -> f32 {
    return 1.0;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    if in.world_position.y > cutaway.x {
        discard;
    }
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );

    // Everything below is computed for every fragment, so the derivatives
    // stay in uniform control flow, then blended in by surface.
    let local = in.world_position.xyz - hall_floor.xyz;
    let p = local.xz;
    let normal = normalize(in.world_normal);
    let on_floor = smoothstep(0.8, 0.9, normal.y) * (1.0 - smoothstep(0.15, 0.3, local.y));
    let on_wall = 1.0 - smoothstep(0.35, 0.55, abs(normal.y));

    // Floor: steel plates, cooler and less brown than the swatch, with a worn
    // sheen, then the yellow lines, the hazard band and the trench grate.
    let uv = p / PLATE_TILE;
    let plate = textureSample(plate_albedo, plate_albedo_sampler, uv).rgb;
    let surface = textureSample(plate_surface, plate_surface_sampler, uv).rgb;
    let bump = textureSample(plate_normal, plate_normal_sampler, uv).rgb * 2.0 - 1.0;
    // A second, coarse and offset sample of the same plates breaks up the
    // repeat into larger light and dark patches.
    let patches = dot(textureSample(plate_albedo, plate_albedo_sampler, uv * 0.21 + 0.37).rgb, LUMA);
    let grey = dot(plate, LUMA);
    var floor_color = mix(vec3<f32>(grey), plate, 0.6) * mix(0.8, 1.35, smoothstep(0.1, 0.35, patches));
    // A worn sheen; rough and dull enough that the seams don't glint.
    var floor_roughness = max(surface.g * 0.7, 0.42);
    var floor_metallic = surface.b * 0.25;
    let worn_yellow = SAFETY_YELLOW * (0.6 + 1.2 * grey);
    let wear = mix(0.55, 1.0, smoothstep(0.08, 0.3, grey));
    let lines = max(max(walkway(p, WEST_WALKWAY), walkway(p, EAST_WALKWAY)), bay(p)) * wear;
    floor_color = mix(floor_color, worn_yellow, lines);
    let in_door = band(p.x, DOOR_HALF_WIDTH);
    let hazard = band(p.y - 0.5 * (HAZARD.x + HAZARD.y), 0.5 * (HAZARD.y - HAZARD.x)) * in_door;
    let hazard_color = mix(HAZARD_BLACK, worn_yellow, stripes((p.x + p.y) / 0.6));
    floor_color = mix(floor_color, hazard_color, hazard * wear);
    let paint = max(lines, hazard);
    floor_roughness = mix(floor_roughness, 0.6, paint);
    floor_metallic = mix(floor_metallic, 0.0, paint);
    let grate = band(p.y - 0.5 * (GRATE.x + GRATE.y), 0.5 * (GRATE.y - GRATE.x))
        * band(p.x, DOOR_HALF_WIDTH - 0.8);
    let bars = grating(p, 0.08, 0.015);
    floor_color = mix(floor_color, mix(vec3<f32>(0.01), vec3<f32>(0.12), bars), grate);
    floor_roughness = mix(floor_roughness, mix(1.0, 0.45, bars), grate);
    floor_metallic = mix(floor_metallic, 0.8 * bars, grate);
    // The plate normal map's +x runs along world +X and its +y along -Z,
    // flattened a little.
    let floor_normal = normalize(vec3<f32>(0.6 * bump.x, bump.z, -0.6 * bump.y));

    // Walls: the scan's panels and grime repainted in steel grey, darker
    // toward the floor, with a hazard band along their foot.
    let base = pbr_input.material.base_color.rgb;
    let wall = wall_surface(in, local, normal, pbr_input.N, base);

    let color = mix(mix(base, wall.color, on_wall), floor_color, on_floor);
    pbr_input.material.base_color = vec4<f32>(color, pbr_input.material.base_color.a);
    pbr_input.material.perceptual_roughness = mix(
        mix(pbr_input.material.perceptual_roughness, wall.roughness, on_wall),
        floor_roughness,
        on_floor,
    );
    pbr_input.material.metallic = mix(
        mix(pbr_input.material.metallic, wall.metallic, on_wall),
        floor_metallic,
        on_floor,
    );
    let wall_normal = with_wall_detail(pbr_input.N, wall, on_wall);
    pbr_input.N = normalize(mix(wall_normal, floor_normal, on_floor));
    pbr_input.diffuse_occlusion *= mix(1.0, surface.r, on_floor) * wall_occlusion(wall, on_wall);

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr_input);
} @else {
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
