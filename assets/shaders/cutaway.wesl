import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
};
import package::shaders::surface::filter::{
    band, grating, inside, roughen, shows, specular_aa, stripes,
};
import package::shaders::surface::noise::{fbm, hash2, worley};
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

// The procedural floor (the `steel_plate` set, src/surface/bake: the plates'
// layout is pinned to `PLATE_M` and `PLATE_STAGGER_M` there by a test). The
// tile holds three columns of plates one meter wide and 1.5 m long; the middle
// column is shifted along z by PLATE_STAGGER.
const PLATE_SIZE: vec2<f32> = vec2<f32>(1.0, 1.5);
const PLATE_STAGGER: vec3<f32> = vec3<f32>(0.0, 0.75, 0.0);
// The door's sill, hall-local z (base.rs `DOOR_Z`), and the shell's inner box
// (terrain.wesl `HALL_*`), for dirt toward the walls and the door.
const DOOR_Z: f32 = 14.25;
const FLOOR_HALF_X: f32 = 17.5;
const FLOOR_FROM_Z: f32 = -19.0;
// Rain blown in past the door reaches this far.
const RAIN_REACH: f32 = 3.0;
// The car drives from its bay to this point at the door; its wheels run this
// far either side of the line.
const DOOR_AIM: vec2<f32> = vec2<f32>(0.0, 14.0);
const TRACK_HALF: f32 = 0.85;
// The repair stand (base/props.rs), where oil collects with the car's bay.
const REPAIR_STAND: vec2<f32> = vec2<f32>(-8.8, -7.3);
const OIL_CELL: f32 = 0.6;
const OIL_REACH: f32 = 2.2;
// Steel is not porous: it darkens very little when wet.
const STEEL_POROSITY: f32 = 0.1;

const LUMA: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);
const SAFETY_YELLOW: vec3<f32> = vec3<f32>(0.80, 0.45, 0.01);
const HAZARD_BLACK: vec3<f32> = vec3<f32>(0.025, 0.025, 0.03);
const WALL_PAINT: vec3<f32> = vec3<f32>(0.20, 0.23, 0.25);
const BARE_STEEL: vec3<f32> = vec3<f32>(0.32, 0.33, 0.35);
const FLOOR_DIRT: vec3<f32> = vec3<f32>(0.022, 0.02, 0.018);
const FLOOR_RUST: vec3<f32> = vec3<f32>(0.20, 0.075, 0.03);
const OIL: vec3<f32> = vec3<f32>(0.012, 0.011, 0.01);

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

// What the floor is made of at a point, ready to be blended into the shell.
struct FloorSurface {
    color: vec3<f32>,
    roughness: f32,
    metallic: f32,
    normal: vec3<f32>,
    occlusion: f32,
}

// The plate a point lies on: its column, and its row once the column's stagger
// is added. Matches the bake's `tread_plate`.
fn plate_cell(p: vec2<f32>) -> vec2<f32> {
    let column = floor(p.x / PLATE_SIZE.x);
    let phase = column - 3.0 * floor(column / 3.0);
    let stagger = PLATE_STAGGER;
    return vec2<f32>(column, floor((p.y + stagger[i32(phase)]) / PLATE_SIZE.y));
}

// How much a lane `line` (as for `walkway`) is walked: a broad soft band, so
// it takes no derivative.
fn walkway_lane(p: vec2<f32>, line: vec3<f32>) -> f32 {
    let beyond = abs(p.y - 0.5 * (line.y + line.z)) - 0.5 * (line.z - line.y);
    return (1.0 - smoothstep(0.3, 0.9, abs(p.x - line.x))) * (1.0 - smoothstep(0.0, 1.5, beyond));
}

// The car's two wheel tracks from its bay to the door, from a little behind
// its parking place to the sill.
fn car_tracks(p: vec2<f32>) -> f32 {
    let span = DOOR_AIM - bay_pose.xy;
    let reach = max(length(span), 1.0e-3);
    let heading = span / reach;
    let rel = p - bay_pose.xy;
    let along = dot(rel, heading);
    let across = rel.x * heading.y - rel.y * heading.x;
    let ends = smoothstep(-BAY_HALF.y, 0.0, along) * (1.0 - smoothstep(reach - 1.0, reach, along));
    return (1.0 - smoothstep(0.1, 0.32, abs(abs(across) - TRACK_HALF))) * ends;
}

// Oil spots (Worley cells with a random few holding one), common near the bay
// and the repair stand, rare elsewhere. `w` is the pixel's footprint; the
// edges stay soft at 2 cm.
fn oil_spots(p: vec2<f32>, w: f32) -> f32 {
    let cells = worley(p / OIL_CELL);
    let to_bay = p - bay_pose.xy;
    let to_stand = p - REPAIR_STAND;
    let cluster = max(
        exp(-dot(to_bay, to_bay) / (OIL_REACH * OIL_REACH)),
        exp(-dot(to_stand, to_stand) / (OIL_REACH * OIL_REACH)),
    );
    let present = step(cells.random.x, 0.85 * cluster);
    let radius = mix(0.1, 0.3, cells.random.y);
    return present * shows(0.06, w) * inside((cells.near - radius) * OIL_CELL, max(w, 0.02));
}

// The worn steel floor: the baked plates, each plate with its own tone and
// wear, polished along the car's tracks and the walkways, dirt in the grooves
// (more toward the walls and the door), oil under the bay and the stand, rust
// in the damp, today's lines, bay, hazard band and grate worn by the same mask,
// and rain blown in at the door standing in the grooves. It takes derivatives,
// so call it in uniform control flow.
//
// Today's (classic) floor: steel plates, cooler and less brown than the swatch,
// with a worn sheen, then the yellow lines, the hazard band and the trench
// grate, from the old 128 px maps.
@if(SURFACE_PROCEDURAL)
fn floor_surface(p: vec2<f32>) -> FloorSurface {
    // What takes a derivative comes first: the maps, the paint and the
    // footprint. The live layers after it branch.
    let uv = p / PLATE_TILE;
    let tex = textureSample(plate_albedo, plate_albedo_sampler, uv).rgb;
    let maps = textureSample(plate_surface, plate_surface_sampler, uv);
    let bump = textureSample(plate_normal, plate_normal_sampler, uv).rgb * 2.0 - 1.0;
    let sharp = max(length(bump), 0.05);
    // The normal map's +x runs along world +X and its +y along -Z. Its length
    // is what the mips lost of the tread.
    let tread_normal = vec3<f32>(bump.x, bump.z, -bump.y) / sharp;
    let normal_dx = dpdx(tread_normal);
    let normal_dy = dpdy(tread_normal);
    let w = max(fwidth(p).x, fwidth(p).y);
    let lines = max(max(walkway(p, WEST_WALKWAY), walkway(p, EAST_WALKWAY)), bay(p));
    let in_door = band(p.x, DOOR_HALF_WIDTH);
    let hazard = band(p.y - 0.5 * (HAZARD.x + HAZARD.y), 0.5 * (HAZARD.y - HAZARD.x)) * in_door;
    let grate = band(p.y - 0.5 * (GRATE.x + GRATE.y), 0.5 * (GRATE.y - GRATE.x))
        * band(p.x, DOOR_HALF_WIDTH - 0.8);
    let hazard_stripes = stripes((p.x + p.y) / 0.6);
    let bars = grating(p, 0.08, 0.015);

    // The plate's own luck: tone within 8 %, some plates newer.
    let cell = plate_cell(p);
    let luck = hash2(cell);
    let fresh = step(0.88, hash2(cell + 53.0).x);
    let tone = (1.0 + 0.16 * (luck.x - 0.5)) * mix(1.0, 1.18, fresh);

    // Where the floor is damp, dirty and walked.
    let behind_door = DOOR_Z - p.y;
    let off_door = abs(p.x) - DOOR_HALF_WIDTH;
    let near_door = (1.0 - smoothstep(0.0, 4.0, behind_door)) * (1.0 - smoothstep(0.0, 3.0, off_door));
    let from_wall = min(FLOOR_HALF_X - abs(p.x), p.y - FLOOR_FROM_Z);
    let near_wall = 1.0 - smoothstep(0.0, 1.5, from_wall);
    let toward_edges = max(near_door, 1.0 - smoothstep(0.0, 5.0, from_wall));
    let blown = (1.0 - smoothstep(RAIN_REACH - 1.0, RAIN_REACH, behind_door))
        * (1.0 - smoothstep(0.0, 1.5, off_door));
    let broad = fbm(p, 6.0, 3, w).x;
    let fine = fbm(p + 13.0, 0.4, 3, w).x;
    let traffic = max(car_tracks(p), 0.6 * max(walkway_lane(p, WEST_WALKWAY), walkway_lane(p, EAST_WALKWAY)));
    let polished = saturate(traffic * (1.0 + 0.8 * fine));
    let worn = saturate(mix(0.1, 0.45, luck.y) * (1.0 - fresh) + 0.75 * polished);

    // The relief: the tread's tops (and the bolts' heads) stand proud; the
    // flats between the lozenges and the seams are the grooves.
    let top = max(maps.a, smoothstep(0.7, 0.8, maps.b));
    let seam = 1.0 - smoothstep(0.2, 0.34, maps.b);
    let cavity = saturate((1.0 - top) * 0.75 + seam);

    // Steel, cooler and less brown than the swatch.
    let grey = dot(tex, LUMA);
    var color = mix(vec3<f32>(grey), tex, 0.6) * tone * (1.0 + 0.35 * broad);
    var roughness = clamp(maps.g, 0.4, 1.0);
    var metallic = 0.1;

    // Rust, only where it is damp, and not on the polished.
    let damp = max(near_door, near_wall);
    let rust_patch = smoothstep(0.0, 0.18, fbm(p + 71.0, 1.4, 3, w).x + 0.2 * damp);
    let rust = damp * rust_patch * (0.35 + 0.65 * cavity) * (1.0 - polished);
    color = mix(color, FLOOR_RUST, 0.8 * rust);
    roughness = mix(roughness, 0.85, rust);
    metallic = mix(metallic, 0.0, rust);

    // Bare, bright steel on the worn tops.
    let bare = worn * top;
    color = mix(color, BARE_STEEL * (1.0 + 0.3 * fine), 0.6 * bare);
    roughness = mix(roughness, 0.28, bare);
    metallic = mix(metallic, 0.7, bare);

    // The paint, thinner where it is worn and in the grooves.
    let worn_yellow = SAFETY_YELLOW * (0.6 + 1.2 * grey);
    let holds = saturate(1.0 - 0.7 * worn) * mix(0.55, 1.0, saturate(maps.b * 1.6));
    let hazard_color = mix(HAZARD_BLACK, worn_yellow, hazard_stripes);
    color = mix(color, worn_yellow, lines * holds);
    color = mix(color, hazard_color, hazard * holds);
    let painted = max(lines, hazard) * holds;
    roughness = mix(roughness, 0.6, painted);
    metallic = mix(metallic, 0.0, painted);

    // Dirt in the grooves, and oil in spots.
    let dirt_share = saturate((0.3 + 0.7 * toward_edges) * (0.7 + 0.8 * (fine + 0.5)));
    let dirt = saturate(1.2 * dirt_share * cavity * (1.0 - 0.7 * polished) * (1.0 - grate));
    color = mix(color, FLOOR_DIRT, 0.85 * dirt);
    roughness = mix(roughness, 0.9, dirt);
    metallic = mix(metallic, 0.0, dirt);
    let oil = oil_spots(p, w);
    color = mix(color, OIL, 0.85 * oil);
    roughness = mix(roughness, 0.15, oil);
    metallic = mix(metallic, 0.0, oil);

    // The trench grate lies over all of it.
    color = mix(color, mix(vec3<f32>(0.01), vec3<f32>(0.12), bars), grate);
    roughness = mix(roughness, mix(1.0, 0.45, bars), grate);
    metallic = mix(metallic, 0.8 * bars, grate);

    // What the tread's mips and its turning normal take from the highlight is
    // given back to the roughness, before the water, which stays mirror-flat.
    let lost = 0.5 * max(1.0 - length(bump), 0.0) / max(length(bump), 0.1);
    roughness = specular_aa(roughen(roughness, lost), normal_dx, normal_dy);

    // Rain blown in at the door stands in the grooves.
    let standing = saturate(surface_weather.y * blown * smoothstep(0.5, 0.85, cavity));
    let wetted = wet_surface(color, roughness, tread_normal, STEEL_POROSITY, surface_weather.x * blown, standing);
    return FloorSurface(wetted.albedo, wetted.roughness, metallic, wetted.normal, maps.r);
}

@else
fn floor_surface(p: vec2<f32>) -> FloorSurface {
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
    return FloorSurface(floor_color, floor_roughness, floor_metallic, floor_normal, surface.r);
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

    // Walls: the scan's panels and grime repainted in steel grey, darker
    // toward the floor, with a hazard band along their foot.
    let base = pbr_input.material.base_color.rgb;
    let along = select(local.x, local.z, abs(normal.x) > abs(normal.z));
    let grime = 1.0 - 0.45 * (1.0 - smoothstep(0.2, 1.4, local.y));
    var wall_color = WALL_PAINT * (0.5 + 2.0 * dot(base, LUMA)) * grime;
    let kick = band(local.y - 0.5 * KICK_BAND, 0.5 * KICK_BAND);
    let kick_color = mix(HAZARD_BLACK, SAFETY_YELLOW * 0.8, stripes((along + local.y) / 0.5));
    wall_color = mix(wall_color, kick_color, kick);

    // Floor: steel plates with their paint, laid out by `floor_surface`. After
    // the walls' derivatives: the floor's live layers loop and branch.
    let deck = floor_surface(p);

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
