import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
};
import gt_surface::plugin::filter::{
    band, grating, groove, inside, line_cover, roughen, shows, specular_aa, stripes,
};
import gt_surface::plugin::noise::{fbm, hash2, worley};
import gt_surface::plugin::wet::{hollow_at, puddle_cover, puddle_rim, ripples, wet_surface, Wetted};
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

// The procedural floor (the `steel_plate` set, `gt_surface::bake`: the plates'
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
const APRON_OIL_CELL: f32 = 1.1;
const APRON_OIL_SHARE: f32 = 0.14;
// A crack shows where this macro noise has risen past its first level, fully by the second.
const CRACK_GATE: vec2<f32> = vec2<f32>(0.02, 0.16);
// The sampling step, in meters, of a crack's slope.
const CRACK_STEP: f32 = 0.0015;
const DIRT_TINT: vec3<f32> = vec3<f32>(0.5, 0.56, 0.45);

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
// The coarse chips the field is thresholded for, 5 cm (the 10 to 15 cm ones are above it): the
// threshold is exact for pixels up to 12 mm wide (`shows` fades it from a quarter to a half of
// this) and the share chipped past 25 mm. From the walk camera the wall's pixel is 3 to 10 mm,
// so the large chips keep their edges there; a finer value (it was 6 mm) lost every chip.
const CHIP_GRAIN: f32 = 0.05;
const PRIMER_OXIDE: vec3<f32> = vec3<f32>(0.20, 0.07, 0.05);
const PRIMER_GREY: vec3<f32> = vec3<f32>(0.11, 0.11, 0.12);
const WALL_BARE_STEEL: vec3<f32> = vec3<f32>(0.36, 0.36, 0.38);
const RUST: vec3<f32> = vec3<f32>(0.26, 0.095, 0.03);
const STREAK_TINT: vec3<f32> = vec3<f32>(0.62, 0.38, 0.26);
// Rust streaks run in columns this wide.
const STREAK_COLUMN: f32 = 0.05;
// Streaks show only where a pixel (meters) is finer than this: full under the first, none past the second.
const STREAK_FADE_FROM: f32 = 0.003;
const STREAK_FADE_TO: f32 = 0.004;
// One octave of noise spreads 0.176 (the standard deviation of `gnoise`; octaves of amplitude 1, 1/2,
// 1/4) where two spread 0.197 and three 0.202: a noise that dropped its finer octaves is scaled by
// the ratio, so the share above and below its thresholds (the damp patches, the large chips) stays
// near what it was. The floor's noises had three octaves (1.146, kept at 1.14), the wall's two (1.118).
const FLOOR_OCTAVE_GAIN: f32 = 1.14;
const WALL_OCTAVE_GAIN: f32 = 1.12;
// The height above which no rust streak starts from a chip (see `rust_streaks`).
const CHIP_STREAK_TOP: f32 = 0.6;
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

// Where the oil clusters have faded to less than this, there is no spot worth the Worley search
// (at most 5 % of the cells would hold one, 3.8 m from the bay or the stand; about three small
// spots of the whole hall lie beyond).
const OIL_FAR: f32 = 0.05;

// Oil spots (Worley cells with a random few holding one), common near the bay
// and the repair stand, rare elsewhere. `w` is the pixel's footprint; the
// edges stay soft at 2 cm.
fn oil_spots(p: vec2<f32>, w: f32) -> f32 {
    let to_bay = p - bay_pose.xy;
    let to_stand = p - REPAIR_STAND;
    let cluster = max(
        exp(-dot(to_bay, to_bay) / (OIL_REACH * OIL_REACH)),
        exp(-dot(to_stand, to_stand) / (OIL_REACH * OIL_REACH)),
    );
    if cluster < OIL_FAR {
        return 0.0;
    }
    let cells = worley(p / OIL_CELL);
    let present = step(cells.random.x, 0.85 * cluster);
    let radius = mix(0.1, 0.3, cells.random.y);
    return present * shows(0.06, w) * inside((cells.near - radius) * OIL_CELL, max(w, 0.02));
}

// What the floor's antialiased marks cover at a point: today's lines and bay, the hazard band
// and its stripes, the trench grate and its bars. They take derivatives (`fwidth`), so
// `floor_paint` runs for every fragment, in uniform control flow, and `floor_surface` reads it.
struct FloorPaint {
    lines: f32,
    hazard: f32,
    hazard_stripes: f32,
    grate: f32,
    bars: f32,
}

@if(SURFACE_PROCEDURAL)
fn floor_paint(p: vec2<f32>) -> FloorPaint {
    let in_door = band(p.x, DOOR_HALF_WIDTH);
    var paint: FloorPaint;
    paint.lines = max(max(walkway(p, WEST_WALKWAY), walkway(p, EAST_WALKWAY)), bay(p));
    paint.hazard = band(p.y - 0.5 * (HAZARD.x + HAZARD.y), 0.5 * (HAZARD.y - HAZARD.x)) * in_door;
    paint.hazard_stripes = stripes((p.x + p.y) / 0.6);
    paint.grate = band(p.y - 0.5 * (GRATE.x + GRATE.y), 0.5 * (GRATE.y - GRATE.x))
        * band(p.x, DOOR_HALF_WIDTH - 0.8);
    paint.bars = grating(p, 0.08, 0.015);
    return paint;
}

// The plate's tread normal from its map's bump (a raw sample, 0 to 1 rescaled to -1 to 1). The
// normal map's +x runs along world +X and its +y along -Z. The bump's length is what the mips
// lost of the tread.
fn tread_of(bump: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(bump.x, bump.z, -bump.y) / max(length(bump), 0.05);
}

fn plate_bump(uv: vec2<f32>, uv_dx: vec2<f32>, uv_dy: vec2<f32>) -> vec3<f32> {
    return textureSampleGrad(plate_normal, plate_normal_sampler, uv, uv_dx, uv_dy).rgb * 2.0 - 1.0;
}

// The worn steel floor: the baked plates, each plate with its own tone and
// wear, polished along the car's tracks and the walkways, dirt in the grooves
// (more toward the walls and the door), oil under the bay and the stand, rust
// in the damp, today's lines, bay, hazard band and grate (`paint`) worn by the same mask,
// and rain blown in at the door standing in the grooves. It takes no derivative
// (`p_dx` and `p_dy` are the fragment's, taken in uniform control flow), so it may run in a branch.
//
// Today's (classic) floor: steel plates, cooler and less brown than the swatch,
// with a worn sheen, then the yellow lines, the hazard band and the trench
// grate, from the old 128 px maps.
@if(SURFACE_PROCEDURAL)
fn floor_surface(p: vec2<f32>, p_dx: vec2<f32>, p_dy: vec2<f32>, paint: FloorPaint) -> FloorSurface {
    let uv = p / PLATE_TILE;
    let uv_dx = p_dx / PLATE_TILE;
    let uv_dy = p_dy / PLATE_TILE;
    let tex = textureSampleGrad(plate_albedo, plate_albedo_sampler, uv, uv_dx, uv_dy).rgb;
    let maps = textureSampleGrad(plate_surface, plate_surface_sampler, uv, uv_dx, uv_dy);
    let bump = plate_bump(uv, uv_dx, uv_dy);
    let tread_normal = tread_of(bump);
    let w = max(abs(p_dx.x) + abs(p_dy.x), abs(p_dx.y) + abs(p_dy.y));
    let lines = paint.lines;
    let hazard = paint.hazard;
    let grate = paint.grate;
    let hazard_stripes = paint.hazard_stripes;
    let bars = paint.bars;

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
    let broad = FLOOR_OCTAVE_GAIN * fbm(p, 6.0, 1, w).x;
    let fine = FLOOR_OCTAVE_GAIN * fbm(p + 13.0, 0.4, 1, w).x;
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
    // Nowhere else, so the noise is not even sampled there.
    let damp = max(near_door, near_wall);
    var rust = 0.0;
    if damp > 0.0 {
        let rust_patch = smoothstep(0.0, 0.18, FLOOR_OCTAVE_GAIN * fbm(p + 71.0, 1.4, 1, w).x + 0.2 * damp);
        rust = damp * rust_patch * (0.35 + 0.65 * cavity) * (1.0 - polished);
    }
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

    // What the tread's mips take from the highlight is given back to the roughness (Toksvig), before
    // the water, which stays mirror-flat. The floor has no other specular antialiasing: the tread's
    // turn over a pixel is not read (two taps were dropped, H2), and the flat floor's geometric
    // normal does not turn.
    let lost = 0.5 * max(1.0 - length(bump), 0.0) / max(length(bump), 0.1);
    roughness = roughen(roughness, lost);

    // Rain blown in at the door stands in the grooves.
    let standing = saturate(surface_weather.y * blown * smoothstep(0.5, 0.85, cavity));
    // Away from the door nothing is wet or standing, and `wet_surface` would leave the surface as it
    // is (to float rounding: its `pow(c, 1.0)` and `normalize`).
    var wetted = Wetted(color, roughness, tread_normal);
    if blown > 0.0 {
        wetted = wet_surface(color, roughness, tread_normal, STEEL_POROSITY, surface_weather.x * blown, standing);
    }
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
fn dampness(q: vec2<f32>, height: f32, octaves: i32, gain: f32, w: f32) -> f32 {
    let patches = gain * fbm(q + vec2<f32>(41.0, 17.0), 3.0, octaves, w).x + 0.5;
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
    let scatter = WALL_OCTAVE_GAIN * fbm(q + vec2<f32>(7.0, 53.0), 0.35, 1, w).x + 0.5;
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
// carry one (their hash), and none runs where nothing is damp. A streak is a thin line, so most
// pixels lie on none: the gates, which cost noise, are looked at only where one passes.
fn rust_streaks(q: vec2<f32>, w: f32) -> f32 {
    let column = floor(q.x / STREAK_COLUMN);
    let column_x = (column + 0.5) * STREAK_COLUMN;
    let seam_y = ceil(q.y / PANEL.y) * PANEL.y;
    var from_seam = streak_below(q, seam_y, w);
    if from_seam > 0.0 {
        // The hash says whether the column carries a streak at all; the noise is for the ones that do.
        let carries = step(0.6, hash2(vec2<f32>(column, seam_y) + 11.0).x);
        var damp_gate = 0.0;
        if carries > 0.0 {
            damp_gate = smoothstep(0.6, 0.75, dampness(vec2<f32>(column_x, seam_y), seam_y, 1, 1.0, w));
        }
        from_seam *= carries * damp_gate;
    }
    // A row of possible chips every 0.45 m up the wall. The gate below needs a chance above 0.35,
    // which the kick zone's 0.5 reaches (with the damp and the scatter) in the row at 0.45 m. From
    // 0.9 m up the fray is at most 0.4 and the chance reaches 0.35 only where the one-octave noise
    // is 3.8 sigma out (scatter >= 1.25, noise >= 0.67; a 4 million point count found 2 in 100,000),
    // and the gate is then at most 0.23: the rows above 0.6 m run nothing and lose about a quarter
    // of one faint streak over the hall's roughly 44,000 origins up there.
    let chip_y = (floor(q.y / 0.45) + 1.0) * 0.45;
    var from_chip = 0.0;
    if chip_y < CHIP_STREAK_TOP {
        from_chip = streak_below(q, chip_y, w);
    }
    if from_chip > 0.0 {
        let carries = step(0.7, hash2(vec2<f32>(column, chip_y) + 23.0).y);
        var chip_gate = 0.0;
        if carries > 0.0 {
            let origin = vec2<f32>(column_x, chip_y);
            let origin_damp = dampness(origin, chip_y, 1, 1.0, w);
            let damp_gate = smoothstep(0.5, 0.7, origin_damp);
            if damp_gate > 0.0 {
                chip_gate = smoothstep(0.35, 0.5, chip_chance(origin, chip_y, 1.0, 0.0, origin_damp, w)) * damp_gate;
            }
        }
        from_chip *= chip_gate;
    }
    return max(from_seam, from_chip);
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

// What the screen's derivatives say about a fragment. All of them are taken at the top of the
// fragment, in uniform control flow, so the layers may run in a branch (a derivative there is
// invalid): `world_*` are the world position's, `lit_*` the lit normal's, and the shell's own UV
// (where the grime mask lies) comes with its pair.
struct Screen {
    world_dx: vec3<f32>,
    world_dy: vec3<f32>,
    lit_dx: vec3<f32>,
    lit_dy: vec3<f32>,
    grime_uv: vec2<f32>,
    grime_dx: vec2<f32>,
    grime_dy: vec2<f32>,
}

// The coordinate the wall runs along: x on the walls that face along z, else z.
fn wall_along(local: vec3<f32>, normal: vec3<f32>) -> f32 {
    return select(local.x, local.z, abs(normal.x) > abs(normal.z));
}

// The kick band at the walls' foot: x its cover and y its stripes. They take derivatives, so
// this runs for every fragment, in uniform control flow, like `floor_paint`.
@if(SURFACE_PROCEDURAL)
fn wall_kick(local: vec3<f32>, normal: vec3<f32>) -> vec2<f32> {
    return vec2<f32>(
        band(local.y - 0.5 * KICK_BAND, 0.5 * KICK_BAND),
        stripes((wall_along(local, normal) + local.y) / 0.5),
    );
}

// The painted walls, the scan's lumps traded for the paint set and the live layers. It takes no
// derivative (`screen` and `kick` come from the top of the fragment), so it may run in a branch.
@if(SURFACE_PROCEDURAL)
fn wall_surface(
    local: vec3<f32>, normal: vec3<f32>, lit_normal: vec3<f32>, screen: Screen, kick: vec2<f32>,
) -> Wall {
    let along_z = abs(normal.x) > abs(normal.z);
    let along = select(local.x, local.z, along_z);
    let q = vec2<f32>(along, local.y);
    // The wall's own (along, up) derivatives, and its footprint.
    let q_dx = vec2<f32>(select(screen.world_dx.x, screen.world_dx.z, along_z), screen.world_dx.y);
    let q_dy = vec2<f32>(select(screen.world_dy.x, screen.world_dy.z, along_z), screen.world_dy.y);
    let w = max(length(screen.world_dx), length(screen.world_dy));
    // Image rows run down, so the map's up is the wall's up.
    let uv = vec2<f32>(along, -local.y) / PAINT_TILE;
    let uv_dx = vec2<f32>(q_dx.x, -q_dx.y) / PAINT_TILE;
    let uv_dy = vec2<f32>(q_dy.x, -q_dy.y) / PAINT_TILE;
    let paint = textureSampleGrad(paint_albedo, paint_sampler, uv, uv_dx, uv_dy).rgb;
    let micro_tap = textureSampleGrad(paint_normal, paint_sampler, uv, uv_dx, uv_dy).xyz * 2.0 - 1.0;
    let micro = micro_tap.xy;
    let maps = textureSampleGrad(paint_surface, paint_sampler, uv, uv_dx, uv_dy);
    // The chip field one pixel along x and along y: its turn over the pixel. Only a pixel the coarse
    // chips still resolve (`grain`) uses it: past that the chips are the share chipped, `chance`.
    let field = maps.a;
    let grain = shows(CHIP_GRAIN, w);
    var field_turn = vec2<f32>(0.0);
    if grain > 0.0 {
        let field_x = textureSampleGrad(paint_surface, paint_sampler, uv + uv_dx, uv_dx, uv_dy).a;
        let field_y = textureSampleGrad(paint_surface, paint_sampler, uv + uv_dy, uv_dx, uv_dy).a;
        field_turn = vec2<f32>(field_x - field, field_y - field);
    }
    let field_step = max(abs(field_turn.x) + abs(field_turn.y), CHIP_EDGE_MIN);

    // The scan's own tone survives only as a slow grime, plus or minus GRIME_RANGE; the foot of
    // the wall is darker still.
    let mask = textureSampleGrad(shell_grime, grime_sampler, screen.grime_uv, screen.grime_dx, screen.grime_dy).r;
    let toward_floor = 1.0 - 0.45 * (1.0 - smoothstep(0.2, 1.4, local.y));
    let grime = (1.0 + GRIME_RANGE * (2.0 * mask - 1.0)) * toward_floor;

    // Panel seams: filtered lines with a slight groove, on a grid of PANEL meters.
    let to_seam = (fract(q / PANEL + 0.5) - 0.5) * PANEL;
    let seam_gap = min(abs(to_seam.x), abs(to_seam.y));
    let seam = max(line_cover(to_seam.x, SEAM_HALF, w), line_cover(to_seam.y, SEAM_HALF, w));
    let seam_x = groove(to_seam.x, SEAM_HALF, SEAM_DEPTH, w);
    let seam_y = groove(to_seam.y, SEAM_HALF, SEAM_DEPTH, w);

    // Where the paint has failed: a chip is wherever the chance is above the baked field, so its
    // edge is as sharp as the map. Up to a 12 mm pixel (`CHIP_GRAIN`) it is the threshold; past that
    // it is the share chipped (the mip-blurred field under-counts the fine chips of 6 to 25 mm).
    let door = (1.0 - smoothstep(0.0, 1.5, abs(abs(local.x) - DOOR_HALF_WIDTH)))
        * smoothstep(12.0, 14.0, local.z);
    let damp = dampness(q, local.y, 1, WALL_OCTAVE_GAIN, w);
    let chance = chip_chance(q, local.y, seam_gap, door, damp, w);
    let excess = chance - field;
    let lost = mix(chance, smoothstep(-field_step, field_step, excess), grain);
    let bare = mix(
        saturate(chance - PRIMER_RING),
        smoothstep(PRIMER_RING - field_step, PRIMER_RING + field_step, excess),
        grain,
    );
    // The edge of the paint's layer: where `lost` turns, the field turns it (the chance varies
    // slowly beside it), by the smoothstep's slope.
    let across_edge = saturate(0.5 * excess / field_step + 0.5);
    let edge_slope = -grain * 3.0 * across_edge * (1.0 - across_edge) / field_step;
    let edge = surface_gradient(
        screen.world_dx, screen.world_dy, normal, edge_slope * field_turn.x, edge_slope * field_turn.y,
    );

    // Colour: the paint, grimed, streaked by rust below damp chips and seams, over the kick band;
    // then the chips: a primer ring (oxide or grey, by place), bare steel, and rust in the large
    // chips of the damp.
    var color = paint * grime;
    // A streak is a line a few millimeters wide: it is drawn only where a pixel is under 4 mm,
    // faded in from 3 mm so no edge shows on a receding wall. `w` is the world footprint, so the
    // gate holds in the unfiltered build too (the shimmer control draws no streaks either).
    let streak_show = 1.0 - smoothstep(STREAK_FADE_FROM, STREAK_FADE_TO, w);
    var streaks = 0.0;
    if streak_show > 0.0 { streaks = streak_show * rust_streaks(q, w); }
    color = mix(color, color * STREAK_TINT, 0.7 * streaks);
    color = mix(color, mix(HAZARD_BLACK, SAFETY_YELLOW * 0.8, kick.y), kick.x);
    color *= 1.0 - 0.5 * seam;
    let rust = bare * damp * smoothstep(0.25, 0.5, chance);
    let primer = mix(PRIMER_GREY, PRIMER_OXIDE, step(0.5, hash2(floor(q / 0.6)).x));
    color = mix(color, primer, lost);
    color = mix(color, mix(WALL_BARE_STEEL, RUST, rust), bare);
    var roughness = mix(maps.g, 0.7, lost);
    roughness = mix(roughness, mix(0.35, 0.85, rust), bare);
    let metallic = bare * (1.0 - rust) * 0.9;

    // The lit normal: the scan's, the paint's grain, the seam grooves and the paint's edge.
    let across = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), along_z);
    let tangent = normalize(across - normal * dot(across, normal));
    let up_raw = vec3<f32>(0.0, 1.0, 0.0) - normal * normal.y;
    let up = up_raw * inverseSqrt(max(dot(up_raw, up_raw), 1.0e-4));
    var n = lit_normal + tangent * (micro.x - seam_x.y) + up * (micro.y - seam_y.y);
    n = normalize(n + PAINT_THICKNESS * edge);
    // How the normal turns over a pixel: the scan's, and the seam grooves' slopes a pixel along
    // (the paint's grain is mip-filtered, and the edge's step is a fraction of a millimeter).
    // A groove has no slope beyond its width, so away from a seam these are zero and not called.
    let seam_wide = max(SEAM_HALF, w);
    var seam_dx = vec2<f32>(0.0);
    var seam_dy = vec2<f32>(0.0);
    if abs(to_seam.x) < seam_wide + max(abs(q_dx.x), abs(q_dy.x)) {
        seam_dx.x = groove(to_seam.x + q_dx.x, SEAM_HALF, SEAM_DEPTH, w).y - seam_x.y;
        seam_dy.x = groove(to_seam.x + q_dy.x, SEAM_HALF, SEAM_DEPTH, w).y - seam_x.y;
    }
    if abs(to_seam.y) < seam_wide + max(abs(q_dx.y), abs(q_dy.y)) {
        seam_dx.y = groove(to_seam.y + q_dx.y, SEAM_HALF, SEAM_DEPTH, w).y - seam_y.y;
        seam_dy.y = groove(to_seam.y + q_dy.y, SEAM_HALF, SEAM_DEPTH, w).y - seam_y.y;
    }
    let n_dx = screen.lit_dx - tangent * seam_dx.x - up * seam_dx.y;
    let n_dy = screen.lit_dy - tangent * seam_dy.x - up * seam_dy.y;
    // The paint's micro-normal, which the lit normal takes in full and is metallic where chipped
    // (spec 4's Toksvig): the tap's length is what filtering left of it, `(1 - l) / l`.
    let micro_length = clamp(length(micro_tap), 0.5, 1.0);
    roughness = specular_aa(roughen(roughness, (1.0 - micro_length) / micro_length), n_dx, n_dy);

    // Rain darkens the paint and glosses it on the shell's outer faces only: the hall is dry.
    let outer = smoothstep(0.1, 0.5, dot(normal.xz, local.xz) / max(length(local.xz), 1.0));
    // Dry weather, or the inside of the hall: nothing to wet (`wet_surface` would change nothing but
    // float rounding).
    var wetted = Wetted(color, roughness, n);
    if surface_weather.x * outer > 0.0 {
        wetted = wet_surface(color, roughness, n, PAINT_POROSITY, surface_weather.x * outer, 0.0);
    }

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

// The wall's normal and occlusion in a classic shell: the scan's own.
fn with_wall_detail(lit_normal: vec3<f32>, wall: Wall, on_wall: f32) -> vec3<f32> {
    return lit_normal;
}

fn wall_occlusion(wall: Wall, on_wall: f32) -> f32 {
    return 1.0;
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
    let cell = floor(p / APRON_OIL_CELL);
    let a = hash2(cell + 3.0);
    let b = hash2(cell + 41.0);
    let cluster = smoothstep(0.0, 0.2, fbm(p + 5.0, 4.0, 2, w).x);
    if a.x > APRON_OIL_SHARE * zone * cluster {
        return 0.0;
    }
    // Inside its cell, so the neighbours need not be looked at.
    let centre = (cell + 0.3 + 0.4 * vec2<f32>(a.y, b.x)) * APRON_OIL_CELL;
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
    var broken = 0.0;
    if maps.a > 0.0 {
        broken = smoothstep(CRACK_GATE.x, CRACK_GATE.y, fbm(p + 23.0, 3.0, 3, w).x);
    }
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
    // The tyres' band is TRACK_HALF_GAUGE either side of the bay's middle, 0.45 m wide and wandering
    // by at most 0.3 times the noise: beyond 0.9 m from a track it is 0 and its noises are not read.
    var tyres = 0.0;
    if abs(abs(p.x - bay_pose.x) - TRACK_HALF_GAUGE) < 0.9 {
        tyres = apron_tracks(p, fbm(p + 5.0, 2.2, 3, w).x) * saturate(0.6 + 3.0 * fbm(p, 0.4, 3, w).x);
    }
    // Dirt along the front wall's foot, off the door.
    let foot = (1.0 - smoothstep(0.0, 0.9, p.y - APRON_Z))
        * smoothstep(DOOR_HALF_WIDTH - 0.3, DOOR_HALF_WIDTH + 0.3, abs(p.x));
    var dirt = 0.0;
    if foot > 0.0 {
        dirt = saturate(foot * (0.6 + 1.6 * fbm(p + 13.0, 0.8, 3, w).x));
    }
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

// The floor of the hall and the yard: the steel plates, and the concrete apron laid over them
// past the door. `world` is the fragment's world xz, `screen` its derivatives and `paint` the
// floor's antialiased marks, both from the top of the fragment. Only the layers a pixel shows
// run: the plates stay out where the apron covers them whole, and the apron out of the hall.
@if(SURFACE_PROCEDURAL)
fn deck_surface(p: vec2<f32>, world: vec2<f32>, screen: Screen, paint: FloorPaint) -> FloorSurface {
    let p_dx = screen.world_dx.xz;
    let p_dy = screen.world_dy.xz;
    let footprint = max(length(p_dx), length(p_dy));
    let weight = saturate((p.y - APRON_Z) / max(footprint, 0.002) + 0.5);
    if weight >= 1.0 {
        return apron_concrete(p, world, footprint, p_dx, p_dy);
    }
    let plates = floor_surface(p, p_dx, p_dy, paint);
    if weight <= 0.0 {
        return plates;
    }
    let apron = apron_concrete(p, world, footprint, p_dx, p_dy);
    var floor_out: FloorSurface;
    floor_out.color = mix(plates.color, apron.color, weight);
    floor_out.roughness = mix(plates.roughness, apron.roughness, weight);
    floor_out.metallic = mix(plates.metallic, apron.metallic, weight);
    floor_out.normal = normalize(mix(plates.normal, apron.normal, weight));
    floor_out.occlusion = mix(plates.occlusion, apron.occlusion, weight);
    return floor_out;
}

// The classic floor is the plates alone: `deck` as it is.
@else
fn apron_over(
    deck: FloorSurface, p: vec2<f32>, world: vec2<f32>, w: f32, dx: vec2<f32>, dy: vec2<f32>,
) -> FloorSurface {
    return deck;
}

// The fragment of a procedural shell. A pixel runs one layer: the weights of the floor and the
// wall come first, from the geometry, and `wall_surface` and `deck_surface` run only where theirs
// is above zero (they are exclusive: the floor faces up, the wall stands). Every derivative is
// taken before them, in uniform control flow, as the layers take none themselves.
@if(SURFACE_PROCEDURAL)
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

    let local = in.world_position.xyz - hall_floor.xyz;
    let p = local.xz;
    let normal = normalize(in.world_normal);
    let on_floor = smoothstep(0.8, 0.9, normal.y) * (1.0 - smoothstep(0.15, 0.3, local.y));
    let on_wall = 1.0 - smoothstep(0.35, 0.55, abs(normal.y));

    // For every fragment, in uniform control flow: the derivatives, and the marks that take them.
    let grime_uv = shell_uv(in);
    var screen: Screen;
    screen.world_dx = dpdx(in.world_position.xyz);
    screen.world_dy = dpdy(in.world_position.xyz);
    screen.lit_dx = dpdx(pbr_input.N);
    screen.lit_dy = dpdy(pbr_input.N);
    screen.grime_uv = grime_uv;
    screen.grime_dx = dpdx(grime_uv);
    screen.grime_dy = dpdy(grime_uv);
    let paint = floor_paint(p);
    let kick = wall_kick(local, normal);

    var color = pbr_input.material.base_color.rgb;
    var roughness = pbr_input.material.perceptual_roughness;
    var metallic = pbr_input.material.metallic;

    // Walls: the scan's panels and grime repainted in steel grey, darker
    // toward the floor, with a hazard band along their foot.
    if on_wall > 0.0 {
        let wall = wall_surface(local, normal, pbr_input.N, screen, kick);
        color = mix(color, wall.color, on_wall);
        roughness = mix(roughness, wall.roughness, on_wall);
        metallic = mix(metallic, wall.metallic, on_wall);
        pbr_input.N = normalize(mix(pbr_input.N, wall.normal, on_wall));
        pbr_input.diffuse_occlusion *= mix(1.0, wall.occlusion, on_wall);
    }

    // Floor: steel plates with their paint, and past the door the apron's concrete.
    if on_floor > 0.0 {
        let deck = deck_surface(p, in.world_position.xz, screen, paint);
        color = mix(color, deck.color, on_floor);
        roughness = mix(roughness, deck.roughness, on_floor);
        metallic = mix(metallic, deck.metallic, on_floor);
        pbr_input.N = normalize(mix(pbr_input.N, deck.normal, on_floor));
        pbr_input.diffuse_occlusion *= mix(1.0, deck.occlusion, on_floor);
    }

    pbr_input.material.base_color = vec4<f32>(color, pbr_input.material.base_color.a);
    pbr_input.material.perceptual_roughness = roughness;
    pbr_input.material.metallic = metallic;

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr_input);
} @else {
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
// A classic shell's fragment: every surface is cheap, and the golden trace
// (`tests/fixtures/surface_shader_trace.csv`) pins its text, so it stays as it was.
@else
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
    let wall = wall_surface(in, local, normal, pbr_input.N, base);

    // Floor: steel plates with their paint, laid out by `floor_surface`. After
    // the walls' derivatives: the floor's live layers loop and branch.
    let p_dx = dpdx(p);
    let p_dy = dpdy(p);
    let footprint = max(length(p_dx), length(p_dy));
    let plates = floor_surface(p);
    // Past the door the plates give way to the apron's concrete (a procedural detail only).
    let deck = apron_over(plates, p, in.world_position.xz, footprint, p_dx, p_dy);

    let color = mix(mix(base, wall.color, on_wall), deck.color, on_floor);
    pbr_input.material.base_color = vec4<f32>(color, pbr_input.material.base_color.a);
    pbr_input.material.perceptual_roughness = mix(
        mix(pbr_input.material.perceptual_roughness, wall.roughness, on_wall),
        deck.roughness,
        on_floor,
    );
    pbr_input.material.metallic = mix(
        mix(pbr_input.material.metallic, wall.metallic, on_wall),
        deck.metallic,
        on_floor,
    );
    let wall_normal = with_wall_detail(pbr_input.N, wall, on_wall);
    pbr_input.N = normalize(mix(wall_normal, deck.normal, on_floor));
    pbr_input.diffuse_occlusion *= mix(1.0, deck.occlusion, on_floor) * wall_occlusion(wall, on_wall);

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr_input);
} @else {
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
