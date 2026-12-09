import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};
@if(DISTANCE_FOG) import bevy_pbr::render::pbr_functions::apply_fog;
@if(DISTANCE_FOG) import bevy_pbr::render::mesh_view_bindings::{fog, view};
// The deferred prepass binds the globals elsewhere, so only the forward pass reads them.
@if(!PREPASS_PIPELINE) import bevy_pbr::render::mesh_view_bindings::globals;
import package::shaders::surface::filter::roughen;
import package::shaders::surface::layers::{map_mean, stochastic, stochastic_turned};
import package::shaders::surface::noise::patch_hash;
import package::shaders::surface::wet::{
    Wetted, hollow_at, puddle_cover, puddle_rim, ripples, wet_surface,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var grass_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var ground_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var grass_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var grass_surface: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var earth_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var earth_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var earth_surface: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var road_surface: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var<uniform> road_bounds: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(109) var<uniform> fog_settings: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var asphalt_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(111) var asphalt_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(112) var asphalt_surface: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(113) var asphalt_crack: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(114) var rock_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(115) var rock_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(116) var rock_surface: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(117) var old_road_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(118) var old_road_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(119) var old_road_height: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(120) var road_legs: texture_2d<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(121) var leg_table: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(122) var<uniform> old_road_band: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(123) var influence: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(124) var<uniform> influence_grid: vec4<f32>;
// x: how wet the ground is, y: how full its hollows are, z: 1 while it rains.
@group(constants::MATERIAL_BIND_GROUP) @binding(125) var<uniform> surface_weather: vec4<f32>;
// The balds' mud set (procedural surfaces only; classic binds the default image and never reads it).
@group(constants::MATERIAL_BIND_GROUP) @binding(126) var mud_albedo_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(127) var mud_normal_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(128) var mud_surface_map: texture_2d<f32>;

const TAU: f32 = 6.2831855;

// The old asphalt (tools/prepare_asphalt_textures.py): a tiling grain set with crack decals
// scattered over it, one decal at most per cell. The maps' mip chains are the distance
// versions, so only the cracks and the relief are faded out by hand.
// Metres one repeat of the grain maps covers: the photo's 1.2 m, or the baked set's 2 m
// (src/surface/bake/sets.rs ASPHALT, 1 mm a texel).
@if(SURFACE_PROCEDURAL)
const ASPHALT_TILE: f32 = 2.0;
@else
const ASPHALT_TILE: f32 = 1.2;
// Metres per side of the cells that each may hold one crack decal, the share of cells that do,
// the decal's largest side and how far its centre may stray from its cell's. A decal turned any
// way must stay inside its cell (a test checks it), or the neighbouring cell would cut it off.
const CRACK_CELL: f32 = 8.0;
const CRACK_SHARE: f32 = 0.5;
const CRACK_SIZE: f32 = 4.0;
const CRACK_JITTER: f32 = 2.0;
// The smallest decal, as a share of CRACK_SIZE, and the factor a crack darkens the grain by.
const CRACK_SMALLEST: f32 = 0.6;
const CRACK_DARKEST: f32 = 0.2;
// Metres the grain's lows lie under its tops (the baked set's relief is 6.8 mm), and a crack's
// bottom under the grain.
@if(SURFACE_PROCEDURAL)
const GRAIN_DEPTH: f32 = 0.0068;
@else
const GRAIN_DEPTH: f32 = 0.01;
const CRACK_DEPTH: f32 = 0.03;
// The relief march's steps, and the ground's pixel size (m per pixel) under which it runs.
const RELIEF_STEPS: i32 = 12;
const RELIEF_NEAR: f32 = 0.02;

// The Zone's old road (tools/bake_road_kit.py): the retired road kit baked into a strip that is
// laid along every asphalt leg (roads.rs `leg_frame`), growing in from `old_road_band.x` inside
// the Perimeter until it is whole at `.y`; `.z` is the strip's period along the road, `.w` its
// width. Metres its relief spans in the parallax: the bake's own 1.16 m (heaved slabs, pothole
// floors) would sink the road out of the ground it is painted on, so the parallax keeps a tenth.
const OLD_ROAD_RELIEF: f32 = 0.12;
// The ground's pixel size (m per pixel) under which the parallax runs, and under which the photo
// grain starts to show in the kit, once the kit's own 16 mm texels are magnified.
const OLD_ROAD_NEAR: f32 = 0.05;
const OLD_ROAD_TEXEL: f32 = 0.016;
// How much nearer one leg must be than its bend's other leg to be laid alone; inside that the
// two frames blend, so the kit does not break along the bend's bisector.
const OLD_ROAD_BEND: f32 = 1.5;
// Metres per cell of the noise that decides which patches break up first.
const OLD_ROAD_PATCH: f32 = 3.0;

// Steep ground (cut banks, fill faces, pit walls) is dressed in rock
// (tools/prepare_rock_textures.py). Metres one repeat of the rock maps covers.
const ROCK_TILE: f32 = 3.5;
// The slope, as 1 - y of the smooth vertex normal, at which the rock starts to
// show (46 degrees) and where it covers the ground (55 degrees). The cut banks
// lean past 55 degrees to their rims. A facet's own slope would be sharper but
// flips triangle by triangle on rough hillsides, a checkerboard of rock.
const ROCK_FROM: f32 = 0.3;
const ROCK_FULL: f32 = 0.42;

// The open ground's grass and earth maps. Metres one repeat of each covers, how far (m) the
// patch noise bends each one's coordinates so the repeats do not line up, and how far (m) the
// relief slide moves a pixel at the map's top (see `fragment`). Classic: today's 128 px
// swatches. Procedural: the baked `grass` and `soil` sets (src/surface/bake/sets.rs), 3 m
// tiles at 1.5 mm a texel, whose own pebbles and blades are real size, so they have no
// relief slide at all (a slide read from a 1.5 mm height field changes from pixel to pixel
// and the implicit derivatives of the sample that follows drop mips along the view: a
// camera-anchored smear). The warp is a value noise over 4 m cells, whose steepest slope is
// 0.375 m per metre, so a warp of k m stretches the maps at most 1 / (1 - 0.375 k) and folds
// them from k = 2.67: the procedural warps stay at 1.3 m (stretch under 2x), whatever the tile.
struct GroundScale {
    grass_tile: f32,
    earth_tile: f32,
    grass_warp: f32,
    earth_warp: f32,
    relief: f32,
}

@if(SURFACE_PROCEDURAL)
fn ground_scale() -> GroundScale {
    return GroundScale(3.0, 3.0, 1.3, 1.3, 0.0);
}
@else
fn ground_scale() -> GroundScale {
    return GroundScale(2.3, 1.8, 1.9, 1.7, 0.07);
}

fn patch_noise(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    let t = fract(p);
    let w = t * t * (3.0 - 2.0 * t);
    return mix(
        mix(patch_hash(cell), patch_hash(cell + vec2<f32>(1.0, 0.0)), w.x),
        mix(patch_hash(cell + vec2<f32>(0.0, 1.0)), patch_hash(cell + 1.0), w.x),
        w.y,
    );
}

fn rotation(angle: f32) -> mat2x2<f32> {
    let c = cos(angle);
    let s = sin(angle);
    return mat2x2<f32>(vec2<f32>(c, s), vec2<f32>(-s, c));
}

struct Crack {
    centre: vec2<f32>,
    turn: mat2x2<f32>,
    // The decal's side in metres.
    size: f32,
    // How much of the decal shows: zero in a cell without one.
    weight: f32,
}

// The crack decal of the cell around `xz`: shifted off the cell's centre, turned and scaled at
// random, never larger than `CRACK_SIZE`, which stays inside the cell so that no neighbour cuts
// it off.
fn crack_of(xz: vec2<f32>, fade: f32) -> Crack {
    let cell = floor(xz / CRACK_CELL);
    let offset = vec2<f32>(
        patch_hash(cell + vec2<f32>(17.0, 5.0)), patch_hash(cell + vec2<f32>(3.0, 29.0)),
    ) - 0.5;
    var crack: Crack;
    crack.centre = (cell + 0.5) * CRACK_CELL + offset * CRACK_JITTER;
    crack.turn = rotation(patch_hash(cell + vec2<f32>(53.0, 11.0)) * TAU);
    crack.size = CRACK_SIZE * mix(CRACK_SMALLEST, 1.0, patch_hash(cell + vec2<f32>(23.0, 41.0)));
    crack.weight = select(0.0, fade, patch_hash(cell) < CRACK_SHARE);
    return crack;
}

// The decal at a world point: tangent normal xy, depth and mask, the last two weighted by how
// much of the crack shows. The gradients follow the decal's turn, so they never jump at cell borders.
fn crack_at(crack: Crack, xz: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> vec4<f32> {
    if crack.weight <= 0.0 {
        return vec4<f32>(0.0);
    }
    let uv = crack.turn * (xz - crack.centre) / crack.size + 0.5;
    let texel = textureSampleGrad(
        asphalt_crack, ground_sampler, uv,
        crack.turn * dx / crack.size, crack.turn * dy / crack.size,
    );
    let inside = all(uv > vec2<f32>(0.0)) && all(uv < vec2<f32>(1.0));
    return texel * vec4<f32>(1.0, 1.0, vec2<f32>(select(0.0, crack.weight, inside)));
}

// World xz tilt of a tangent normal. The maps' y runs up the texture, against the rows, and
// the rows run along +z, so the tilt's z is the map's y flipped.
fn asphalt_tilt(xy: vec2<f32>) -> vec2<f32> {
    let z = sqrt(max(1.0 - dot(xy, xy), 0.0));
    return vec2<f32>(xy.x, -xy.y) / max(z, 0.3);
}

// How far the grain's surface lies under its top at a world point.
fn grain_depth(xz: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, height_mean: f32) -> f32 {
    let height = stochastic(
        asphalt_surface, ground_sampler, xz / ASPHALT_TILE, dx / ASPHALT_TILE, dy / ASPHALT_TILE,
        vec4<f32>(height_mean),
    ).b;
    return (1.0 - clamp(height, 0.0, 1.0)) * GRAIN_DEPTH;
}

// How much wider than the pixel the single step reads the grain's height. The step shifts the
// lookup by up to GRAIN_DEPTH / 0.32 (the along vector's grazing limit): the procedural grain
// has 1 mm texels, so a pixel narrower than the shift would read a different pebble per pixel
// and scramble the aggregate. The height is read at a mip whose texel is at least the shift.
@if(SURFACE_PROCEDURAL)
fn single_step_footprint(pixel_size: f32) -> f32 {
    return max(1.0, GRAIN_DEPTH / 0.32 / pixel_size);
}
@else
fn single_step_footprint(pixel_size: f32) -> f32 {
    return 1.0;
}

// Where the view ray meets the asphalt, as how deep it has gone: a march through the grain and
// crack depths near the camera, a single step on the grain's own height farther out.
fn asphalt_hit(
    crack: Crack, xz: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, along: vec2<f32>, pixel_size: f32,
    height_mean: f32,
) -> f32 {
    if pixel_size >= RELIEF_NEAR {
        let wide = single_step_footprint(pixel_size);
        return grain_depth(xz, dx * wide, dy * wide, height_mean);
    }
    // The crack's depth fades out so that the march and the single step meet.
    let relief = 1.0 - smoothstep(0.5 * RELIEF_NEAR, RELIEF_NEAR, pixel_size);
    let deepest = GRAIN_DEPTH + CRACK_DEPTH * relief;
    var above = -grain_depth(xz, dx, dy, height_mean) - crack_at(crack, xz, dx, dy).b * CRACK_DEPTH * relief;
    var ray_above = 0.0;
    var hit = deepest;
    for (var i = 1; i <= RELIEF_STEPS; i++) {
        let ray = deepest * f32(i) / f32(RELIEF_STEPS);
        let at = xz + along * ray;
        let gap = ray - grain_depth(at, dx, dy, height_mean)
            - crack_at(crack, at, dx, dy).b * CRACK_DEPTH * relief;
        if gap >= 0.0 {
            hit = mix(ray_above, ray, above / (above - gap));
            break;
        }
        above = gap;
        ray_above = ray;
    }
    return hit;
}

struct OldAsphalt {
    albedo: vec3<f32>,
    tilt: vec2<f32>,
    roughness: f32,
    occlusion: f32,
    // What the rain finds here (procedural surfaces; classic leaves both 0): the share of the
    // pixel in a crack decal, and the polished tops of the aggregate.
    crack: f32,
    polish: f32,
}

// The grain set's roughness: today's photo maps hold it between 0.34 and 0.98, the baked set
// holds the roughness itself, and its normals' lost length (`normal`, decoded) widens the
// highlight (Toksvig) so the aggregate does not sparkle at a distance. The length is read from
// one plain tap of the normal map at `uv`: the blended normal's length is the blend's loss (the
// energy rescale), which follows the position in the lattice and not the mip.
@if(SURFACE_PROCEDURAL)
fn asphalt_roughness(stored: f32, uv: vec2<f32>, grad_x: vec2<f32>, grad_y: vec2<f32>) -> f32 {
    let plain = textureSampleGrad(asphalt_normal, ground_sampler, uv, grad_x, grad_y).xyz * 2.0 - 1.0;
    return roughen(stored, 0.5 * saturate(1.0 - length(plain)));
}
@else
fn asphalt_roughness(stored: f32, uv: vec2<f32>, grad_x: vec2<f32>, grad_y: vec2<f32>) -> f32 {
    return mix(0.34, 0.98, stored);
}

// The share of the pixel that is polished aggregate top: the baked set's own channel.
@if(SURFACE_PROCEDURAL)
fn asphalt_polish(surface: vec4<f32>) -> f32 {
    return saturate(surface.a);
}
@else
fn asphalt_polish(surface: vec4<f32>) -> f32 {
    return 0.0;
}

// The old asphalt where the mask holds `old` of it. `along` is how far the view ray shifts over
// the ground per metre of depth; `dx` and `dy` are the ground's screen derivatives.
fn old_asphalt(
    xz: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, along: vec2<f32>, old: f32, pixel_size: f32,
) -> OldAsphalt {
    // Cracks keep to the broken middle of the road and fade out with distance.
    let fade = smoothstep(0.6, 1.0, old) * (1.0 - smoothstep(0.08, 0.25, pixel_size));
    let crack = crack_of(xz, fade);
    let surface_mean = map_mean(asphalt_surface, ground_sampler);
    let at = xz + along * asphalt_hit(crack, xz, dx, dy, along, pixel_size, surface_mean.b);
    let uv = at / ASPHALT_TILE;
    let grad_x = dx / ASPHALT_TILE;
    let grad_y = dy / ASPHALT_TILE;
    let albedo_mean = map_mean(asphalt_albedo, ground_sampler);
    let albedo = max(
        stochastic(asphalt_albedo, ground_sampler, uv, grad_x, grad_y, albedo_mean).rgb, vec3<f32>(0.0),
    );
    let normal_mean = map_mean(asphalt_normal, ground_sampler);
    let normal = stochastic(asphalt_normal, ground_sampler, uv, grad_x, grad_y, normal_mean);
    let surface = stochastic(asphalt_surface, ground_sampler, uv, grad_x, grad_y, surface_mean);
    let notch = crack_at(crack, at, dx, dy);
    // The decal's tilt is in its own turned frame; turn it back into the world's.
    let notch_tilt = transpose(crack.turn) * asphalt_tilt(notch.xy * 2.0 - 1.0);
    var asphalt: OldAsphalt;
    asphalt.albedo = albedo * mix(1.0, CRACK_DARKEST, notch.a);
    asphalt.tilt = mix(asphalt_tilt(normal.xy * 2.0 - 1.0), notch_tilt, notch.a);
    asphalt.roughness = asphalt_roughness(surface.g, uv, grad_x, grad_y);
    asphalt.occlusion = clamp(surface.r, 0.0, 1.0) * mix(1.0, 0.5, notch.a);
    asphalt.crack = notch.a;
    asphalt.polish = asphalt_polish(surface);
    return asphalt;
}

// How far the Zone's old road has taken over at a world point: 0 outside the band, 1 past it.
fn old_road_wear(xz: vec2<f32>) -> f32 {
    return 1.0 - smoothstep(old_road_band.y, old_road_band.x, xz.x);
}

struct RoadLeg {
    start: vec2<f32>,
    along: vec2<f32>,
    length: f32,
    // How far along its route the leg starts.
    route: f32,
}

// Row `id` - 1 of the leg table.
fn road_leg(id: u32) -> RoadLeg {
    let a = textureLoad(leg_table, vec2<i32>(0, i32(id) - 1), 0);
    let b = textureLoad(leg_table, vec2<i32>(1, i32(id) - 1), 0);
    return RoadLeg(a.xy, a.zw, b.x, b.y);
}

// Whether `next` carries on from `leg` along the same route (a new route starts at 0).
fn continues(leg: RoadLeg, next: RoadLeg) -> bool {
    return next.route > 0.0 && abs(leg.route + leg.length - next.route) < 0.01;
}

// The legs the kit is laid along at a world point: the mask texel's leg or the bend neighbour
// on whose side of the bend's bisector the point lies (`near`), the other one, and how much the
// other weighs: 0.5 on the bisector, 0 from OLD_ROAD_BEND either side of it. Distances to the
// legs would not do: past a bend's vertex both legs measure the same distance to it, so the whole
// outer wedge of the bend would blend.
struct LegPair {
    near: RoadLeg,
    other: RoadLeg,
    blend: f32,
    found: bool,
}

// How far `xz` lies on `next`'s side of the bisector between `leg` and `next`, the leg after it.
fn past_bend(leg: RoadLeg, next: RoadLeg, xz: vec2<f32>) -> f32 {
    let corner = leg.start + leg.along * leg.length;
    return dot(xz - corner, normalize(leg.along + next.along));
}

fn old_road_legs(xz: vec2<f32>) -> LegPair {
    var pair: LegPair;
    let size = textureDimensions(road_legs);
    let texel = vec2<i32>(floor((xz - road_bounds.xy) * road_bounds.zw * vec2<f32>(size)));
    if any(texel < vec2<i32>(0)) || any(texel >= vec2<i32>(size)) {
        return pair;
    }
    let id = textureLoad(road_legs, texel, 0).r;
    if id == 0u {
        return pair;
    }
    let leg = road_leg(id);
    pair.near = leg;
    pair.other = leg;
    pair.found = true;
    // Signed distance from the nearer bisector, negative on the neighbour's side.
    var side = 1.0e9;
    if id > 1u {
        let before = road_leg(id - 1u);
        if continues(before, leg) {
            side = past_bend(before, leg, xz);
            pair.other = before;
        }
    }
    if id < textureDimensions(leg_table).y {
        let after = road_leg(id + 1u);
        if continues(leg, after) {
            let after_side = -past_bend(leg, after, xz);
            if after_side < side {
                side = after_side;
                pair.other = after;
            }
        }
    }
    if side < 0.0 {
        pair.near = pair.other;
        pair.other = leg;
    }
    pair.blend = 0.5 * (1.0 - smoothstep(0.0, OLD_ROAD_BEND, abs(side)));
    return pair;
}

// The strip's texture coordinates at a world point of a leg, and their screen gradients. Across
// runs toward the kit's +x, the leg's direction turned clockwise.
struct StripUv {
    uv: vec2<f32>,
    dx: vec2<f32>,
    dy: vec2<f32>,
    across: vec2<f32>,
}

fn strip_uv(leg: RoadLeg, xz: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> StripUv {
    var strip: StripUv;
    strip.across = vec2<f32>(leg.along.y, -leg.along.x);
    let scale = old_road_band.wz;
    let offset = xz - leg.start;
    strip.uv = vec2<f32>(dot(offset, strip.across), leg.route + dot(offset, leg.along)) / scale
        + vec2<f32>(0.5, 0.0);
    strip.dx = vec2<f32>(dot(dx, strip.across), dot(dx, leg.along)) / scale;
    strip.dy = vec2<f32>(dot(dy, strip.across), dot(dy, leg.along)) / scale;
    return strip;
}

struct Kit {
    albedo: vec3<f32>,
    // 1 on the asphalt, 0 in potholes and the gaps between slabs.
    cover: f32,
    height: f32,
    tilt: vec2<f32>,
}

fn kit_at(leg: RoadLeg, xz: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> Kit {
    let strip = strip_uv(leg, xz, dx, dy);
    let colour = textureSampleGrad(old_road_albedo, ground_sampler, strip.uv, strip.dx, strip.dy);
    // The normal's xy lie in the road's frame (across, along); no y flip, unlike the photo maps.
    let xy = textureSampleGrad(old_road_normal, ground_sampler, strip.uv, strip.dx, strip.dy).xy * 2.0 - 1.0;
    let z = sqrt(max(1.0 - dot(xy, xy), 0.0));
    var kit: Kit;
    kit.albedo = colour.rgb;
    kit.cover = colour.a;
    kit.height = textureSampleGrad(old_road_height, ground_sampler, strip.uv, strip.dx, strip.dy).r;
    kit.tilt = (strip.across * xy.x + leg.along * xy.y) / max(z, 0.3);
    return kit;
}

// Where the view ray meets the kit's relief near the camera, in one parallax step: the ray goes
// as deep as the strip's height there says. A march like `asphalt_hit`'s would fetch the strip
// twelve times per road pixel out to a wider range than the grain's; the normal map carries the
// slab edges, so one fetch keeps the potholes' depth for little.
fn kit_hit(leg: RoadLeg, xz: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, along: vec2<f32>, pixel_size: f32) -> vec2<f32> {
    let relief = OLD_ROAD_RELIEF * (1.0 - smoothstep(0.5 * OLD_ROAD_NEAR, OLD_ROAD_NEAR, pixel_size));
    if relief <= 0.0 {
        return xz;
    }
    let strip = strip_uv(leg, xz, dx, dy);
    let height = textureSampleGrad(old_road_height, ground_sampler, strip.uv, strip.dx, strip.dy).r;
    return xz + along * (1.0 - height) * relief;
}

// Today's asphalt (`current`) giving way to the old road kit as `wear` grows: patches chosen by
// a noise below `wear` take the kit, its potholes and cracks first, whole slabs from mid-band on.
// The kit's gaps show `ground`, the bare ground under the road, shaded toward their floor. Close
// up, the photo grain of `current` modulates the kit, whose own texels are OLD_ROAD_TEXEL.
fn old_road(
    xz: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, along: vec2<f32>, pixel_size: f32, wear: f32,
    ground: vec3<f32>, current: OldAsphalt,
) -> OldAsphalt {
    let legs = old_road_legs(xz);
    if !legs.found {
        return current;
    }
    let at = kit_hit(legs.near, xz, dx, dy, along, pixel_size);
    var kit = kit_at(legs.near, at, dx, dy);
    if legs.blend > 0.0 {
        let other = kit_at(legs.other, at, dx, dy);
        kit.albedo = mix(kit.albedo, other.albedo, legs.blend);
        kit.cover = mix(kit.cover, other.cover, legs.blend);
        kit.height = mix(kit.height, other.height, legs.blend);
        kit.tilt = mix(kit.tilt, other.tilt, legs.blend);
    }
    let noise = patch_noise(xz / OLD_ROAD_PATCH) * 0.7 + patch_noise(xz / 0.9 + 11.0) * 0.3;
    let lows = 1.0 - smoothstep(0.3, 0.5, kit.height);
    let take = smoothstep(noise - 0.06, noise + 0.06, wear * 1.2 - 0.1)
        * mix(lows, 1.0, smoothstep(0.35, 0.75, wear));
    let detail = 1.0 - smoothstep(0.5 * OLD_ROAD_TEXEL, OLD_ROAD_TEXEL, pixel_size);
    let albedo_mean = map_mean(asphalt_albedo, ground_sampler);
    let grain = mix(
        vec3<f32>(1.0), current.albedo / max(albedo_mean.rgb, vec3<f32>(1.0e-3)), detail,
    );
    let pit = ground * mix(0.45, 0.8, kit.height);
    var road: OldAsphalt;
    road.albedo = mix(pit, kit.albedo * grain, kit.cover);
    road.tilt = kit.tilt + current.tilt * 0.5 * kit.cover * detail;
    road.roughness = mix(0.95, current.roughness, kit.cover);
    road.occlusion = current.occlusion * mix(0.5, 1.0, kit.height);
    var out: OldAsphalt;
    out.albedo = mix(current.albedo, road.albedo, take);
    out.tilt = mix(current.tilt, road.tilt, take);
    out.roughness = mix(current.roughness, road.roughness, take);
    out.occlusion = mix(current.occlusion, road.occlusion, take);
    // The kit has its own cracks and no aggregate tops: what the grain held under it is gone.
    out.crack = current.crack * (1.0 - take);
    out.polish = current.polish * (1.0 - take);
    return out;
}

// The rock on one projection plane, weighted: colour, packed surface and the
// tangent normal's slope along the plane's (u, v). The maps' y runs up the
// texture, against v.
struct Rock {
    albedo: vec3<f32>,
    surface: vec3<f32>,
    tilt: vec3<f32>,
}

fn rock_plane(uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, weight: f32) -> Rock {
    var rock: Rock;
    if weight <= 0.0 {
        return rock;
    }
    let albedo_mean = map_mean(rock_albedo, ground_sampler);
    let surface_mean = map_mean(rock_surface, ground_sampler);
    let normal_mean = map_mean(rock_normal, ground_sampler);
    let albedo = stochastic(rock_albedo, ground_sampler, uv, dx, dy, albedo_mean).rgb;
    let surface = stochastic(rock_surface, ground_sampler, uv, dx, dy, surface_mean).rgb;
    let n = stochastic(rock_normal, ground_sampler, uv, dx, dy, normal_mean).xyz * 2.0 - 1.0;
    rock.albedo = max(albedo, vec3<f32>(0.0)) * weight;
    rock.surface = surface * weight;
    rock.tilt = vec3<f32>(n.x, -n.y, 0.0) / max(n.z, 0.3) * weight;
    return rock;
}

// The rock projected on the planes the surface faces (`weights`), with its
// tilt turned back onto the world axes each plane spans. `dx` and `dy` are the
// world position's screen derivatives, so it may run in a branch.
fn rock_layer(p: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>, weights: vec3<f32>) -> Rock {
    // Planes with a sliver of weight are skipped; the rest share all of it.
    let kept = select(vec3<f32>(0.0), weights, weights >= vec3<f32>(0.02));
    let share = kept / dot(kept, vec3<f32>(1.0));
    let x = rock_plane(p.zy / ROCK_TILE, dx.zy / ROCK_TILE, dy.zy / ROCK_TILE, share.x);
    let y = rock_plane(p.xz / ROCK_TILE, dx.xz / ROCK_TILE, dy.xz / ROCK_TILE, share.y);
    let z = rock_plane(p.xy / ROCK_TILE, dx.xy / ROCK_TILE, dy.xy / ROCK_TILE, share.z);
    var rock: Rock;
    rock.albedo = x.albedo + y.albedo + z.albedo;
    rock.surface = x.surface + y.surface + z.surface;
    rock.tilt = vec3<f32>(0.0, x.tilt.y, x.tilt.x) + vec3<f32>(y.tilt.x, 0.0, y.tilt.y)
        + vec3<f32>(z.tilt.xy, 0.0);
    return rock;
}

// Project onto all three axes so quarry walls do not stretch the ground textures.
fn sample_ground(
    tex: texture_2d<f32>, p: vec3<f32>, weights: vec3<f32>, axes: mat2x2<f32>,
) -> vec3<f32> {
    return textureSample(tex, ground_sampler, axes * p.zy).rgb * weights.x
        + textureSample(tex, ground_sampler, axes * p.xz).rgb * weights.y
        + textureSample(tex, ground_sampler, axes * p.xy).rgb * weights.z;
}

// The slope a ground normal map gives at a point, in the plane's (u, v). The swatches' normals
// are used as they are; the baked sets', like the rock's and the asphalt's, have y up the
// texture, against v (tools/encode_surface_maps.py), so their y is flipped.
@if(SURFACE_PROCEDURAL)
fn ground_gradient(tex: texture_2d<f32>, uv: vec2<f32>, axes: mat2x2<f32>) -> vec2<f32> {
    let n = textureSample(tex, ground_sampler, axes * uv).xyz * 2.0 - 1.0;
    return transpose(axes) * (vec2<f32>(n.x, -n.y) / max(n.z, 0.3));
}
@else
fn ground_gradient(tex: texture_2d<f32>, uv: vec2<f32>, axes: mat2x2<f32>) -> vec2<f32> {
    let n = textureSample(tex, ground_sampler, axes * uv).xyz * 2.0 - 1.0;
    return transpose(axes) * (n.xy / max(n.z, 0.3));
}

fn ground_normal(
    tex: texture_2d<f32>,
    p: vec3<f32>,
    weights: vec3<f32>,
    normal: vec3<f32>,
    axes: mat2x2<f32>,
) -> vec3<f32> {
    let nx = ground_gradient(tex, p.zy, axes);
    let ny = ground_gradient(tex, p.xz, axes);
    let nz = ground_gradient(tex, p.xy, axes);
    let gradient = vec3<f32>(0.0, nx.y, nx.x) * weights.x
        + vec3<f32>(ny.x, 0.0, ny.y) * weights.y
        + vec3<f32>(nz.x, nz.y, 0.0) * weights.z;
    return normalize(normal + (gradient - normal * dot(gradient, normal)) * 0.8);
}

// The hangar's pad (terrain.rs BASE) and the box of its shell round it, which hides the
// ground: x half-width, z from and to, from the pad's middle. A test keeps them in step.
const HALL_X: f32 = 840.0;
const HALL_Z: f32 = -113.0;
const HALL_HALF_X: f32 = 17.5;
const HALL_FROM_Z: f32 = -19.0;
const HALL_TO_Z: f32 = 14.5;

// What dresses the ground already, so rain leaves it alone: `road` (0 to 1) any road, gravel
// or paved, and `paved` its tar alone (gravel still drinks), rock on `steep` ground, and `taken`,
// snow, mud, the marsh's own dampness, a heat patch or bolt glass.
struct WetCover {
    road: f32,
    paved: f32,
    steep: f32,
    taken: f32,
}

// The clock the ripples run on. The deferred prepass has no globals binding to read it from.
@if(PREPASS_PIPELINE)
fn wet_time() -> f32 {
    return 0.0;
}
@else
fn wet_time() -> f32 {
    return globals.time;
}

// How far a world point lies outside the hangar's shell: 0 under it, 1 a metre beyond.
fn outside_hall(xz: vec2<f32>) -> f32 {
    let local = xz - vec2<f32>(HALL_X, HALL_Z);
    let beyond = max(abs(local.x) - HALL_HALF_X, max(local.y - HALL_TO_Z, HALL_FROM_Z - local.y));
    return smoothstep(0.0, 1.0, beyond);
}

// The ground in the rain. Classic draws none: the ground comes back as it was.
@if(SURFACE_PROCEDURAL)
fn wet_ground(
    p: vec3<f32>, normal: vec3<f32>, pixel_size: f32, cover: WetCover, ground: Wetted,
) -> Wetted {
    let open = (1.0 - cover.taken) * outside_hall(p.xz);
    // Puddles outlast the wet ground (they drain over four hours, it dries in three).
    if max(surface_weather.x, surface_weather.y) <= 0.0 || open <= 0.0 {
        return ground;
    }
    // Soil and grass drink most; asphalt and rock less.
    let porosity = mix(mix(0.85, 0.4, cover.paved), 0.5, cover.steep);
    // Puddles stand on level ground in its hollows, not on roads (their ruts come later) or banks.
    let level_ground = smoothstep(0.975, 0.995, normal.y) * (1.0 - cover.steep) * (1.0 - cover.road);
    var puddle = 0.0;
    var rim = 0.0;
    if surface_weather.y > 0.0 && level_ground > 0.0 {
        let depth = hollow_at(p.xz, pixel_size);
        puddle = puddle_cover(depth, surface_weather.y) * level_ground * open;
        rim = puddle_rim(depth, surface_weather.y) * level_ground * open;
    }
    let wet = max(surface_weather.x * open, rim);
    var wetted = wet_surface(ground.albedo, ground.roughness, ground.normal, porosity, wet, puddle);
    if puddle > 0.0 && surface_weather.z > 0.0 {
        let slope = ripples(p.xz, wet_time(), pixel_size) * (surface_weather.z * puddle);
        wetted.normal = normalize(wetted.normal - vec3<f32>(slope.x, 0.0, slope.y));
    }
    return wetted;
}
@else
fn wet_ground(
    p: vec3<f32>, normal: vec3<f32>, pixel_size: f32, cover: WetCover, ground: Wetted,
) -> Wetted {
    return ground;
}

// What the rain finds on the road (`wet_road`): the tar's share of the pixel and where its tyre
// ruts lie (the road mask's blue and green), `crack` and `polish` as `OldAsphalt` has them, and
// `taken` as `WetCover` has it.
struct RoadWet {
    tar: f32,
    ruts: f32,
    crack: f32,
    polish: f32,
    taken: f32,
}

// Asphalt darkens a lot (tar is porous at the surface), and its polished aggregate turns
// glossy at once: the roughness of a wet film, and the share of the aggregate that has it.
const ROAD_POROSITY: f32 = 0.7;
const ROAD_FILM_ROUGHNESS: f32 = 0.1;
// How deep a basin must be (0 to 1: a rut's or a crack's weight) to hold water when the puddles
// are empty and when they are full, and how soft that edge is. Ruts and cracks, deepest first,
// fill before anything else on the road.
const ROAD_BASIN_DRY: f32 = 0.85;
const ROAD_BASIN_FULL: f32 = 0.3;
const ROAD_BASIN_SOFT: f32 = 0.15;

// The share of a pixel under water in a road basin of depth `basin`, when the puddles are `fill` full.
fn road_puddle(basin: f32, fill: f32) -> f32 {
    let edge = mix(ROAD_BASIN_DRY, ROAD_BASIN_FULL, saturate(fill));
    return smoothstep(edge, edge + ROAD_BASIN_SOFT, basin) * smoothstep(0.0, 0.1, fill);
}

// The road in the rain: `dry` is the road as drawn, `ground` what the ground's own wet model
// made of it. Rain on the paved share of a pixel goes by the road's rules instead: strong
// darkening, a glossy film on the polished aggregate, and water standing in the ruts and the
// cracks, ringed while it rains. Classic draws none.
@if(SURFACE_PROCEDURAL)
fn wet_road(p: vec3<f32>, pixel_size: f32, road: RoadWet, dry: Wetted, ground: Wetted) -> Wetted {
    let open = road.tar * (1.0 - road.taken) * outside_hall(p.xz);
    if max(surface_weather.x, surface_weather.y) <= 0.0 || open <= 0.0 {
        return ground;
    }
    let puddle = road_puddle(max(road.ruts, road.crack), surface_weather.y);
    let wet = surface_weather.x;
    var wetted = wet_surface(dry.albedo, dry.roughness, dry.normal, ROAD_POROSITY, wet, puddle);
    let glossy = road.polish * saturate(wet) * (1.0 - puddle);
    wetted.roughness = mix(wetted.roughness, min(wetted.roughness, ROAD_FILM_ROUGHNESS), glossy);
    if puddle > 0.0 && surface_weather.z > 0.0 {
        let slope = ripples(p.xz, wet_time(), pixel_size) * (surface_weather.z * puddle);
        wetted.normal = normalize(wetted.normal - vec3<f32>(slope.x, 0.0, slope.y));
    }
    return Wetted(
        mix(ground.albedo, wetted.albedo, open),
        mix(ground.roughness, wetted.roughness, open),
        normalize(mix(ground.normal, wetted.normal, open)),
    );
}
@else
fn wet_road(p: vec3<f32>, pixel_size: f32, road: RoadWet, dry: Wetted, ground: Wetted) -> Wetted {
    return ground;
}

// The ground the balds' churn makes of the soil: its colour where the churn is whole, how much
// of it lies under water, and (procedural) its own roughness and tilt over the ground.
struct Mud {
    albedo: vec3<f32>,
    puddle: f32,
    roughness: f32,
    tilt: vec2<f32>,
}

// Metres one repeat of the mud maps covers, and the hollow depth (the broad and the fine noise
// and the maps' height) under which water stands in the mud: today's 2 % of it when the puddles
// are empty, a quarter of it (the hollows' 25th percentile) when they are full.
const MUD_TILE: f32 = 3.0;
const MUD_PUDDLE_DRY: f32 = 0.25;
const MUD_PUDDLE_FULL: f32 = 0.39;
const MUD_PUDDLE_SOFT: f32 = 0.06;
const MUD_STANDING: vec3<f32> = vec3<f32>(0.012, 0.014, 0.010);
// The troughs' water film: the roughness it brings, and how far the puddles' fill carries it.
const MUD_FILM_ROUGHNESS: f32 = 0.1;

// The two noises that set the mud's broad tone and where its hollows lie; today's.
fn mud_hollows(p: vec2<f32>) -> vec2<f32> {
    let turned = rotation(0.87) * p;
    let broad = patch_noise(turned / 3.3 + 11.0) * 0.6 + patch_noise(p / 9.0 - 41.0) * 0.4;
    let fine = patch_noise(turned / 0.9 - 7.0);
    return vec2<f32>(broad, fine);
}

// A bald's ground is dark, wet, churned olive-black mud: the footprint's taper feathers it out
// (`churn`), and the heat patch and bolt paint over it. Two broad noises, one turned against the
// map, set its tone, so the maps' tiles do not repeat across it as scales; finer noise breaks the
// puddles into small pools in the broad noise's hollows.
@if(SURFACE_PROCEDURAL)
fn mud_ground(
    p: vec2<f32>, churn: f32, earth: vec3<f32>, earth_height: f32, dx: vec2<f32>, dy: vec2<f32>,
) -> Mud {
    let noise = mud_hollows(p);
    let uv = p / MUD_TILE;
    let grad_x = dx / MUD_TILE;
    let grad_y = dy / MUD_TILE;
    // Every lattice point turns the maps by its own angle, so the ridges and ruts do not all run
    // the world's way; the normal comes back in the ground's frame.
    let albedo = max(
        stochastic_turned(
            mud_albedo_map, ground_sampler, uv, grad_x, grad_y, map_mean(mud_albedo_map, ground_sampler), false,
        ).rgb,
        vec3<f32>(0.0),
    );
    let surface = stochastic_turned(
        mud_surface_map, ground_sampler, uv, grad_x, grad_y, map_mean(mud_surface_map, ground_sampler), false,
    );
    let n = stochastic_turned(
        mud_normal_map, ground_sampler, uv, grad_x, grad_y, map_mean(mud_normal_map, ground_sampler), true,
    ).xyz * 2.0 - 1.0;
    // The normal's length for the highlight comes from one plain tap, not from the blend's loss.
    let plain = textureSampleGrad(mud_normal_map, ground_sampler, uv, grad_x, grad_y).xyz * 2.0 - 1.0;
    // Water stands in the maps' low ground first, and its edge climbs with the puddles' fill.
    let hollow = noise.x * 0.6 + noise.y * 0.3 + surface.b * 0.1;
    let edge = mix(MUD_PUDDLE_DRY, MUD_PUDDLE_FULL, saturate(surface_weather.y));
    var mud: Mud;
    mud.puddle = churn * (1.0 - smoothstep(edge, edge + MUD_PUDDLE_SOFT, hollow));
    mud.albedo = mix(albedo * (0.7 + 0.6 * noise.x), MUD_STANDING, mud.puddle);
    // The troughs hold a film that thickens with the fill; the maps' lost normal length widens the highlight.
    let film = surface.a * mix(0.35, 1.0, saturate(surface_weather.y));
    mud.roughness = roughen(mix(surface.g, MUD_FILM_ROUGHNESS, film), 0.5 * saturate(1.0 - length(plain)));
    mud.tilt = asphalt_tilt(n.xy);
    return mud;
}
@else
fn mud_ground(
    p: vec2<f32>, churn: f32, earth: vec3<f32>, earth_height: f32, dx: vec2<f32>, dy: vec2<f32>,
) -> Mud {
    let noise = mud_hollows(p);
    let hollow = noise.x * 0.6 + noise.y * 0.3 + earth_height * 0.1;
    let grain = dot(earth, vec3<f32>(0.2126, 0.7152, 0.0722));
    let tone = 0.5 + noise.x * 0.6 + (earth_height - 0.5) * 0.2 + grain * 0.3;
    let silt = vec3<f32>(0.047, 0.047, 0.030) * tone;
    let standing = vec3<f32>(0.012, 0.014, 0.010) * (0.8 + grain * 0.4);
    var mud: Mud;
    mud.puddle = churn * (1.0 - smoothstep(0.25, 0.31, hollow));
    mud.albedo = mix(silt, standing, mud.puddle);
    return mud;
}

// How rough the mud is: murky water on its puddles, the glossy patch or the maps' own on the rest.
@if(SURFACE_PROCEDURAL)
fn mud_roughness(mud: Mud) -> f32 {
    return mix(mud.roughness, 0.05, mud.puddle);
}
@else
fn mud_roughness(mud: Mud) -> f32 {
    return mix(0.6, 0.08, mud.puddle);
}

// The normal over mud, from `base`, the ground's own, and `normal`, the terrain's. Classic
// flattens it; the procedural mud keeps its clods and ruts, flattens under the puddles, and rings
// them while it rains.
@if(SURFACE_PROCEDURAL)
fn mud_normal(
    base: vec3<f32>, normal: vec3<f32>, mud: Mud, churn: f32, p: vec2<f32>, pixel_size: f32,
) -> vec3<f32> {
    let tilt = vec3<f32>(mud.tilt.x, 0.0, mud.tilt.y);
    let clods = normalize(normal + (tilt - normal * dot(tilt, normal)) * 0.8);
    var n = normalize(mix(clods, normal, mud.puddle * 0.9));
    if mud.puddle > 0.0 && surface_weather.z > 0.0 {
        let slope = ripples(p, wet_time(), pixel_size) * (surface_weather.z * mud.puddle);
        n = normalize(n - vec3<f32>(slope.x, 0.0, slope.y));
    }
    return normalize(mix(base, n, churn * 0.95));
}
@else
fn mud_normal(
    base: vec3<f32>, normal: vec3<f32>, mud: Mud, churn: f32, p: vec2<f32>, pixel_size: f32,
) -> vec3<f32> {
    return normalize(mix(base, normal, churn * 0.5 + mud.puddle * 0.45));
}

struct GroundSignature {
    mud: f32,
    heat: f32,
    bolt: f32,
    across: vec2<f32>,
}

// Interpolate each effect separately so the kind byte stays exact and the
// soil does not snap back to normal at the nearest 2 m cell boundary.
fn ground_signature(at: vec2<f32>) -> GroundSignature {
    var mark: GroundSignature;
    let grid = (at - influence_grid.xy) * influence_grid.zw - 0.5;
    let start = vec2<i32>(floor(grid));
    let size = vec2<i32>(textureDimensions(influence));
    if any(start < vec2<i32>(-1)) || any(start >= size) {
        return mark;
    }
    let t = fract(grid);
    var strongest = 0.0;
    for (var i = 0; i < 4; i++) {
        let offset = vec2<i32>(i & 1, i >> 1);
        let cell = clamp(start + offset, vec2<i32>(0), size - 1);
        let texel = textureLoad(influence, cell, 0);
        let weight = select(1.0 - t, t, offset != vec2<i32>(0));
        let strength = texel.b * weight.x * weight.y;
        let kind = u32(round(texel.a * 255.0));
        if kind == 1u {
            mark.mud += strength;
        } else if kind == 3u {
            mark.heat += strength;
        } else if kind == 4u {
            mark.bolt += strength;
            if strength > strongest {
                mark.across = texel.rg * 2.0 - 1.0;
                strongest = strength;
            }
        }
    }
    return mark;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let normal = normalize(in.world_normal);
    let p = in.world_position.xyz;
    // The slope of the triangle itself: the vertex normals are averaged over
    // 4 m and lean far less than a cut bank's 2 m faces, so projected by them
    // the ground's top-down maps streak down the bank. Where the ground is
    // steep, the projection takes the facet's tilt, turned to the vertex
    // normal's smooth heading so that the side planes blend without seams.
    // The lighting keeps the smooth vertex normal: lit by the facets, the
    // ground would show its triangles.
    let world_dx = dpdx(p);
    let world_dy = dpdy(p);
    let facet_normal = normalize(cross(world_dy, world_dx));
    let facet = select(-facet_normal, facet_normal, dot(facet_normal, normal) >= 0.0);
    let steep = smoothstep(ROCK_FROM, ROCK_FULL, 1.0 - normal.y);
    let heading = normalize(
        select(facet.xz, normal.xz, dot(normal.xz, normal.xz) > 1.0e-6) + vec2<f32>(1.0e-6, 0.0),
    );
    let tilted = vec3<f32>(heading * length(facet.xz), facet.y).xzy;
    let surface_normal = normalize(mix(normal, tilted, steep));
    let axis_weights = pow(abs(surface_normal), vec3<f32>(4.0));
    let weights = axis_weights / dot(axis_weights, vec3<f32>(1.0));
    var rock: Rock;
    if steep > 0.0 {
        rock = rock_layer(p, world_dx, world_dy, weights);
    }
    // Independent offsets break repeat rows; a second noise scale frays patch edges.
    let region = p.xz / 4.0;
    let warp = vec3<f32>(
        patch_noise(region + 28.0), patch_noise(region - 19.0), patch_noise(region + 6.0),
    ) - 0.5;
    let grass_axes = rotation(0.53);
    let earth_axes = rotation(-0.31);
    let scale = ground_scale();
    var grass_uv = (p + warp * scale.grass_warp) / scale.grass_tile;
    var earth_uv = (p - warp * scale.earth_warp) / scale.earth_tile;
    let grass_height = sample_ground(grass_surface, grass_uv, weights, grass_axes).b;
    let earth_height = sample_ground(earth_surface, earth_uv, weights, earth_axes).b;
    let biome = clamp(in.color.r, 0.0, 1.0);
    let patches = patch_noise(region) * 0.68 + patch_noise(p.xz / 1.25 + 32.0) * 0.32;
    let spread = patches + (earth_height - grass_height) * 0.16 + (biome - 0.5) * 0.34;
    let exposed = mix(biome, smoothstep(0.42, 0.58, spread), mix(0.74, 0.27, smoothstep(0.55, 1.0, biome)));

    // Offset along the surface so stones appear raised, without moving the collision mesh.
    let height = mix(grass_height, earth_height, exposed);
    let facing = dot(normal, pbr_input.V);
    let tangent_view = pbr_input.V - normal * facing;
    let pixel_size = max(length(world_dx), length(world_dy));
    let relief = (1.0 - smoothstep(0.025, 0.12, pixel_size)) * scale.relief;
    let slide = tangent_view * (height - 0.5) * relief / max(facing, 0.32);
    grass_uv += slide / scale.grass_tile;
    earth_uv += slide / scale.earth_tile;

    let grass = sample_ground(grass_albedo, grass_uv, weights, grass_axes);
    let earth = sample_ground(earth_albedo, earth_uv, weights, earth_axes);
    let moss = grass * vec3<f32>(0.91, 1.65, 0.89);
    let stone = earth * vec3<f32>(1.32, 1.32, 1.48);
    let wetness = clamp(in.color.g, 0.0, 1.0);
    let ash = clamp(in.color.b, 0.0, 1.0);
    var albedo = mix(mix(moss, stone, exposed), rock.albedo, steep);
    let luminance = dot(albedo, vec3<f32>(0.2126, 0.7152, 0.0722));
    albedo = mix(albedo, vec3<f32>(luminance) * vec3<f32>(0.72, 0.74, 0.70), ash * 0.9);
    let road_uv = clamp((p.xz - road_bounds.xy) * road_bounds.zw, vec2<f32>(0.0), vec2<f32>(1.0));
    // Road mask: red gravel, green tire ruts, blue asphalt, alpha the old, broken share of it.
    let road = textureSampleLevel(road_surface, ground_sampler, road_uv, 0.0);
    // The ground the old road's potholes open onto: half gravel, half what grows beside it.
    let bare = albedo;
    let gravel = (vec3<f32>(0.23, 0.184, 0.124) + earth * 0.48) * (1.0 - road.g * 0.34);
    albedo = mix(albedo, gravel, road.r);
    // Weathered asphalt, grained by the earth map.
    let tar = vec3<f32>(0.052, 0.053, 0.057) + dot(earth, vec3<f32>(0.2126, 0.7152, 0.0722)) * 0.2;
    albedo = mix(albedo, tar, road.b);
    // The ground's derivatives were taken outside any branch; the asphalt samples with them.
    let ground_dx = world_dx.xz;
    let ground_dy = world_dy.xz;
    var asphalt: OldAsphalt;
    if road.a > 0.0 {
        let along = -tangent_view.xz / max(facing, 0.32);
        // In the Zone the kit takes over, and today's crack decals give way to its own cracks:
        // they hold through the first half of the band, while the kit shows only in its low
        // spots, and are gone (wear about 0.7) by the time its slabs come in from 0.75.
        let wear = old_road_wear(p.xz);
        let decals = road.a * (1.0 - smoothstep(0.5, 0.9, wear));
        asphalt = old_asphalt(p.xz, ground_dx, ground_dy, along, decals, pixel_size);
        if wear > 0.0 {
            let ground = mix(gravel, bare, 0.5);
            asphalt = old_road(p.xz, ground_dx, ground_dy, along, pixel_size, wear, ground, asphalt);
        }
    }
    albedo = mix(albedo, asphalt.albedo, road.a);
    albedo *= mix(vec3<f32>(1.0), vec3<f32>(0.48, 0.56, 0.42), wetness);
    let alpine = smoothstep(32.0, 100.0, p.y);
    albedo = mix(albedo, vec3<f32>(0.62, 0.81, 1.06) * (luminance + 0.038), alpine * 0.74);
    let snowline = 112.0 + patch_noise(p.xz / 24.0) * 29.0 + (1.0 - normal.y) * 72.0;
    let snow = smoothstep(snowline - 12.0, snowline + 13.0, p.y);
    albedo = mix(albedo, vec3<f32>(0.65, 0.71, 0.75) * (0.76 + 0.24 * patches), snow);
    let mark = ground_signature(p.xz);
    var dry = 0.0;
    var glass = 0.0;
    var churn = 0.0;
    var puddle = 0.0;
    var mud: Mud;
    if mark.mud > 0.0 {
        churn = smoothstep(0.04, 0.7, mark.mud);
        mud = mud_ground(p.xz, churn, earth, earth_height, ground_dx, ground_dy);
        puddle = mud.puddle;
        albedo = mix(albedo, mud.albedo, churn * 0.95);
    }
    if mark.heat > 0.0 {
        dry = mark.heat * (0.72 + patches * 0.28);
        let at = p.xz * 2.4;
        let cracks = crack_at(crack_of(at, 1.0), at, ground_dx * 2.4, ground_dy * 2.4).a;
        let baked = vec3<f32>(0.31, 0.13, 0.045) * (0.5 + earth_height * 1.1) * (1.0 - cracks * 0.74);
        albedo = mix(albedo, baked, dry);
    }
    if mark.bolt > 0.0 {
        let across = normalize(mark.across);
        let along = vec2<f32>(-across.y, across.x);
        let seams = patch_noise(vec2<f32>(dot(p.xz, across) * 2.2, dot(p.xz, along) * 0.24));
        glass = mark.bolt * smoothstep(0.20, 0.65, seams);
        let scorch = mix(vec3<f32>(0.070, 0.062, 0.055), vec3<f32>(0.026, 0.031, 0.030), seams);
        albedo = mix(albedo, scorch, mark.bolt * (0.55 + 0.45 * seams));
    }
    pbr_input.material.base_color = vec4<f32>(albedo * in.color.a, 1.0);

    // Packed maps: red AO, green roughness, blue height.
    let surface = mix(
        mix(
            sample_ground(grass_surface, grass_uv, weights, grass_axes),
            sample_ground(earth_surface, earth_uv, weights, earth_axes),
            exposed,
        ),
        rock.surface,
        steep,
    );
    let roughness = mix(mix(0.34, 0.98, surface.g), asphalt.roughness, road.a);
    let rough_wet = roughness * mix(1.0, 0.65, wetness);
    let slick = mix(rough_wet, mud_roughness(mud), churn * 0.9);
    pbr_input.material.perceptual_roughness = mix(mix(slick, 0.96, dry), 0.18, glass);
    pbr_input.material.metallic = 0.0;
    let occlusion = mix(mix(1.0, surface.r, 0.6), mix(1.0, asphalt.occlusion, 0.6), road.a);
    pbr_input.diffuse_occlusion *= vec3<f32>(occlusion);
    pbr_input.N = normalize(mix(
        ground_normal(grass_normal, grass_uv, weights, normal, grass_axes),
        ground_normal(earth_normal, earth_uv, weights, normal, earth_axes),
        exposed,
    ));
    let rock_tilt = rock.tilt - normal * dot(rock.tilt, normal);
    pbr_input.N = normalize(mix(pbr_input.N, normalize(normal + rock_tilt * 0.8), steep));
    // Asphalt lies flatter than the ground's texture.
    pbr_input.N = normalize(mix(pbr_input.N, normal, road.b * 0.7));
    // The old asphalt's own grain and cracks tilt the surface normal.
    let tilt = vec3<f32>(asphalt.tilt.x, 0.0, asphalt.tilt.y);
    let asphalt_normal_world = normalize(normal + (tilt - normal * dot(tilt, normal)) * 0.8);
    pbr_input.N = normalize(mix(pbr_input.N, asphalt_normal_world, road.a));
    if churn > 0.0 {
        pbr_input.N = mud_normal(pbr_input.N, normal, mud, churn, p.xz, pixel_size);
        // Matte mud would still mirror the pale sky at grazing angles (Fresnel), and read as
        // ice: it keeps a quarter of the sky's reflection there, most of it seen from above.
        // The puddles are murky water: as dark at grazing angles, a little glossier above.
        let graze = smoothstep(0.08, 0.55, facing);
        let matte = mix(0.25 + 0.6 * graze, 0.25 + 0.7 * graze, puddle);
        pbr_input.specular_occlusion *= mix(1.0, matte, churn);
    }
    if glass > 0.0 {
        pbr_input.N = normalize(mix(pbr_input.N, normal, glass * 0.75));
    }

    // The weather's water, over everything else the ground is dressed in.
    let taken = max(max(snow, max(churn, wetness)), max(dry, glass));
    let ground_now = Wetted(
        pbr_input.material.base_color.rgb, pbr_input.material.perceptual_roughness, pbr_input.N,
    );
    var wetted = wet_ground(
        p, normal, pixel_size, WetCover(max(road.r, road.b), road.b, steep, taken), ground_now,
    );
    // The road's own rain: ruts and cracks fill, the polished aggregate shines.
    wetted = wet_road(
        p, pixel_size, RoadWet(road.b, road.g, asphalt.crack, asphalt.polish, taken), ground_now, wetted,
    );
    pbr_input.material.base_color = vec4<f32>(wetted.albedo, 1.0);
    pbr_input.material.perceptual_roughness = wetted.roughness;
    pbr_input.N = wetted.normal;

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr_input);
} @else {
    out.color = apply_pbr_lighting(pbr_input);
    @if(DISTANCE_FOG) {
        let fog_top = fog_settings.x;
        let fog_fade_bottom = fog_top - fog_settings.y * 0.7;
        let low_ground = 1.0 - smoothstep(fog_fade_bottom, fog_top, p.y);
        let distant_ground = apply_fog(
            fog,
            out.color,
            p,
            view.world_position.xyz,
            pbr_input.frag_coord.xy,
        );
        out.color = mix(out.color, distant_ground, low_ground);
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
