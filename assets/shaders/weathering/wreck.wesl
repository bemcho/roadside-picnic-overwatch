// What an anomaly leaves on a wreck's hull, laid over the vehicle metal's paint and rust
// (`hull.wesl`): the scorch and heat of lightning and a heat patch (soot, paint blistered off to bare
// steel, a temper ring where the heat stopped) and the etch of the witch's jelly (paint gone and
// pitted, a glossy film). Only a wreck carries a look: `HullMetal`'s `wreck` lane is 0 for every
// other vehicle, which leaves this module alone.
//
// Whole functions that take and give back the surface's fields by value, so the hull shader's own
// struct stays its own: `wreck_layers` is called from `hull.wesl` as
//
//     let r = wreck_layers(WreckSurface(s.color, s.roughness, s.metallic), burn, burn_slope,
//         wreck, world, normal, fp, painted_steel_surface, rust_surface, set_sampler);
//     s.color = r.color; s.roughness = r.roughness; s.metallic = r.metallic;
//
// The rules of `common.wesl` hold: no derivative is taken here (`burn_slope` comes from the caller,
// from `fwidth` taken at the top of the fragment), and every set is sampled in a branch with
// `textureSampleGrad` (`biplanar_grad`), only where its weight or fade is above 0.
//
// Imported as `package::shaders::weathering::wreck`.
import gt_surface::plugin::filter::shows;
import gt_surface::plugin::noise::fbm;
import package::shaders::weathering::common::{Footprint, biplanar_grad};

// The look codes of the lane's x (`WreckLookKind` in `world/weathering/wreck.rs`; a test pins them).
const LOOK_SCORCH: f32 = 1.0;
const LOOK_JELLY: f32 = 2.0;

// How far `gt_vfx`'s scorch darkens the vertex colour at a full burn: shade = 1 - SOOT * burn, so
// the burn comes back from the colour as (1 - shade) / SOOT (a test pins it).
const SOOT: f32 = 0.9;

// The tile of the sets this reads: `painted_steel`'s chip field and `rust`'s flake field, both in
// the A channel of their surface maps (a test pins them).
const PAINT_TILE: f32 = 2.0;
const RUST_TILE: f32 = 1.5;

// --- scorch ---
// The vertex colour holds the burn as 0.4 * amount to amount (`scorch`: `amount * (0.4 + 0.6 *
// blotch)`), so the blotch, 0 to 1, comes back as (burn / amount - 0.4) / 0.6.
const BLOTCH_FLOOR: f32 = 0.4;
const BLOTCH_SPAN: f32 = 0.6;
// Paint blisters off where the blotch is high: the share lost is up to this, at a full amount.
const MOST_LOST: f32 = 0.9;
// The finest blister worth showing, in meters (the chip field's chips run 6 mm and up); the edge
// of a blister, in the field's own units (it is evened out, 0 to 1).
const BLISTER_GRAIN: f32 = 0.008;
const BLISTER_EDGE: f32 = 0.04;
// What the heat bares: dull steel, rusting a little where the rust set's flakes are high.
const BARE_STEEL: vec3<f32> = vec3<f32>(0.20, 0.19, 0.18);
const SCALE_RUST: vec3<f32> = vec3<f32>(0.30, 0.15, 0.07);
const SCALE_GRAIN: f32 = 0.01;
const MOST_RUST: f32 = 0.45;
// The temper ring where the blotch ends: straw outside it, blue-grey inside, where the steel
// was hotter. Its place in the blotch, its half width (the burn's screen gradient widens it so it
// never aliases) and its strength.
const RING_AT: f32 = 0.3;
const RING_HALF: f32 = 0.07;
const RING_STRENGTH: f32 = 0.55;
const TEMPER_STRAW: vec3<f32> = vec3<f32>(0.55, 0.38, 0.12);
const TEMPER_BLUE: vec3<f32> = vec3<f32>(0.16, 0.20, 0.32);
// Soot is matte and not metal.
const SOOT_ROUGHNESS: f32 = 0.95;
const BARE_ROUGHNESS: f32 = 0.45;
const BARE_METALLIC: f32 = 0.8;

// --- jelly ---
// The jelly's line stands this many times the sag above the ground, wobbling by up to the wobble
// (meters) over the fbm's period; the etch fades out over `LINE_SOFT` below it.
const LINE_HEIGHT: f32 = 1.6;
const LINE_WOBBLE: f32 = 0.25;
const LINE_PERIOD: f32 = 0.6;
const LINE_SOFT: f32 = 0.12;
const ETCH_STEEL: vec3<f32> = vec3<f32>(0.22, 0.24, 0.22);
const FILM_TINT: vec3<f32> = vec3<f32>(0.90, 1.0, 0.88);
const FILM_ROUGHNESS: f32 = 0.15;
const FILM_METALLIC: f32 = 0.2;
// The share of etched steel that is pitted (the rust set's flake field above this), a pit's size
// and how dark it is.
const PIT_ABOVE: f32 = 0.7;
const PIT_GRAIN: f32 = 0.004;
const PIT_DARK: f32 = 0.5;

// What this module changes of a hull's surface.
struct WreckSurface {
    color: vec3<f32>,
    roughness: f32,
    metallic: f32,
}

// The burn, 0 to 1, of a vertex colour's red channel (`gt_vfx`'s `scorch`: white at 0). A mesh
// without vertex colours reads as white, 0 burnt.
fn burn_of_shade(shade: f32) -> f32 {
    return saturate((1.0 - shade) / SOOT);
}

// The burn's screen gradient from the colour's: `edge` is `fwidth` of the raw red channel, taken
// where the fragment's flow is uniform (a derivative of the clamped burn would be of a computed
// value).
fn burn_slope_of_shade_edge(edge: f32) -> f32 {
    return edge / SOOT;
}

// Soot, blistered paint, bare steel and a temper ring on a scorched hull. `amount` is the scorch's
// (0.4 to 1), `burn` the vertex colour's, `burn_slope` its `fwidth`.
fn scorch_layers(
    s: WreckSurface, amount: f32, burn: f32, burn_slope: f32, spot: vec3<f32>, normal: vec3<f32>,
    fp: Footprint, paint_surface: texture_2d<f32>, rust_surface: texture_2d<f32>, samp: sampler,
) -> WreckSurface {
    var result = s;
    let amount_safe = max(amount, 0.1);
    let blotch = saturate((burn / amount_safe - BLOTCH_FLOOR) / BLOTCH_SPAN);
    let soot = smoothstep(0.35, 0.9, burn);

    // The paint the heat has taken: a share that grows with the blotch, blistered where the
    // painted steel's chip field is under it (the field is evened out: the share is the chance).
    let chance = MOST_LOST * amount * smoothstep(0.3, 0.9, blotch);
    var lost = chance;
    let chips = shows(BLISTER_GRAIN, fp.width);
    if chance > 0.0 && chips > 0.0 {
        let field = biplanar_grad(paint_surface, samp, spot, normal, PAINT_TILE, fp).a;
        lost = mix(chance, smoothstep(field - BLISTER_EDGE, field + BLISTER_EDGE, chance), chips);
    }
    if lost > 0.0 {
        var bare = BARE_STEEL * (1.0 - SOOT * burn);
        let scale = shows(SCALE_GRAIN, fp.width);
        if scale > 0.0 {
            let flakes = biplanar_grad(rust_surface, samp, spot, normal, RUST_TILE, fp).a;
            bare = mix(bare, SCALE_RUST * (1.0 - 0.6 * SOOT * burn), MOST_RUST * scale * smoothstep(0.55, 0.9, flakes));
        }
        result.color = mix(result.color, bare, lost);
        result.roughness = mix(result.roughness, BARE_ROUGHNESS, lost);
        result.metallic = mix(result.metallic, BARE_METALLIC, lost);
    }

    // Soot over all of it: rough, matte, not metal.
    result.roughness = mix(result.roughness, SOOT_ROUGHNESS, 0.9 * soot);
    result.metallic = mix(result.metallic, 0.0, soot);

    // The temper ring where the blotch ends, wider where the colour changes fast on screen.
    let slope = burn_slope / (BLOTCH_SPAN * amount_safe);
    let half = max(RING_HALF, 1.5 * slope);
    let ring = 1.0 - smoothstep(0.0, half, abs(blotch - RING_AT));
    if ring > 0.0 {
        let hotter = smoothstep(-1.0, 1.0, (blotch - RING_AT) / half);
        result.color = mix(result.color, mix(TEMPER_STRAW, TEMPER_BLUE, hotter), RING_STRENGTH * ring);
        result.roughness = mix(result.roughness, 0.35, 0.7 * ring);
        result.metallic = mix(result.metallic, 0.6, 0.7 * ring);
    }
    return result;
}

// The jelly's etch below its line: paint gone and the steel pitted, under a thin glossy film with
// a green cast. `sag` is how far the jelly settled the hull (the lane's y), `height` the pixel's
// height above the ground under the hull.
fn jelly_layers(
    s: WreckSurface, sag: f32, height: f32, spot: vec3<f32>, normal: vec3<f32>, fp: Footprint,
    rust_surface: texture_2d<f32>, samp: sampler,
) -> WreckSurface {
    var result = s;
    let wobble = fbm(spot.xz, LINE_PERIOD, 2, fp.width).x * 2.0 * LINE_WOBBLE;
    let line = LINE_HEIGHT * sag + wobble;
    let etched = 1.0 - smoothstep(line - LINE_SOFT, line, height);
    if etched <= 0.0 {
        return result;
    }
    var color = mix(result.color, ETCH_STEEL, 0.75 * etched);
    let pits = shows(PIT_GRAIN, fp.width);
    if pits > 0.0 {
        let flakes = biplanar_grad(rust_surface, samp, spot, normal, RUST_TILE, fp).a;
        color = color * (1.0 - PIT_DARK * pits * etched * smoothstep(PIT_ABOVE - 0.05, PIT_ABOVE + 0.05, flakes));
    }
    result.color = color * mix(vec3<f32>(1.0), FILM_TINT, 0.5 * etched);
    result.roughness = mix(result.roughness, FILM_ROUGHNESS, etched);
    result.metallic = mix(result.metallic, FILM_METALLIC, etched);
    return result;
}

// The wreck's look on the hull's surface. `wreck` is the material's lane: x the look (0 none, 1
// scorch, 2 jelly), y the amount (the scorch's, or the jelly's sag in meters), z the wreck's own
// 0 to 1 (it shifts where the sets are read, so no two wrecks share their blisters), w the ground's
// height under the hull. `burn` is `burn_of_shade` of the vertex colour (0 where there is none) and
// `burn_slope` the `fwidth` of `burn`, taken by the caller at the top of the fragment.
fn wreck_layers(
    s: WreckSurface, burn: f32, burn_slope: f32, wreck: vec4<f32>, world: vec3<f32>,
    normal: vec3<f32>, fp: Footprint, paint_surface: texture_2d<f32>, rust_surface: texture_2d<f32>,
    samp: sampler,
) -> WreckSurface {
    let spot = world + vec3<f32>(wreck.z * 61.0, 0.0, wreck.z * 37.0);
    if abs(wreck.x - LOOK_SCORCH) < 0.5 {
        return scorch_layers(s, wreck.y, burn, burn_slope, spot, normal, fp, paint_surface, rust_surface, samp);
    }
    if abs(wreck.x - LOOK_JELLY) < 0.5 {
        return jelly_layers(s, wreck.y, world.y - wreck.w, spot, normal, fp, rust_surface, samp);
    }
    return s;
}
