//! Sprite material presets (TASK-58, B20-03) — Flash/Dissolve
//! `MaterialExtension2d` adapters, extracted from `preview_runtime`
//! (TASK-413).
//!
//! The editorial preset lives as data on `editor.Sprite2D` (see
//! `editor_model::sprite_material`). This module translates that data
//! into Bevy sprite materials: a `SpriteMaterial<M>` component whose
//! extension parameters come from the authored values. The sprite keeps
//! its TASK-57 image/tint/quad behavior; the extension only reshapes
//! the final color (Flash mixes toward white) or discards fragments
//! (Dissolve). Without a resolved image, with an unsupported preset
//! string, or without the material plugins registered, the sprite
//! renders unmodified and an explicit diagnostic is recorded on the
//! owning world's `SpriteDiagnostics` (console warn + the
//! `get_sprite_material_diagnostics` JS probe), refreshed per rebuild.

use bevy::asset::Asset;
use bevy::asset::{AssetPath, embedded_path};
use bevy::prelude::*;
use bevy::reflect::TypePath;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use bevy::sprite_render::{MaterialExtension2d, SpriteMaterial, SpriteMaterialPlugin};
use editor_model::sprite_material::{
    MATERIAL_DESTINATION_SCENE, ParsedSpriteMaterial, SpriteMaterialPreset,
};

use crate::preview_runtime::SpriteDiagnostics;

/// Flash extension parameters. `x` is the mix-toward-white intensity in
/// [0, 1]; the remaining lanes pad the uniform to a `Vec4`.
#[derive(AsBindGroup, Asset, TypePath, Clone, Debug)]
pub struct SpriteFlashMaterial {
    /// Uniform at binding 20 (clear of the sprite material bindings 0/1/2).
    #[uniform(20)]
    pub params: Vec4,
}

impl MaterialExtension2d for SpriteFlashMaterial {
    fn fragment_shader() -> Option<ShaderRef> {
        Some(ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("shaders/sprite_flash.wesl"))
                .with_source("embedded"),
        ))
    }
}

/// Dissolve extension parameters. `x` is the noise cutoff threshold,
/// `y` the edge band width, `z` the noise cell count across the sprite.
#[derive(AsBindGroup, Asset, TypePath, Clone, Debug)]
pub struct SpriteDissolveMaterial {
    /// Uniform at binding 20 (clear of the sprite material bindings 0/1/2).
    #[uniform(20)]
    pub params: Vec4,
}

impl MaterialExtension2d for SpriteDissolveMaterial {
    fn fragment_shader() -> Option<ShaderRef> {
        Some(ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("shaders/sprite_dissolve.wesl"))
                .with_source("embedded"),
        ))
    }
}

/// Registers the preset shaders and `SpriteMaterialPlugin`s. Added to the
/// `start_engine` plugin chain; kept as a standalone plugin so native
/// builds type-check the registration too. Public so the exported
/// Player (`play-window`, TASK-775) registers the same preset shaders
/// the scene preview uses instead of losing the effect on exit.
pub struct SpriteMaterialPresetPlugin;

impl Plugin for SpriteMaterialPresetPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "shaders/sprite_flash.wesl");
        bevy::asset::embedded_asset!(app, "shaders/sprite_dissolve.wesl");
        app.add_plugins((
            SpriteMaterialPlugin::<SpriteFlashMaterial>::default(),
            SpriteMaterialPlugin::<SpriteDissolveMaterial>::default(),
        ));
    }
}

/// One failed sprite-material application, surfaced to JS for probes/UI.
///
/// TASK-424: the canonical typed definition lives in
/// `editor_model::sprite_diagnostics` (shared with the session bridge
/// view); re-exported here so the pre-existing
/// `sprite_materials::SpriteMaterialDiagnostic` path keeps working.
pub use editor_model::sprite_diagnostics::SpriteMaterialDiagnostic;

// TASK-411 note: sprite-material diagnostics live on the owning
// world's `SpriteDiagnostics` (`record_material` / `clear_material` /
// `material_diagnostics`), refreshed every rebuild.

/// Attach the authored material preset (if any) to a just-spawned sprite
/// entity. Diagnoses instead of silently skipping when the preset cannot
/// apply. `flash_materials`/`dissolve_materials` are `None` only in apps
/// that never registered the preset plugins (not the production preview).
// TASK-775: `asset` names the texture resource in every diagnostic;
// the eight lanes are the spawn context, not a config bundle.
#[allow(clippy::too_many_arguments)]
pub(crate) fn attach_sprite_material(
    cmd: &mut EntityCommands<'_>,
    entity_label: &str,
    image: &Option<Handle<Image>>,
    parsed: &ParsedSpriteMaterial,
    flash_materials: Option<&mut Assets<SpriteFlashMaterial>>,
    dissolve_materials: Option<&mut Assets<SpriteDissolveMaterial>>,
    diagnostics: &mut SpriteDiagnostics,
    asset: &str,
) {
    // TASK-775 AC3: every diagnostic names the texture resource and
    // this destination (the editor scene preview).
    if let Some(raw) = &parsed.unsupported_preset {
        diagnostics.record_material_typed(
            entity_label,
            raw,
            &format!(
                "unsupported material preset '{}' (supported: None, Flash, Dissolve); \
                 rendering the sprite without a material",
                raw
            ),
            asset,
            MATERIAL_DESTINATION_SCENE,
        );
        return;
    }
    match parsed.spec.preset {
        SpriteMaterialPreset::None => {}
        SpriteMaterialPreset::Flash => {
            if image.is_none() {
                diagnostics.record_material_typed(
                    entity_label,
                    SpriteMaterialPreset::Flash.as_str(),
                    "preset requires a resolved sprite image, but none is assigned \
                     or the assigned asset failed to load (see sprite image \
                     diagnostics); rendering without a material",
                    asset,
                    MATERIAL_DESTINATION_SCENE,
                );
            } else if let Some(materials) = flash_materials {
                // TASK-775: lanes come from the shared serialized spec.
                let p = parsed.spec.uniform_params();
                let handle = materials.add(SpriteFlashMaterial {
                    params: Vec4::new(p[0], p[1], p[2], p[3]),
                });
                cmd.insert(SpriteMaterial(handle));
            } else {
                diagnostics.record_material_typed(
                    entity_label,
                    SpriteMaterialPreset::Flash.as_str(),
                    "sprite material plugins are not registered in this app; \
                     rendering without a material",
                    asset,
                    MATERIAL_DESTINATION_SCENE,
                );
            }
        }
        SpriteMaterialPreset::Dissolve => {
            if image.is_none() {
                diagnostics.record_material_typed(
                    entity_label,
                    SpriteMaterialPreset::Dissolve.as_str(),
                    "preset requires a resolved sprite image, but none is assigned \
                     or the assigned asset failed to load (see sprite image \
                     diagnostics); rendering without a material",
                    asset,
                    MATERIAL_DESTINATION_SCENE,
                );
            } else if let Some(materials) = dissolve_materials {
                let p = parsed.spec.uniform_params();
                let handle = materials.add(SpriteDissolveMaterial {
                    params: Vec4::new(p[0], p[1], p[2], p[3]),
                });
                cmd.insert(SpriteMaterial(handle));
            } else {
                diagnostics.record_material_typed(
                    entity_label,
                    SpriteMaterialPreset::Dissolve.as_str(),
                    "sprite material plugins are not registered in this app; \
                     rendering without a material",
                    asset,
                    MATERIAL_DESTINATION_SCENE,
                );
            }
        }
    }
}
