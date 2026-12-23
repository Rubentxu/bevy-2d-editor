// TASK-224 (C18) Sprite Illuminator lit preset: tangent-space
// normal-map lambert lighting + linear emissive add-on.
// Fragment override for SpriteMaterial<IlluminatedSpriteMaterial>;
// the vertex shader and tint/alpha handling stay the Bevy sprite
// defaults. The tonemapping/output blocks mirror
// bevy_sprite_render's sprite_material.wesl (same as sprite_flash).
//
// Lighting model (declared, intentionally minimal — no shadow, no
// specular): out = albedo * (ambient + light_color * max(dot(N, L), 0))
//                      + emissive * emissive_intensity
// where N is decoded from the (linear-data) normal map in the
// OpenGL convention of editor-model::sprite_illuminator and L is a
// unit tangent-space direction toward the light.
import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;
import bevy_sprite_render::mesh2d::view_bindings::view;
import bevy_sprite_render::sprite_mesh::functions as sprite_functions;

@if(TONEMAP_IN_SHADER)
import bevy_core_pipeline::tonemapping;
@if(SRGB_OUTPUT)
import bevy_render::color_operations::linear_to_srgb;
@if(OKLAB_OUTPUT)
import bevy_render::color_operations::linear_rgb_to_oklab;

struct IllumDirParams {
    // xyz: unit tangent-space direction TO the light; w: ambient term.
    light_dir: vec4<f32>,
}

struct IllumLightParams {
    // rgb: light colour; w: emissive intensity multiplier.
    light_color: vec4<f32>,
}

@group(2) @binding(20) var<uniform> illum_dir: IllumDirParams;
@group(2) @binding(21) var<uniform> illum_light: IllumLightParams;
@group(2) @binding(22) var normal_map: texture_2d<f32>;
@group(2) @binding(23) var normal_sampler: sampler;
@group(2) @binding(24) var emissive_map: texture_2d<f32>;
@group(2) @binding(25) var emissive_sampler: sampler;

@fragment
fn fragment(
    mesh: VertexOutput,
) -> @location(0) vec4<f32> {
    var output_color = sprite_functions::sample_final_color(mesh.uv, mesh.instance_index);
    let encoded = textureSample(normal_map, normal_sampler, mesh.uv).rgb;
    let n = normalize(encoded * 2.0 - 1.0);
    let l = normalize(illum_dir.light_dir.xyz);
    let diffuse = max(dot(n, l), 0.0);
    let emissive = textureSample(emissive_map, emissive_sampler, mesh.uv).rgb;
    let lit = output_color.rgb * (illum_dir.light_dir.w + illum_light.light_color.rgb * diffuse)
        + emissive * illum_light.light_color.w;
    output_color = vec4<f32>(lit, output_color.a);

@if(TONEMAP_IN_SHADER)
    output_color = tonemapping::tone_mapping(output_color, view.color_grading);

@if(SRGB_OUTPUT)
    output_color = vec4(linear_to_srgb(output_color.rgb), output_color.a);

@if(OKLAB_OUTPUT)
    output_color = vec4(linear_rgb_to_oklab(output_color.rgb), output_color.a);

    return output_color;
}
