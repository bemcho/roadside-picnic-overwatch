// This game's ground fog fragment, over `gt_atmos`'s fog pass: the library's ground fog and
// clouds (the march, the light, the three cloud layers; `gt_atmos::plugin::fog`), plus two
// terms of its own, composited with them.
//
// Shroud: ground the stalker has not surveyed (src/world/shroud.rs) and the fog
// over it lie under black, slowly drifting smoke. It is drawn here, after the
// sky's aerial perspective, so nothing of that ground shows from any height. The pass's
// overlay texture holds the survey (`FogOverlay`); the uniform's `extra[0]` its bounds.
//
// Zone mist: a tall, drifting bank along the Zone's edges of the map (its west
// edge, and its north and south edges up to the Perimeter) in place of a wall.
// It thickens over the last stretch inside the edge, where the stalker's walk
// ends, and hides the land past it. A few samples per pixel, and only for rays
// that cross its band. The uniform's `extra[1..3]` are its lanes: the bank's
// shape, how far it shows and the pocket the view keeps clear.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import bevy_pbr::render::mesh_view_bindings::{view, lights, globals};
import bevy_pbr::render::utils::interleaved_gradient_noise;
import bevy_pbr::render::view_transformations::{position_ndc_to_world, uv_to_ndc};
import gt_atmos::plugin::fog::clouds::march_clouds;
import gt_atmos::plugin::fog::layer::{FAR, march_ground_fog};
import gt_atmos::plugin::fog::light::{ALBEDO, light_radiance};
import gt_atmos::plugin::fog::noise::{PI, henyey_greenstein, noise2};
import gt_atmos::plugin::fog::types::{
    depth_texture, field_sampler, field_texture, ground, overlay, overlay_sampler,
};

// The Zone mist's samples along a ray.
const MIST_STEPS: u32 = 16u;
// How far inside the map's edge the mist starts to gather (m). Past the edge
// it fills everything out to the horizon terrain's end, `MIST_OUT`.
const MIST_BAND: f32 = 420.0;
const MIST_OUT: f32 = 4700.0;
// How far its fringes wander in and out (m), so no straight line shows.
const MIST_RAGGED: f32 = 300.0;
// What is left of it in the zoomed-out overview, which stays readable.
const MIST_OVERVIEW: f32 = 0.3;
// Its north and south banks thin out over this distance past the Perimeter.
const MIST_PERIMETER_FADE: f32 = 250.0;
// The bank's top above the ground (m), from its lowest swells to its highest.
const MIST_TOP: vec2<f32> = vec2(70.0, 160.0);

// The mist's thickness `d` meters inside the map's edge (negative past it).
fn mist_band(d: f32) -> f32 {
    return 1.0 - smoothstep(0.0, MIST_BAND, d);
}

// How much of the mist's band covers `xz`: the west edge, and the north and
// south edges as far east as the Perimeter.
fn mist_edge(xz: vec2<f32>) -> f32 {
    // Fixed to the ground: the fringes wander, they don't drift.
    let ragged = MIST_RAGGED * (noise2(xz / 700.0 + 5.3) * 0.7 + noise2(xz / 180.0 + 1.9) * 0.3 - 0.5);
    let edge = ground.extra[1].z + ragged;
    let zone = 1.0 - smoothstep(ground.extra[1].w, ground.extra[1].w + MIST_PERIMETER_FADE, xz.x);
    return max(mist_band(xz.x + edge), mist_band(edge - abs(xz.y)) * zone);
}

// The mist's extinction at `p`: drifting wisps under a top that swells and
// sinks, lower toward the band's inner fringe.
fn mist_density(p: vec3<f32>) -> f32 {
    let edge = mist_edge(p.xz);
    if edge <= 0.0 {
        return 0.0;
    }
    let uv = clamp((p.xz - ground.field.xy) * ground.field.z, vec2(0.0), vec2(1.0));
    let cell = textureSampleLevel(field_texture, field_sampler, uv, 0.0);
    let h = p.y - (cell.r + cell.g);
    let w = p.xz + ground.wind.xy * 0.6;
    let wisps = noise2(w / 80.0) * 0.6 + noise2(w / 27.0 + 9.2) * 0.4;
    let top = mix(MIST_TOP.x, MIST_TOP.y, noise2(w / 260.0 + 3.7)) * (0.35 + 0.65 * edge);
    let profile = smoothstep(-2.0, 0.0, h)
        * (1.0 - smoothstep(top * 0.45, top, h + 25.0 * (wisps - 0.5)));
    let overview = mix(MIST_OVERVIEW, 1.0, ground.weather.y);
    // Cubed: a long, faint inner fringe, thick only near the edge.
    return ground.extra[1].y * edge * edge * edge * profile * (0.35 + 1.3 * wisps) * overview;
}

// The ray's span through the box from `lo` to `hi`: x > y where it misses.
fn box_span(camera: vec3<f32>, ray: vec3<f32>, lo: vec3<f32>, hi: vec3<f32>) -> vec2<f32> {
    let safe = select(ray, vec3(1.0e-6), abs(ray) < vec3(1.0e-6));
    let a = (lo - camera) / safe;
    let b = (hi - camera) / safe;
    let near = min(a, b);
    let far = max(a, b);
    return vec2(max(max(near.x, near.y), near.z), min(min(far.x, far.y), far.z));
}

// Sky light and the sun and moon (unshadowed, half lost inside the bank),
// scattered toward the camera by the mist at `p`.
fn mist_light(p: vec3<f32>, ray: vec3<f32>) -> vec3<f32> {
    var direct = vec3(0.0);
    for (var i = 0u; i < lights.n_directional_lights; i += 1u) {
        let to_light = lights.directional_lights[i].direction_to_light.xyz;
        let phase = 0.6 + 0.4 * 4.0 * PI * henyey_greenstein(dot(to_light, ray), 0.5);
        direct += light_radiance(i, p) * (0.5 * phase / PI);
    }
    return (ground.ambient.rgb * 0.9 + direct) * ALBEDO;
}

// How much mist the view lets stand at `p`, `t` from the camera: none on the
// way to the stalker or around them, so walking into the bank never blinds the
// player.
fn clear_of_view(p: vec3<f32>, t: f32) -> f32 {
    let clear = ground.extra[3];
    let around = smoothstep(clear.z, 2.0 * clear.z, distance(p.xz, clear.xy));
    let on_the_way = smoothstep(clear.w, 1.5 * clear.w, t);
    return around * on_the_way;
}

// Zone mist light and transmittance along the ray, up to `end`: marched only
// over the ray's span through the boxes that hold the band.
fn march_mist(camera: vec3<f32>, ray: vec3<f32>, end: f32, jitter: f32) -> vec4<f32> {
    var transmittance = 1.0;
    var scattered = vec3(0.0);
    if ground.extra[1].y <= 0.0 {
        return vec4(scattered, transmittance);
    }
    let reach = MIST_OUT;
    let inner = ground.extra[1].z - MIST_BAND - MIST_RAGGED;
    let east = ground.extra[1].w + MIST_PERIMETER_FADE;
    let floor = -1000.0;
    let ceiling = ground.extra[1].x;
    let spans = array<vec2<f32>, 3>(
        box_span(camera, ray, vec3(-reach, floor, -reach), vec3(-inner, ceiling, reach)),
        box_span(camera, ray, vec3(-reach, floor, inner), vec3(east, ceiling, reach)),
        box_span(camera, ray, vec3(-reach, floor, -reach), vec3(east, ceiling, -inner)),
    );
    let shown = ground.extra[2].xy;
    let last = min(end, shown.y);
    var t0 = last;
    var t1 = 0.0;
    for (var i = 0u; i < 3u; i += 1u) {
        if spans[i].x <= spans[i].y {
            t0 = min(t0, spans[i].x);
            t1 = max(t1, spans[i].y);
        }
    }
    t0 = max(t0, 0.0);
    t1 = min(t1, last);
    if t1 <= t0 {
        return vec4(scattered, transmittance);
    }
    let step = (t1 - t0) / f32(MIST_STEPS);
    let light = mist_light(camera + ray * (0.5 * (t0 + t1)), ray);
    for (var i = 0u; i < MIST_STEPS; i += 1u) {
        let t = t0 + (f32(i) + jitter) * step;
        let p = camera + ray * t;
        let density = mist_density(p) * clear_of_view(p, t) * (1.0 - smoothstep(shown.x, shown.y, t));
        if density > 1.0e-5 {
            let kept = exp(-density * step);
            scattered += transmittance * (1.0 - kept) * light;
            transmittance *= kept;
            if transmittance < 0.01 {
                break;
            }
        }
    }
    return vec4(scattered, transmittance);
}

// How far the shroud covers ground at `p`: fully over unsurveyed cells, easing
// off over the cell between, its edge wobbled so the survey grid doesn't show.
fn shroud_at(p: vec2<f32>) -> f32 {
    let wobble = vec2<f32>(
        sin(p.y * 0.043 + 2.0 * sin(p.x * 0.019)),
        cos(p.x * 0.051 + 2.0 * sin(p.y * 0.017)),
    ) * 9.0;
    let uv = (p + wobble - ground.extra[0].xy) * ground.extra[0].zw;
    let seen = textureSampleLevel(overlay, overlay_sampler, uv, 0.0).r;
    return 1.0 - smoothstep(0.2, 0.8, seen);
}

// The shroud's black smoke at `p`, drifting slowly.
fn smoke_at(p: vec2<f32>) -> vec3<f32> {
    let drift = vec2<f32>(1.3, 0.7) * globals.time;
    let smoke = 0.6 * smoke_noise((p + drift) / 47.0) + 0.4 * smoke_noise((p - 1.7 * drift) / 13.0);
    return vec3<f32>(0.012, 0.013, 0.016) * (0.3 + 2.2 * smoke * smoke);
}

fn smoke_hash(cell: vec2<f32>) -> f32 {
    var p = fract(vec3<f32>(cell.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
}

// Smooth value noise, from 0 to 1.
fn smoke_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = smoke_hash(i);
    let b = smoke_hash(i + vec2<f32>(1.0, 0.0));
    let c = smoke_hash(i + vec2<f32>(0.0, 1.0));
    let d = smoke_hash(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let frag = in.position.xy;
    let depth = textureLoad(depth_texture, vec2<i32>(frag), 0);
    // The main pass's own viewport: an upscaler (DLSS) renders it smaller
    // than the view, and the fog with it.
    let ndc = uv_to_ndc((frag - view.main_pass_viewport.xy) / view.main_pass_viewport.zw);
    let camera = view.world_position;
    let ray = normalize(position_ndc_to_world(vec3(ndc, 1.0)) - camera);
    var end = FAR;
    var shroud = 0.0;
    if depth > 0.0 {
        let hit = position_ndc_to_world(vec3(ndc, depth));
        end = min(distance(hit, camera), FAR);
        shroud = shroud_at(hit.xz);
    }
    let jitter = interleaved_gradient_noise(frag, globals.frame_count);
    let fog = march_ground_fog(camera, ray, end, jitter);
    let clouds = march_clouds(camera, ray, end, jitter);
    let mist = march_mist(camera, ray, end, jitter);
    // Unsurveyed ground and the ground fog over it lie under the shroud's
    // smoke; the Zone mist, a far bank, stands in front of the smoke and
    // behind the ground fog around the camera.
    var below = vec4(fog.rgb + fog.a * mist.rgb, fog.a * mist.a);
    if shroud > 0.0 {
        let hit = camera + ray * end;
        let veiled = vec4(mist.rgb + mist.a * smoke_at(hit.xz) * shroud, mist.a * (1.0 - shroud));
        let kept = mix(fog.a, 1.0, shroud);
        below = vec4(fog.rgb * (1.0 - shroud) + kept * veiled.rgb, kept * veiled.a);
    }
    // The clouds float above the ground fog and the shroud: a ray heading down
    // meets them first.
    var near = below;
    var far = clouds;
    if ray.y < 0.0 {
        near = clouds;
        far = below;
    }
    let scattered = near.rgb + near.a * far.rgb;
    return vec4(scattered, 1.0 - near.a * far.a);
}
