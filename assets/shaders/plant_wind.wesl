// Bends imported plants downwind. Each vertex moves by its height above the
// plant's root (the instance origin), so roots stay put and tips move most.
// The prepass bends them the same way, and as last frame's wind bent them for
// the motion vectors.

import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
};
@if(PREPASS_PIPELINE) import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@else import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};

// Two vec4s, the wind now and a frame ago. xy: downwind bend in meters at a
// 1 m tip, z: seconds of wind, w: gust (0-1). A storage buffer shared by every
// plant material, rewritten each frame.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage, read> wind: array<vec4<f32>, 2>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var influence: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var<uniform> influence_grid: vec4<f32>;

// Balds push straight out; a grinder pulls the stems around its centre.
// The nearest cell preserves the kind byte and samples once at each root.
fn ground_fold(root: vec2<f32>) -> vec3<f32> {
    let cell = vec2<i32>(floor((root - influence_grid.xy) * influence_grid.zw));
    if any(cell < vec2<i32>(0)) || any(cell >= vec2<i32>(textureDimensions(influence))) {
        return vec3<f32>(0.0);
    }
    let mark = textureLoad(influence, cell, 0);
    let kind = u32(round(mark.a * 255.0));
    if kind != 1u && kind != 2u {
        return vec3<f32>(0.0);
    }
    let out = normalize(mark.rg * 2.0 - 1.0);
    let spiral = 0.5 * out + 0.8660254 * vec2<f32>(-out.y, out.x);
    let push = select(out * 0.98, spiral * 0.86, kind == 2u) * mark.b;
    return vec3<f32>(push.x, sqrt(max(1.0 - dot(push, push), 0.0)) - 1.0, push.y);
}

fn bent(world_from_local: mat4x4<f32>, local: vec3<f32>, w: vec4<f32>, fold: vec3<f32>) -> vec4<f32> {
    var world_position = mesh_functions::mesh_position_local_to_world(
        world_from_local,
        vec4<f32>(local, 1.0),
    );
    let flex = max(world_position.y - world_from_local[3].y, 0.0);
    let phase = dot(world_from_local[3].xz, vec2<f32>(0.37, 0.23));
    let flutter = 0.65 + (0.25 + 0.15 * w.w) * sin(w.z * 2.1 + phase)
        + 0.1 * sin(w.z * 5.3 + phase * 1.9);
    // Tall stalks bend from the root, but not further than a 1 m blade per meter.
    let push = w.xy * flutter * flex * min(flex, 1.0) * (1.0 + fold.y);
    world_position.x += push.x;
    world_position.z += push.y;
    // Keep stalks about their length as they bend over.
    world_position.y -= 0.5 * dot(push, push) / max(flex, 0.05);
    return world_position + vec4<f32>(fold * flex, 0.0);
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let fold = ground_fold(world_from_local[3].xz);
    out.world_position = bent(world_from_local, vertex.position, wind[0], fold);
    out.position = position_world_to_clip(out.world_position.xyz);
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
    out.previous_world_position = bent(
        mesh_functions::get_previous_world_from_local(vertex_in.instance_index),
        vertex.position,
        wind[1],
        fold,
    );
    @if(!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS) {
        out.world_normal = mesh_functions::mesh_normal_local_to_world(
            vertex.normal,
            vertex_in.instance_index,
        );
        if fold.y < 0.0 {
            let n = out.world_normal;
            out.world_normal = normalize(vec3<f32>(n.x, (n.y - dot(n.xz, fold.xz)) / (1.0 + fold.y), n.z));
        }
    }
@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;
    @if(VERTEX_TANGENTS && (!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS)) {
        out.world_tangent = mesh_functions::mesh_tangent_local_to_world(
            world_from_local,
            vertex.tangent,
            vertex_in.instance_index,
        );
        if fold.y < 0.0 {
            let t = out.world_tangent;
            out.world_tangent = vec4<f32>(normalize(t.xyz + fold * t.y), t.w);
        }
    }
@if(VERTEX_COLORS)
    out.color = vertex.color;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_in.instance_index,
        world_from_local[3],
    );
    return out;
}
