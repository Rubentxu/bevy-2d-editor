// TASK-58 Dissolve preset: discard fragments whose value noise falls below
// `threshold`; fragments just above the cutoff render in the edge color.
// Fragment override for SpriteMaterial<SpriteDissolveMaterial>; the vertex
// shader and tint/alpha handling stay the Bevy sprite defaults. The
// tonemapping/output blocks mirror bevy_sprite_render's sprite_material.wesl.
import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;
import bevy_sprite_render::mesh2d::view_bindings::view;
import bevy_sprite_render::sprite_mesh::functions as sprite_functions;

@if(TONEMAP_IN_SHADER)
import bevy_core_pipeline::tonemapping;
@if(SRGB_OUTPUT)
import bevy_render::color_operations::linear_to_srgb;
@if(OKLAB_OUTPUT)
import bevy_render::color_operations::linear_rgb_to_oklab;

struct DissolveMaterialParams {
    threshold: f32,
    edge_width: f32,
    noise_scale: f32,
    _pad0: f32,
}

@group(2) @binding(20) var<uniform> dissolve_params: DissolveMaterialParams;

fn hash21(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2<f32>(123.34, 456.21));
    q += dot(q, q + 45.32);
    return fract(q.x * q.y);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

@fragment
fn fragment(
    mesh: VertexOutput,
) -> @location(0) vec4<f32> {
    let threshold = clamp(dissolve_params.threshold, 0.0, 1.0);
    let edge_width = clamp(dissolve_params.edge_width, 0.0, 1.0);
    let noise = value_noise(mesh.uv * dissolve_params.noise_scale);
    if noise < threshold {
        discard;
    }
    var output_color = sprite_functions::sample_final_color(mesh.uv, mesh.instance_index);
    if noise < threshold + edge_width {
        output_color = vec4<f32>(vec3<f32>(1.0, 0.55, 0.1), output_color.a);
    }

@if(TONEMAP_IN_SHADER)
    output_color = tonemapping::tone_mapping(output_color, view.color_grading);

@if(SRGB_OUTPUT)
    output_color = vec4(linear_to_srgb(output_color.rgb), output_color.a);

@if(OKLAB_OUTPUT)
    output_color = vec4(linear_rgb_to_oklab(output_color.rgb), output_color.a);

    return output_color;
}
