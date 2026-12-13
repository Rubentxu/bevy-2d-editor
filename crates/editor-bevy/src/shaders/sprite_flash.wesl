// TASK-58 Flash preset: mix the sprite color toward white by `intensity`.
// Fragment override for SpriteMaterial<SpriteFlashMaterial>; the vertex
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

struct FlashMaterialParams {
    intensity: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
}

@group(2) @binding(20) var<uniform> flash_params: FlashMaterialParams;

@fragment
fn fragment(
    mesh: VertexOutput,
) -> @location(0) vec4<f32> {
    var output_color = sprite_functions::sample_final_color(mesh.uv, mesh.instance_index);
    let flash = clamp(flash_params.intensity, 0.0, 1.0);
    output_color = vec4<f32>(
        mix(output_color.rgb, vec3<f32>(1.0), flash),
        output_color.a,
    );

@if(TONEMAP_IN_SHADER)
    output_color = tonemapping::tone_mapping(output_color, view.color_grading);

@if(SRGB_OUTPUT)
    output_color = vec4(linear_to_srgb(output_color.rgb), output_color.a);

@if(OKLAB_OUTPUT)
    output_color = vec4(linear_rgb_to_oklab(output_color.rgb), output_color.a);

    return output_color;
}
