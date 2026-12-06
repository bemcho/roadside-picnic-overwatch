// Static leaf parameters: position.xz = scatter, position.y = phase,
// uv = signed corner in metres. Wind is game running time, not render time.
import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
};
@if(PREPASS_PIPELINE) import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@else import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage, read> wind: array<vec4<f32>, 2>;

fn turn(v: vec3<f32>, n: f32, t: f32) -> vec3<f32> {
    let roll = t * 1.3 + n;
    let pitch = sin(t * 2.1 + n) * 1.2;
    let yaw = n * 2.4 + t * 0.9;
    let a = vec3<f32>(cos(roll) * v.x - sin(roll) * v.y,
                      sin(roll) * v.x + cos(roll) * v.y, v.z);
    let b = vec3<f32>(a.x, cos(pitch) * a.y - sin(pitch) * a.z,
                      sin(pitch) * a.y + cos(pitch) * a.z);
    return vec3<f32>(cos(yaw) * b.x + sin(yaw) * b.z, b.y,
                     -sin(yaw) * b.x + cos(yaw) * b.z);
}

fn falling(parameters: vec3<f32>, corner: vec2<f32>, w: vec4<f32>) -> vec3<f32> {
    let phase = fract(w.z * 0.26 + parameters.y);
    let size = min(1.0, 10.0 * min(phase, 1.0 - phase));
    let at = parameters.xz + w.xy * (phase * 0.35);
    let center = vec3<f32>(at.x, 3.1 - 2.8 * phase, at.y);
    return center + turn(vec3<f32>(corner * size, 0.0), parameters.y * 10.0, w.z);
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    out.world_position = mesh_functions::mesh_position_local_to_world(
        world_from_local, vec4<f32>(falling(vertex.position, vertex.uv, wind[0]), 1.0),
    );
    out.position = position_world_to_clip(out.world_position.xyz);
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
    out.previous_world_position = mesh_functions::mesh_position_local_to_world(
        mesh_functions::get_previous_world_from_local(vertex_in.instance_index),
        vec4<f32>(falling(vertex.position, vertex.uv, wind[1]), 1.0),
    );
@if(!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(
        turn(vertex.normal, vertex.position.y * 10.0, wind[0].z), vertex_in.instance_index,
    );
@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_in.instance_index, world_from_local[3],
    );
    return out;
}
