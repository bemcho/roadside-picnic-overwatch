// An abandoned vehicle's hull in a procedural detail: the model's own colour (its atlas, one base
// colour and nothing else, so a car reads as clay) given paint with a sheen, rust that differs from
// car to car, bare steel where the paint has chipped, a mud splash at the foot and the weather.
// The baked `painted_steel` and `rust` sets only lighten and darken the model's colour
// (`modulate`), never recolour it; the one exception is rust that grows where the model had none,
// which is rust-coloured.
//
// Only a procedural detail draws this shader (a classic vehicle keeps its plain material), so there
// is no classic variant; `SURFACE_UNFILTERED` reaches it through the library's `shows`.
//
// Cost rules (`common.wesl`): the derivatives are taken first and only of values that arrive
// interpolated (the world position, the world normal and the vertex burn); every layer after
// them is skipped where its weight or its fade is 0 and samples with `textureSampleGrad`.
//
// The wreck states (scorch, heat, jelly) are `wreck.wesl`'s `wreck_layers`, called through
// `wreck_on_hull` below: an abandoned vehicle's `wreck` lane is 0 and it is not called at all.
import bevy_pbr::render::{
    mesh_functions::get_world_from_local,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
};
import gt_surface::plugin::filter::{roughen, shows, specular_aa};
import package::shaders::weathering::wreck::{
    WreckSurface, burn_of_shade, burn_slope_of_shade_edge, wreck_layers,
};
import package::shaders::weathering::common::{
    Footprint, biplanar_fbm, biplanar_grad, biplanar_tilt_grad, facing_wet, foot_grime, footprint,
    instance_seed, modulate, whiteout,
};

// A vehicle's near and far tiers crossfade by a dither (`VisibilityRange`); the stock shader does
// the discard, so this one must.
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
// A wreck's state, 0 for an abandoned vehicle: x the look (0 none, 1 scorch, 2 jelly), y its
// amount, z a seed from 0 to 1, w the hull's ground height (0: the instance's own origin).
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> wreck_state: vec4<f32>;
// The `painted_steel` set of the baked surfaces (2 m tile): colour, tangent normal, then AO,
// roughness, height and the chip field (0 to 1, spread evenly).
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var paint_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var set_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var paint_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var paint_surface: texture_2d<f32>;
// The `rust` set (1.5 m tile), the same layout; its last channel is the flake field (0 to 1,
// spread evenly, flakes high).
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var rust_albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var rust_normal: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var rust_surface: texture_2d<f32>;

// The sets' tiles in meters and their mean albedos' luminance (`gt_surface::bake::PAINTED_STEEL`
// and `surface::sets::RUST`; tests pin them), and the rust set's mean colour.
const PAINT_TILE: f32 = 2.0;
const PAINT_MEAN_LUMA: f32 = 0.2251;
const RUST_TILE: f32 = 1.5;
const RUST_MEAN_LUMA: f32 = 0.1177;
const RUST_COLOR: vec3<f32> = vec3<f32>(0.20, 0.10, 0.05);

const LUMA: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);

// How much a layer's weight must be before it is worth its taps.
const LAYER_CUTOFF: f32 = 0.02;

// Each car's tone differs by this much in all (plus or minus half of it).
const INSTANCE_TONE: f32 = 0.10;
// How rusty a car is, by its seed: 0.3 to all of what its colour and its lower body allow.
const RUSTY: vec2<f32> = vec2<f32>(0.3, 1.0);

// The model's own rust, read from its base colour. The atlas already holds the rust and the
// paint, so the colour is the cheapest mask there is: a texel the fragment has fetched anyway, where
// a mask map is one more fetch on every pixel. It is per pixel and not baked ("precalculate once")
// because a baked mask would be a second 8 MB image per look for what three comparisons say.
// The hue is where the colour sits between red (0) and yellow (1), and rust is the orange and
// brown between them; red livery and yellow paint are not. The saturation band keeps out grey,
// and the brightness band keeps out the light colours of fresh paint and the near black.
const RUST_HUE: vec4<f32> = vec4<f32>(0.08, 0.22, 0.70, 0.95);
const RUST_SATURATION: vec2<f32> = vec2<f32>(0.30, 0.60);
const RUST_BRIGHTNESS: vec4<f32> = vec4<f32>(0.02, 0.06, 0.35, 0.60);
// What is not painted metal, read from the same base colour (the models are one atlas under one
// material, so there is no material, node or vertex flag to ask): rubber is near black (its
// brightness is under `NOT_RUBBER`, from all of it to none of it), a plant is a bright, strongly
// saturated green or yellow-green (the saturation over `LEAF_SATURATION`, green over the larger of
// red and blue as a share of the brightness over `LEAF_GREEN`, brightness over `LEAF_BRIGHT`: the
// crawler's grass tufts read 0.8, 0.2 and 0.2, where its olive paint reads 0.5 and less) and glass is a cool grey
// (blue over the larger of red and green over `GLASSY`, and less saturated than a car's own blue
// paint: under `GLASS_SATURATION`). Rubber, plants and glass take no grown rust and no chips, and
// no wreck state.
const NOT_RUBBER: vec2<f32> = vec2<f32>(0.03, 0.065);
const LEAF_SATURATION: vec2<f32> = vec2<f32>(0.65, 0.78);
const LEAF_GREEN: vec2<f32> = vec2<f32>(0.05, 0.12);
const LEAF_BRIGHT: vec2<f32> = vec2<f32>(0.10, 0.17);
const GLASSY: vec2<f32> = vec2<f32>(0.02, 0.08);
const GLASS_SATURATION: vec2<f32> = vec2<f32>(0.35, 0.50);
// Glass is dark: the sedan's windows read 0.11 at the median and 0.21 at the 95th percentile, while the
// galosh's pale blue-grey deck is the same cool grey at 0.25 and up (41 % of its pale texels read as
// glass without this bound). Over the first number it fades to paint, by the second it is paint.
const GLASS_BRIGHT: vec2<f32> = vec2<f32>(0.20, 0.30);
// The share of its own rust a clean car keeps (the seed's low end).
const OWN_RUST_MIN: f32 = 0.55;
// Rust that grows where the model had none: bloom patches on the lower body (the first number
// of `LOWER_BODY` is where they are thickest, the second where the body is clear), thinning above.
const LOWER_BODY: vec2<f32> = vec2<f32>(0.15, 1.1);
const BLOOM_HIGH: f32 = 0.45;
// The patch field's threshold: it starts at `BLOOM_START` where no rust grows and falls by
// `BLOOM_REACH` of the growth, so a car of rusty 0.65 covers about 40 % of its lower body with new
// rust and the rustiest about 75 % (the first values, 0.8 and 0.7, gave 68 % and 96 %: a car of flat
// orange blobs).
const BLOOM_START: f32 = 0.8;
const BLOOM_REACH: f32 = 0.5;
const PATCH_PERIOD: f32 = 0.8;
const PATCH_EDGE: f32 = 0.12;

// The finest grain worth showing, in meters: it fades before a pixel is as wide as half of it.
const PAINT_GRAIN: f32 = 0.02;
const RUST_GRAIN: f32 = 0.03;
const CHIP_GRAIN: f32 = 0.05;
// How much of each set's lightness and lean the model takes. The lean is small: a metallic
// micro-normal is what sparkles first.
const PAINT_TONE: f32 = 0.5;
const PAINT_TILT: f32 = 0.25;
const RUST_TONE: f32 = 0.6;
// The most the rust set's texel may lighten the grown rust, as a ratio to the set's mean (the
// library's `RATIO_RANGE` lets up to 4 in, which read lighter than the scans' own brown).
const RUST_RATIO_MAX: f32 = 2.0;
const RUST_TILT: f32 = 0.5;
// Paint roughness: the model's flat 0.9 made it clay; paint is a sheen, from its set up close.
const PAINT_ROUGHNESS: f32 = 0.5;
const RUST_ROUGHNESS: f32 = 0.85;
// The share of the set's roughness a pixel takes up close (the rest is the mean above).
const SET_ROUGHNESS: f32 = 0.5;
// The normals' variance the unresolved detail leaves (Toksvig), as it fades.
const PAINT_VARIANCE: f32 = 0.01;
const RUST_VARIANCE: f32 = 0.04;
// Rust flakes: the share of the flake field that has lost its scale, and how much darker it is.
const FLAKE_SHARE: f32 = 0.35;
const FLAKE_EDGE: f32 = 0.05;
const FLAKE_DARKEN: f32 = 0.35;

// Bare steel: where paint chips off as the rust starts, the share of the chip field that has
// gone at the most rust, how hard its edge is, and what it looks like (steel keeps the car's
// brightness but not its hue).
const CHIP_SHARE: f32 = 0.5;
const CHIP_EDGE: f32 = 0.04;
const BARE_TONE: f32 = 0.85;
const BARE_METALLIC: f32 = 0.8;
// The least rough bare steel gets: a mirror in a micro-normal is what sparkles.
const BARE_ROUGHNESS: f32 = 0.45;

// The mud splash on the lower body: how high it reaches in meters, its tint and strength.
const SPLASH_REACH: f32 = 0.7;
const MUD_TINT: vec3<f32> = vec3<f32>(0.55, 0.47, 0.36);
const MUD_STRENGTH: f32 = 0.6;
const MUD_ROUGHNESS: f32 = 0.95;

// How much rain a hull's paint and rust drink (`facing_wet`): paint almost none, rust some.
const PAINT_POROSITY: f32 = 0.1;
const RUST_POROSITY: f32 = 0.6;

// What a fragment is made of while its layers lay themselves on: the colour, roughness, metallic
// and normal that go to the lighting, how much of it is rust and how much paint (0 to 1, for
// the layers that follow), and the values of the sets' own fields where they were sampled: `chip`,
// the paint's chip field (0 to 1; 1, no chip, where the set was not read) and `flakes`, the
// rust's flake field (0 where it was not read). `burn_edge` is the screen gradient of the vertex
// burn (`fwidth`, taken at the top of the fragment: a derivative may not be taken in a branch).
struct HullSurface {
    color: vec3<f32>,
    roughness: f32,
    metallic: f32,
    normal: vec3<f32>,
    rust: f32,
    paint: f32,
    chip: f32,
    flakes: f32,
    burn_edge: f32,
}

// A look's two tiers crossfade over a distance by a dither: drop the fragments in the middle of it.
@if(VISIBILITY_RANGE_DITHER)
fn fade_with_distance(in: VertexOutput) {
    visibility_range_dither(in.position, in.visibility_range_dither);
}
@else
fn fade_with_distance(in: VertexOutput) {}

// How burnt a wreck's hull is here, from 0 to 1: `gt_vfx`'s scorch is the vertex colour
// `shade = 1 - 0.9 * burn`, so the burn is read back from it (`burn_of_shade`, which owns the
// 0.9) for no new data. 0 on a mesh without vertex colours.
@if(VERTEX_COLORS)
fn vertex_burn(in: VertexOutput) -> f32 {
    return burn_of_shade(in.color.r);
}
@else
fn vertex_burn(in: VertexOutput) -> f32 {
    return 0.0;
}

// Whether this hull is a wreck: the lane's look is uniform, so the branches on it are too.
fn is_wreck() -> bool {
    return wreck_state.x > 0.5;
}

// The screen gradient of the burn: a derivative of the vertex colour as it arrives, never of the
// computed burn. 0 on a mesh without vertex colours.
@if(VERTEX_COLORS)
fn burn_edge_of(in: VertexOutput) -> f32 {
    return burn_slope_of_shade_edge(fwidth(in.color.r));
}
@else
fn burn_edge_of(in: VertexOutput) -> f32 {
    return 0.0;
}

// The height of the hull's ground in the world: a wreck's own lane says it, an abandoned vehicle
// stands on its origin (its models are grounded at y = 0 in their own frame).
fn ground_height(instance_index: u32) -> f32 {
    let origin = get_world_from_local(instance_index)[3].y;
    return select(origin, wreck_state.w, is_wreck());
}

// How much of the model's own colour is rust, 0 to 1 (see `RUST_HUE`).
fn own_rust(base: vec3<f32>) -> f32 {
    let high = max(max(base.r, base.g), base.b);
    let low = min(min(base.r, base.g), base.b);
    let saturation = (high - low) / max(high, 1.0e-3);
    let hue = (base.g - base.b) / max(base.r - base.b, 1.0e-3);
    let warm = step(base.g, base.r) * step(base.b, base.g);
    let orange = smoothstep(RUST_HUE.x, RUST_HUE.y, hue) * (1.0 - smoothstep(RUST_HUE.z, RUST_HUE.w, hue));
    let strong = smoothstep(RUST_SATURATION.x, RUST_SATURATION.y, saturation);
    let brightness = smoothstep(RUST_BRIGHTNESS.x, RUST_BRIGHTNESS.y, high)
        * (1.0 - smoothstep(RUST_BRIGHTNESS.z, RUST_BRIGHTNESS.w, high));
    return warm * orange * strong * brightness;
}

// How much of the model's colour is painted metal, 0 to 1: 0 for rubber, plant leaves and glass
// (see `NOT_RUBBER`).
fn metal_paint(base: vec3<f32>) -> f32 {
    let high = max(max(base.r, base.g), base.b);
    let low = min(min(base.r, base.g), base.b);
    let saturation = (high - low) / max(high, 1.0e-3);
    let green = (base.g - max(base.r, base.b)) / max(high, 1.0e-3);
    let blue = (base.b - max(base.r, base.g)) / max(high, 1.0e-3);
    let rubber = 1.0 - smoothstep(NOT_RUBBER.x, NOT_RUBBER.y, high);
    let leaf = smoothstep(LEAF_SATURATION.x, LEAF_SATURATION.y, saturation)
        * smoothstep(LEAF_GREEN.x, LEAF_GREEN.y, green)
        * smoothstep(LEAF_BRIGHT.x, LEAF_BRIGHT.y, high);
    let glass = smoothstep(GLASSY.x, GLASSY.y, blue)
        * (1.0 - smoothstep(GLASS_SATURATION.x, GLASS_SATURATION.y, saturation))
        * (1.0 - smoothstep(GLASS_BRIGHT.x, GLASS_BRIGHT.y, high));
    return (1.0 - rubber) * (1.0 - leaf) * (1.0 - glass);
}

// How rusty a pixel is: x the share of it that is rust, 0 to 1, y how much of that is rust the
// model's own colour did not have (patches of bloom that grow, thickest on the lower body, more on
// a rustier car: `rusty`, 0 to 1). A wreck keeps its paint except where it is burnt or etched
// (spec decision 5): it takes the model's own rust and none that grows. No derivative is taken
// here. `metal` is `metal_paint`: it scales the grown patches, not the model's own rust. `at` is the
// position as the noise's coordinates: the world's, with the height above the ground for y.
fn rust_cover(
    base: vec3<f32>, metal: f32, rusty: f32, height: f32, at: vec3<f32>, normal: vec3<f32>, w: f32,
    wreck: bool,
) -> vec2<f32> {
    let own = own_rust(base) * mix(OWN_RUST_MIN, 1.0, rusty);
    if wreck {
        return vec2<f32>(own, 0.0);
    }
    let low = 1.0 - smoothstep(LOWER_BODY.x, LOWER_BODY.y, height);
    let growth = rusty * mix(BLOOM_HIGH, 1.0, low);
    let blotch = biplanar_fbm(at, normal, 29.0, PATCH_PERIOD, 2, w) + 0.5;
    let edge = BLOOM_START - BLOOM_REACH * growth;
    let patches = smoothstep(edge, edge + PATCH_EDGE, blotch) * metal;
    let total = saturate(max(own, patches));
    return vec2<f32>(total, max(total - own, 0.0));
}

// The surface as it would be all paint: the `painted_steel` set's micro-detail on the model's
// own colour, a sheen in place of the clay. The set is read only where a pixel can resolve it.
fn paint_layer(s: HullSurface, world: vec3<f32>, normal: vec3<f32>, fp: Footprint) -> HullSurface {
    var p = s;
    p.rust = 0.0;
    p.paint = 1.0;
    p.metallic = 0.0;
    p.roughness = PAINT_ROUGHNESS;
    let fade = shows(PAINT_GRAIN, fp.width);
    if fade > 0.0 {
        let set_color = biplanar_grad(paint_albedo, set_sampler, world, normal, PAINT_TILE, fp).rgb;
        let set_surface = biplanar_grad(paint_surface, set_sampler, world, normal, PAINT_TILE, fp);
        let tilt = biplanar_tilt_grad(paint_normal, set_sampler, world, normal, PAINT_TILE, fp);
        p.color = modulate(s.color, set_color, PAINT_MEAN_LUMA, PAINT_TONE, fade);
        p.roughness = mix(PAINT_ROUGHNESS, set_surface.g, SET_ROUGHNESS * fade);
        p.normal = whiteout(s.normal, tilt, PAINT_TILT * fade);
        p.chip = set_surface.a;
    }
    p.roughness = roughen(p.roughness, (1.0 - fade) * PAINT_VARIANCE);
    return p;
}

// The surface as it would be all rust: rough, not metallic, the `rust` set's scale and flakes on
// the model's colour. `recolor` is how much of the rust is new, which takes the rust set's colour
// where the model's own had none. The set is read only where a pixel can resolve it.
fn rust_layer(
    s: HullSurface, recolor: f32, world: vec3<f32>, normal: vec3<f32>, fp: Footprint,
) -> HullSurface {
    var r = s;
    r.rust = 1.0;
    r.paint = 0.0;
    r.metallic = 0.0;
    r.roughness = RUST_ROUGHNESS;
    r.color = mix(s.color, RUST_COLOR, recolor);
    let fade = shows(RUST_GRAIN, fp.width);
    if fade > 0.0 {
        let set_color = biplanar_grad(rust_albedo, set_sampler, world, normal, RUST_TILE, fp).rgb;
        let set_surface = biplanar_grad(rust_surface, set_sampler, world, normal, RUST_TILE, fp);
        let tilt = biplanar_tilt_grad(rust_normal, set_sampler, world, normal, RUST_TILE, fp);
        let lost = smoothstep(1.0 - FLAKE_SHARE, 1.0 - FLAKE_SHARE + FLAKE_EDGE, set_surface.a);
        // Its hue plays no part in `modulate`, only its luminance, which is held to `RUST_RATIO_MAX`.
        let capped = set_color * min(1.0, RUST_RATIO_MAX * RUST_MEAN_LUMA / max(dot(set_color, LUMA), 1.0e-4));
        r.color = modulate(r.color, capped, RUST_MEAN_LUMA, RUST_TONE, fade) * (1.0 - FLAKE_DARKEN * lost * fade);
        r.roughness = mix(RUST_ROUGHNESS, set_surface.g, SET_ROUGHNESS * fade);
        r.normal = whiteout(s.normal, tilt, RUST_TILT * fade);
        r.flakes = set_surface.a;
    }
    r.roughness = roughen(r.roughness, (1.0 - fade) * RUST_VARIANCE);
    return r;
}

// The paint and the rust layered by how rusty the pixel is.
fn blend_layers(painted: HullSurface, rusted: HullSurface, rust: f32) -> HullSurface {
    var s: HullSurface;
    s.color = mix(painted.color, rusted.color, rust);
    s.roughness = mix(painted.roughness, rusted.roughness, rust);
    s.metallic = mix(painted.metallic, rusted.metallic, rust);
    s.normal = normalize(mix(painted.normal, rusted.normal, rust));
    s.rust = rust;
    s.paint = 1.0 - rust;
    s.chip = painted.chip;
    s.flakes = rusted.flakes;
    s.burn_edge = painted.burn_edge;
    return s;
}

// Bare steel where the paint has chipped as the rust starts: the chip field under the share the
// rust takes, in the band where there is paint to chip and not yet rust over it. Its colour is
// the car's brightness without its hue, it is mostly metal and never a mirror (a mirror sparkles).
fn bare_metal(s: HullSurface, w: f32) -> HullSurface {
    var m = s;
    let starting = smoothstep(0.1, 0.3, s.rust) * (1.0 - smoothstep(0.55, 0.9, s.rust));
    let seen = shows(CHIP_GRAIN, w);
    if starting * seen <= 0.0 {
        return m;
    }
    let share = CHIP_SHARE * smoothstep(0.1, 0.5, s.rust);
    let chipped = 1.0 - smoothstep(share - CHIP_EDGE, share, s.chip);
    let bare = chipped * starting * seen;
    m.color = mix(s.color, vec3<f32>(dot(s.color, LUMA) * BARE_TONE), bare);
    m.metallic = mix(s.metallic, BARE_METALLIC, bare);
    m.roughness = mix(s.roughness, max(s.roughness, BARE_ROUGHNESS), bare);
    return m;
}

// The mud thrown up on a hull's lower body: blotches, darker and rougher, thickest at the
// ground and more where it is damp. Vertical faces only.
fn mud_splash(
    s: HullSurface, normal: vec3<f32>, height: f32, at: vec3<f32>, wet: f32, w: f32,
) -> HullSurface {
    var m = s;
    if height >= SPLASH_REACH {
        return m;
    }
    let vertical = 1.0 - smoothstep(0.3, 0.6, abs(normal.y));
    let blotch = smoothstep(-0.1, 0.25, biplanar_fbm(at, normal, 11.0, 0.35, 2, w));
    let splash = foot_grime(height, wet) * vertical * blotch;
    m.color = mix(s.color, s.color * MUD_TINT, MUD_STRENGTH * splash);
    m.roughness = mix(s.roughness, MUD_ROUGHNESS, splash);
    return m;
}

// The wreck states on the hull: `wreck.wesl` takes and gives back the colour, roughness and
// metallic by value, over the same two sets this shader binds. Only a wreck calls it (the lane is
// uniform, so the branch is too); `burn` and its screen gradient `s.burn_edge` come from the top
// of the fragment, and the jelly's height above the ground is its own, from the lane's `w`. Only
// the painted metal takes them (`metal`, from `metal_paint`): rubber, glass and plants keep theirs.
fn wreck_on_hull(
    s: HullSurface, metal: f32, burn: f32, world: vec3<f32>, normal: vec3<f32>, fp: Footprint,
) -> HullSurface {
    var m = s;
    if is_wreck() {
        let r = wreck_layers(
            WreckSurface(s.color, s.roughness, s.metallic), burn, s.burn_edge, wreck_state, world,
            normal, fp, paint_surface, rust_surface, set_sampler,
        );
        m.color = mix(s.color, r.color, metal);
        m.roughness = mix(s.roughness, r.roughness, metal);
        m.metallic = mix(s.metallic, r.metallic, metal);
    }
    return m;
}

// What rain does to the hull: it darkens a little, rust more than paint, and glosses on the
// faces that look up (`facing_wet`). No streaks: thin and long is what shimmers on a car.
fn weather_layer(s: HullSurface, wet: f32) -> HullSurface {
    var m = s;
    if wet > 0.0 {
        let porosity = mix(PAINT_POROSITY, RUST_POROSITY, s.rust);
        let wetted = facing_wet(s.color, s.roughness, s.normal, porosity, saturate(wet));
        m.color = wetted.albedo;
        m.roughness = wetted.roughness;
        m.normal = wetted.normal;
    }
    return m;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    // The derivatives first, in uniform control flow, of what arrives interpolated; every layer
    // after this may branch.
    let fp = footprint(in.world_position.xyz);
    let normal_dx = dpdx(in.world_normal);
    let normal_dy = dpdy(in.world_normal);
    let burn = vertex_burn(in);
    let burn_edge = burn_edge_of(in);
    fade_with_distance(in);
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );

    let world = in.world_position.xyz;
    let normal = normalize(in.world_normal);
    let seed = instance_seed(in.instance_index);
    let height = world.y - ground_height(in.instance_index);
    let wet = surface_weather.x;
    let at = vec3<f32>(world.x, height, world.z);

    // The model's own colour, this car's tone on it, and how rusty this car is.
    let base = pbr_input.material.base_color.rgb * (1.0 + INSTANCE_TONE * (seed.y - 0.5));
    let rusty = mix(RUSTY.x, RUSTY.y, seed.x);
    let metal = metal_paint(base);
    let cover = rust_cover(base, metal, rusty, height, at, normal, fp.width, is_wreck());

    let start = HullSurface(
        base,
        pbr_input.material.perceptual_roughness,
        pbr_input.material.metallic,
        pbr_input.N,
        cover.x,
        1.0 - cover.x,
        1.0,
        0.0,
        burn_edge,
    );
    var painted = start;
    if cover.x < 1.0 - LAYER_CUTOFF {
        painted = paint_layer(start, world, normal, fp);
    }
    var rusted = start;
    if cover.x > LAYER_CUTOFF {
        rusted = rust_layer(start, cover.y / max(cover.x, 1.0e-3), world, normal, fp);
    }
    var s = blend_layers(painted, rusted, cover.x);
    if !is_wreck() {
        s = bare_metal(s, fp.width);
    }
    s = mud_splash(s, normal, height, at, wet, fp.width);
    s = wreck_on_hull(s, metal, burn, world, normal, fp);
    s = weather_layer(s, wet);

    pbr_input.material.base_color = vec4<f32>(s.color, pbr_input.material.base_color.a);
    // The geometry's own highlight widening (a normal that turns within a pixel), on top of the
    // set's unresolved detail's: the second of spec 4's two guards against sparkle.
    pbr_input.material.perceptual_roughness = specular_aa(s.roughness, normal_dx, normal_dy);
    pbr_input.material.metallic = s.metallic;
    pbr_input.N = s.normal;

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr_input);
} @else {
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
