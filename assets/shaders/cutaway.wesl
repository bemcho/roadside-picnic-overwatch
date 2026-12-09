import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
};
import package::shaders::surface::filter::{band, grating, groove, inside, line_cover, roughen, shows, stripes};
import package::shaders::surface::noise::{fbm, hash2};
import package::shaders::surface::wet::{hollow_at, puddle_cover, puddle_rim, ripples, wet_surface};
// The deferred prepass binds the globals elsewhere, so only the forward pass reads them.
@if(!PREPASS_PIPELINE) import bevy_pbr::render::mesh_view_bindings::globals;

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
// The `concrete` set of the baked surfaces (4 m tile): the apron's, bound from the procedural
// detail on (a classic shell binds the fallback image and never reads them).
@group(constants::MATERIAL_BIND_GROUP) @binding(130) var concrete_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(131) var concrete_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(132) var concrete_normal: texture_2d<f32>;
// AO, roughness, height and the crack field.
@group(constants::MATERIAL_BIND_GROUP) @binding(133) var concrete_surface: texture_2d<f32>;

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

// The apron: the shell's flat faces past the door, poured as 4 m slabs of the baked concrete.
const APRON_Z: f32 = 14.25;
const SLAB: f32 = 4.0;
// The joints run along x = SLAB_ORIGIN_X + n * SLAB and z = APRON_Z + n * SLAB.
const SLAB_ORIGIN_X: f32 = 2.0;
const JOINT_HALF: f32 = 0.009;
const JOINT_DEPTH: f32 = 0.007;
const JOINT_DARK: vec3<f32> = vec3<f32>(0.018, 0.016, 0.013);
// The wheel tracks sit this far either side of the bay's middle.
const TRACK_HALF_GAUGE: f32 = 0.85;
const OIL_CELL: f32 = 1.1;
const OIL_SHARE: f32 = 0.14;
// A crack shows where this macro noise has risen past its first level, fully by the second.
const CRACK_GATE: vec2<f32> = vec2<f32>(0.02, 0.16);
// The sampling step, in meters, of a crack's slope.
const CRACK_STEP: f32 = 0.0015;
const DIRT_TINT: vec3<f32> = vec3<f32>(0.5, 0.56, 0.45);

const LUMA: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);
const SAFETY_YELLOW: vec3<f32> = vec3<f32>(0.80, 0.45, 0.01);
const HAZARD_BLACK: vec3<f32> = vec3<f32>(0.025, 0.025, 0.03);
const WALL_PAINT: vec3<f32> = vec3<f32>(0.20, 0.23, 0.25);

// What a floor point is made of, one stage of the floor's layers to the next.
struct FloorSurface {
    color: vec3<f32>,
    roughness: f32,
    metallic: f32,
    normal: vec3<f32>,
    occlusion: f32,
}

// The clock the ripples run on. The deferred prepass has no globals binding to read it from.
@if(PREPASS_PIPELINE)
fn apron_time() -> f32 {
    return 0.0;
}
@else
fn apron_time() -> f32 {
    return globals.time;
}

// Where the car's two wheel tracks run on the apron, broken up by `wander`.
fn apron_tracks(p: vec2<f32>, wander: f32) -> f32 {
    let off = abs(abs(p.x - bay_pose.x) - TRACK_HALF_GAUGE) + wander * 0.3;
    return 1.0 - smoothstep(0.15, 0.45, off);
}

// Oil drips by the door: a few spots in clusters, one at most per cell.
fn apron_oil(p: vec2<f32>, w: f32) -> f32 {
    let zone = (1.0 - smoothstep(0.5, 4.0, p.y - APRON_Z))
        * (1.0 - smoothstep(DOOR_HALF_WIDTH, DOOR_HALF_WIDTH + 3.0, abs(p.x)));
    let cell = floor(p / OIL_CELL);
    let a = hash2(cell + 3.0);
    let b = hash2(cell + 41.0);
    let cluster = smoothstep(0.0, 0.2, fbm(p + 5.0, 4.0, 2, w).x);
    if a.x > OIL_SHARE * zone * cluster {
        return 0.0;
    }
    // Inside its cell, so the neighbours need not be looked at.
    let centre = (cell + 0.3 + 0.4 * vec2<f32>(a.y, b.x)) * OIL_CELL;
    return inside(length(p - centre) - (0.05 + 0.13 * b.y), w);
}

// The baked concrete laid as slabs, with its live layers and the weather on it. No derivative
// is taken here: `dx` and `dy` are the fragment's own, so it may run in a branch.
@if(SURFACE_PROCEDURAL)
fn apron_concrete(p: vec2<f32>, world: vec2<f32>, w: f32, dx: vec2<f32>, dy: vec2<f32>) -> FloorSurface {
    let q = vec2<f32>(p.x + SLAB_ORIGIN_X, p.y - APRON_Z) / SLAB;
    // Each slab reads its own part of the (torus) tile, so the 4 m repeat never lines up.
    let uv = q + hash2(floor(q) + 11.0);
    let grain = textureSampleGrad(concrete_albedo, concrete_sampler, uv, dx / SLAB, dy / SLAB).rgb;
    let maps = textureSampleGrad(concrete_surface, concrete_sampler, uv, dx / SLAB, dy / SLAB);
    let micro = textureSampleGrad(concrete_normal, concrete_sampler, uv, dx / SLAB, dy / SLAB).xyz * 2.0 - 1.0;
    // The map's +x runs along world +X and its +y along -Z (as the floor plates').
    let micro_length = max(length(micro), 1.0e-3);
    var tilt = vec2<f32>(micro.x, -micro.y) / micro_length;
    let up = max(micro.z / micro_length, 0.1);

    // Joints every 4 m, the first along the door.
    let from_joint = (q - round(q)) * SLAB;
    let joint = max(line_cover(from_joint.x, JOINT_HALF, w), line_cover(from_joint.y, JOINT_HALF, w));
    tilt -= vec2<f32>(
        groove(from_joint.x, JOINT_HALF, JOINT_DEPTH, w).y,
        groove(from_joint.y, JOINT_HALF, JOINT_DEPTH, w).y,
    );

    // Cracks: the baked field where a macro layer lets a few of them show.
    let broken = smoothstep(CRACK_GATE.x, CRACK_GATE.y, fbm(p + 23.0, 3.0, 3, w).x);
    let crack = maps.a * broken;
    if crack > 0.0 {
        // A crack is a groove: the normal leans down its two sides, as far as a pixel resolves it.
        let offset = vec2<f32>(CRACK_STEP / SLAB, 0.0);
        let along_x = textureSampleGrad(concrete_surface, concrete_sampler, uv + offset, dx / SLAB, dy / SLAB).a
            - textureSampleGrad(concrete_surface, concrete_sampler, uv - offset, dx / SLAB, dy / SLAB).a;
        let along_z = textureSampleGrad(concrete_surface, concrete_sampler, uv + offset.yx, dx / SLAB, dy / SLAB).a
            - textureSampleGrad(concrete_surface, concrete_sampler, uv - offset.yx, dx / SLAB, dy / SLAB).a;
        tilt += vec2<f32>(along_x, along_z) * broken * shows(0.012, w);
    }

    // The car's tyres, rubbing the slabs dark and smooth where it drives out.
    let tyres = apron_tracks(p, fbm(p + 5.0, 2.2, 3, w).x) * saturate(0.6 + 3.0 * fbm(p, 0.4, 3, w).x);
    // Dirt along the front wall's foot, off the door.
    let foot = (1.0 - smoothstep(0.0, 0.9, p.y - APRON_Z))
        * smoothstep(DOOR_HALF_WIDTH - 0.3, DOOR_HALF_WIDTH + 0.3, abs(p.x));
    let dirt = saturate(foot * (0.6 + 1.6 * fbm(p + 13.0, 0.8, 3, w).x));
    let oil = apron_oil(p, w);

    var color = grain * (1.0 - 0.4 * tyres);
    color = mix(color, color * DIRT_TINT, dirt);
    color = mix(color, JOINT_DARK, max(joint, crack * 0.85));
    color *= mix(1.0, 0.4, oil);
    // The map's roughness, widened by the normals a mip averages away.
    let blur = saturate((1.0 - micro_length) / micro_length);
    var roughness = roughen(clamp(maps.g - 0.12 * tyres, 0.05, 1.0), 0.5 * blur);
    roughness = mix(roughness, 0.2, oil);
    var normal = normalize(vec3<f32>(tilt.x, up, tilt.y));

    // Rain: the concrete drinks it; the hollows and the joints hold it, ringed while it falls.
    let wet = surface_weather.x;
    let fill = surface_weather.y;
    if max(wet, fill) > 0.0 {
        let depth = hollow_at(world, w);
        let standing = max(puddle_cover(depth, fill), joint * smoothstep(0.0, 0.3, fill));
        let wetted = wet_surface(color, roughness, normal, 1.0, max(wet, puddle_rim(depth, fill)), standing);
        color = wetted.albedo;
        roughness = wetted.roughness;
        normal = wetted.normal;
        if standing > 0.0 && surface_weather.z > 0.0 {
            let rings = ripples(world, apron_time(), w) * (surface_weather.z * standing);
            normal = normalize(normal - vec3<f32>(rings.x, 0.0, rings.y));
        }
    }

    var apron: FloorSurface;
    apron.color = color;
    apron.roughness = roughness;
    apron.metallic = 0.0;
    apron.normal = normal;
    apron.occlusion = maps.r * (1.0 - 0.5 * max(joint, crack));
    return apron;
}

// `deck`, with the concrete apron laid over it past the door. `w` is the pixel's footprint in
// meters, `dx` and `dy` the screen derivatives of `p`.
@if(SURFACE_PROCEDURAL)
fn apron_over(
    deck: FloorSurface, p: vec2<f32>, world: vec2<f32>, w: f32, dx: vec2<f32>, dy: vec2<f32>,
) -> FloorSurface {
    let weight = saturate((p.y - APRON_Z) / max(w, 0.002) + 0.5);
    if weight <= 0.0 {
        return deck;
    }
    let apron = apron_concrete(p, world, w, dx, dy);
    var floor_out: FloorSurface;
    floor_out.color = mix(deck.color, apron.color, weight);
    floor_out.roughness = mix(deck.roughness, apron.roughness, weight);
    floor_out.metallic = mix(deck.metallic, apron.metallic, weight);
    floor_out.normal = normalize(mix(deck.normal, apron.normal, weight));
    floor_out.occlusion = mix(deck.occlusion, apron.occlusion, weight);
    return floor_out;
}
@else
fn apron_over(
    deck: FloorSurface, p: vec2<f32>, world: vec2<f32>, w: f32, dx: vec2<f32>, dy: vec2<f32>,
) -> FloorSurface {
    return deck;
}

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
    let p_dx = dpdx(p);
    let p_dy = dpdy(p);
    let footprint = max(length(p_dx), length(p_dy));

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
    let plates = FloorSurface(
        floor_color,
        floor_roughness,
        floor_metallic,
        normalize(vec3<f32>(0.6 * bump.x, bump.z, -0.6 * bump.y)),
        surface.r,
    );
    // Past the door the plates give way to the apron's concrete (a procedural detail only).
    let deck = apron_over(plates, p, in.world_position.xz, footprint, p_dx, p_dy);

    // Walls: the scan's panels and grime repainted in steel grey, darker
    // toward the floor, with a hazard band along their foot.
    let base = pbr_input.material.base_color.rgb;
    let along = select(local.x, local.z, abs(normal.x) > abs(normal.z));
    let grime = 1.0 - 0.45 * (1.0 - smoothstep(0.2, 1.4, local.y));
    var wall_color = WALL_PAINT * (0.5 + 2.0 * dot(base, LUMA)) * grime;
    let kick = band(local.y - 0.5 * KICK_BAND, 0.5 * KICK_BAND);
    let kick_color = mix(HAZARD_BLACK, SAFETY_YELLOW * 0.8, stripes((along + local.y) / 0.5));
    wall_color = mix(wall_color, kick_color, kick);

    let color = mix(mix(base, wall_color, on_wall), deck.color, on_floor);
    pbr_input.material.base_color = vec4<f32>(color, pbr_input.material.base_color.a);
    pbr_input.material.perceptual_roughness = mix(
        mix(pbr_input.material.perceptual_roughness, 0.55, on_wall),
        deck.roughness,
        on_floor,
    );
    pbr_input.material.metallic = mix(
        mix(pbr_input.material.metallic, 0.0, on_wall),
        deck.metallic,
        on_floor,
    );
    pbr_input.N = normalize(mix(pbr_input.N, deck.normal, on_floor));
    pbr_input.diffuse_occlusion *= mix(1.0, deck.occlusion, on_floor);

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr_input);
} @else {
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
