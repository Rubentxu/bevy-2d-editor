//! Sprite Illuminator lit materials (TASK-224, composable-studio C18).
//!
//! The Bevy seam of `editor_model::sprite_illuminator`: a tangent-
//! space normal-map lambert material for sprites, following the
//! exact C07 preset pattern (`preview_runtime::SpriteFlashMaterial`
//! / `SpriteDissolveMaterial`: a `MaterialExtension2d` fragment
//! override on `SpriteMaterial<M>`, an embedded `.wesl` shader, and
//! a plugin registering both). The fragment shader
//! (`shaders/sprite_illuminated.wesl`) computes, per fragment,
//! `albedo * (ambient + light_color * max(dot(N, L), 0)) +
//! emissive * intensity` with `N` decoded from the linear-data
//! normal map in the model's OpenGL convention.
//!
//! ## Deliberately NOT_RUN here
//!
//! - **Dedicated `Mesh2d` lit pipeline**: Bevy 0.20's 2D stack in
//!   this workspace has no lit mesh pipeline (no tangent-space
//!   normal mapping for `Mesh2d`); building one (mesh tangents,
//!   `MeshMaterial2d` pipeline specialization, two-pass lighting)
//!   is disproportionate for the C18 witness. The sprite-extension
//!   route reuses the production sprite pipeline and proves the
//!   same pixel claim (a slope facing the light renders brighter
//!   than the opposite slope) through the offscreen harness. A
//!   future `Mesh2d` pipeline can adopt the same material
//!   parameters and shader math verbatim.
//! - **Editor-preview wiring**: registering this preset in the
//!   scene preview (`preview_runtime` sprite material presets) is
//!   NOT_RUN in this slice; consumers add
//!   [`IlluminatorMaterialPlugin`] and attach
//!   `SpriteMaterial<IlluminatedSpriteMaterial>` explicitly (the
//!   offscreen witness does exactly that).

use bevy::asset::{Asset, AssetPath, Handle, embedded_path};
use bevy::image::Image;
use bevy::math::{Vec3, Vec4};
use bevy::prelude::App;
use bevy::reflect::TypePath;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use bevy::sprite_render::{MaterialExtension2d, SpriteMaterialPlugin};

/// Lit sprite material: normal-map lambert + linear emissive.
///
/// Bindings extend the sprite material layout (0/1/2) clear of the
/// C07 presets' binding 20: uniform dir at 20, uniform light at
/// 21, normal texture/sampler at 22/23, emissive texture/sampler
/// at 24/25.
#[derive(AsBindGroup, Asset, TypePath, Clone, Debug)]
pub struct IlluminatedSpriteMaterial {
    /// xyz: unit tangent-space direction **to** the light;
    /// w: ambient term.
    #[uniform(20)]
    pub dir_params: Vec4,
    /// rgb: light colour; w: emissive intensity multiplier.
    #[uniform(21)]
    pub light_params: Vec4,
    /// Tangent-space normal map (linear data, OpenGL convention).
    #[texture(22)]
    #[sampler(23)]
    pub normal_map: Handle<Image>,
    /// Emissive map (linear data).
    #[texture(24)]
    #[sampler(25)]
    pub emissive_map: Handle<Image>,
}

impl IlluminatedSpriteMaterial {
    /// Build with a normalized light direction (a zero/non-finite
    /// direction falls back to straight-on `(0, 0, 1)` rather than
    /// poisoning the shader with NaNs).
    pub fn new(
        normal_map: Handle<Image>,
        emissive_map: Handle<Image>,
        light_dir: Vec3,
        light_color: Vec3,
        ambient: f32,
        emissive_intensity: f32,
    ) -> Self {
        let len = light_dir.length();
        let dir = if len.is_finite() && len > 1e-6 {
            light_dir / len
        } else {
            Vec3::Z
        };
        Self {
            dir_params: Vec4::new(dir.x, dir.y, dir.z, ambient),
            light_params: Vec4::new(
                light_color.x,
                light_color.y,
                light_color.z,
                emissive_intensity,
            ),
            normal_map,
            emissive_map,
        }
    }
}

impl MaterialExtension2d for IlluminatedSpriteMaterial {
    fn fragment_shader() -> Option<ShaderRef> {
        Some(ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("shaders/sprite_illuminated.wesl"))
                .with_source("embedded"),
        ))
    }
}

/// Registers the illuminated shader and its `SpriteMaterialPlugin`.
/// Add once per app (preview, harness configurer, or tests).
pub struct IlluminatorMaterialPlugin;

impl bevy::app::Plugin for IlluminatorMaterialPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "shaders/sprite_illuminated.wesl");
        app.add_plugins(SpriteMaterialPlugin::<IlluminatedSpriteMaterial>::default());
    }
}

/// CPU mirror of `sprite_illuminated.wesl` (same math, linear
/// space): decode the encoded normal, lambert-term with the
/// direction to the light, shade albedo, add emissive. Kept as the
/// executable specification the GPU test's expectations derive from.
pub fn shade_illuminated(
    albedo_linear: [f32; 3],
    normal_encoded: [u8; 3],
    emissive_linear: [f32; 3],
    light_dir: [f32; 3],
    light_color: [f32; 3],
    ambient: f32,
    emissive_intensity: f32,
) -> [f32; 3] {
    let decode = |b: u8| b as f32 / 255.0 * 2.0 - 1.0;
    let n = [
        decode(normal_encoded[0]),
        decode(normal_encoded[1]),
        decode(normal_encoded[2]),
    ];
    let nlen = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
    let llen =
        (light_dir[0] * light_dir[0] + light_dir[1] * light_dir[1] + light_dir[2] * light_dir[2])
            .sqrt()
            .max(1e-6);
    let dot = ((n[0] / nlen) * (light_dir[0] / llen)
        + (n[1] / nlen) * (light_dir[1] / llen)
        + (n[2] / nlen) * (light_dir[2] / llen))
        .max(0.0);
    [
        albedo_linear[0] * (ambient + light_color[0] * dot)
            + emissive_linear[0] * emissive_intensity,
        albedo_linear[1] * (ambient + light_color[1] * dot)
            + emissive_linear[1] * emissive_intensity,
        albedo_linear[2] * (ambient + light_color[2] * dot)
            + emissive_linear[2] * emissive_intensity,
    ]
}
