import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
};

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> surface: vec4<f32>;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var input = pbr_input_from_standard_material(in, is_front);
    input.material.base_color = alpha_discard(
        input.material.flags,
        input.material.alpha_cutoff,
        input.material.base_color,
    );
    let depth = dot(surface, vec4<f32>(in.world_position.xyz, 1.0));
    let wet = smoothstep(0.0, 0.04, depth);
    let color = mix(input.material.base_color.rgb, vec3<f32>(0.065, 0.17, 0.14), 0.24 * wet);
    input.material.base_color = vec4<f32>(color, input.material.base_color.a);
    let rough = input.material.perceptual_roughness;
    input.material.perceptual_roughness = mix(rough, min(rough, 0.18), wet);

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, input);
} @else {
    out.color = apply_pbr_lighting(input);
    out.color = main_pass_post_lighting_processing(input, out.color);
}
    return out;
}
