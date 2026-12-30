//! WASM bridge for the full-window Illumination studio (TASK-774).
//!
//! Thin, read-mostly adapters over the pure
//! `editor_model::sprite_illuminator` service and the persisted
//! Sprite Studio document (mirroring `wasm_sprite_studio`):
//!
//! - [`get_illumination_studio`] flattens one sprite frame — the
//!   SAME resource Sprite Studio edits — and generates its
//!   colour / relief / normal / emissive maps through
//!   `generate_illuminated_maps` (the one service the native
//!   `illuminator-pack-set` batch also runs, so both surfaces
//!   produce identical bytes for identical input).
//! - [`illumination_preview`] re-derives normals from the panel's
//!   DRAFT heights and shades them under a test light. It never
//!   commits: no command is applied, so moving the test light or
//!   sculpting the draft cannot dirty the scene document (the
//!   sprite revision is unchanged by construction).
//! - [`illumination_paint_height`] applies one relief dab to the
//!   draft heights in Rust (`apply_brush`), again without
//!   committing — drafts live and die with the panel session.
//! - [`illumination_apply`] checks the destination entity's
//!   material preset in Rust: a destination without a material
//!   is the typed `destination_without_material` limit, never a
//!   silent success.
//!
//! Declared NOT_RUN: painting the emissive layer (the service
//! generates the black emissive map, as the batch does) and
//! attaching the illuminated material inside the scene preview
//! (the `IlluminatorMaterialPlugin` is not registered there —
//! see `sprite_illuminator` module docs).

use wasm_bindgen::prelude::*;

use editor_model::sprite::sprite_revision;
use editor_model::sprite_illuminator::{
    apply_brush, generate_illuminated_maps, height_to_normal_map, height_to_relief_map,
    require_destination_material, shade_maps, BrushKind, BrushStroke, HeightField, HeightSource,
    NormalParams, TestLight, ILLUMINATION_Y_AXIS_NOTE,
};
use editor_model::sprite_material::{SpriteMaterialPreset, SpriteMaterialSpec};

fn current_sprite_doc() -> Option<editor_model::sprite::SpriteDocument> {
    crate::scene_session::snapshot_active_doc()
        .and_then(|doc| doc.sprite_studio())
        .map(|s| s.document)
}

fn err_response(code: &str, error: impl std::fmt::Display) -> String {
    serde_json::json!({ "ok": false, "code": code, "error": error.to_string() }).to_string()
}

fn pixels_json(pixels: &[[u8; 4]]) -> serde_json::Value {
    serde_json::Value::Array(
        pixels
            .iter()
            .map(|p| serde_json::json!([p[0], p[1], p[2], p[3]]))
            .collect(),
    )
}

/// Destination sprite entities of the active scene: id, display
/// name and whether the entity carries a material preset — the
/// apply target list for the panel (TASK-774 AC3).
#[wasm_bindgen]
pub fn illumination_destinations() -> String {
    let Some(doc) = crate::scene_session::snapshot_active_doc() else {
        return err_response("no_scene", "no active scene document");
    };
    let destinations: Vec<serde_json::Value> = doc
        .entities
        .iter()
        .filter_map(|entity| {
            let sprite = entity
                .components
                .iter()
                .find(|c| c.type_id.as_str() == "editor.Sprite2D")?;
            let parsed = SpriteMaterialSpec::from_values_owned(&sprite.values);
            let has_material = parsed.unsupported_preset.is_none()
                && parsed.spec.preset != SpriteMaterialPreset::None;
            Some(serde_json::json!({
                "id": entity.id.as_str(),
                "name": entity.name,
                "has_material": has_material,
                "preset": parsed.spec.preset.as_str(),
            }))
        })
        .collect();
    serde_json::json!({ "ok": true, "destinations": destinations }).to_string()
}

/// The illuminated map set of one Sprite Studio frame (the same
/// resource being edited): flattened colour pixels through the
/// shared generation service, plus the seeded draft heights.
#[wasm_bindgen]
pub fn get_illumination_studio(frame: usize) -> String {
    let Some(doc) = current_sprite_doc() else {
        return err_response(
            "no_source",
            "no sprite document in scene: create one in Sprite Studio first",
        );
    };
    let flat = match doc.flatten_frame(frame) {
        Ok(p) => p,
        Err(e) => return err_response("invalid_frame", e),
    };
    let generated = match generate_illuminated_maps(
        &flat,
        doc.width,
        doc.height,
        &NormalParams::default(),
        HeightSource::default(),
        false,
    ) {
        Ok(g) => g,
        Err(e) => return err_response("generation_failed", e),
    };
    let relief = match height_to_relief_map(&generated.height) {
        Ok(r) => r,
        Err(e) => return err_response("generation_failed", e),
    };
    serde_json::json!({
        "ok": true,
        "width": doc.width,
        "height": doc.height,
        "frames": doc.frames.len(),
        "frame": frame,
        "revision": sprite_revision(&doc),
        "y_axis_note": ILLUMINATION_Y_AXIS_NOTE,
        "color": pixels_json(&generated.color.pixels),
        "relief": pixels_json(&relief.pixels),
        "normal": pixels_json(&generated.normal.pixels),
        "emissive": pixels_json(&generated.emissive.pixels),
        "heights": generated.height.data,
    })
    .to_string()
}

/// Re-derive normals from draft `heights_json` and shade the
/// current frame under the test light at plane `(light_x,
/// light_y)`. Read-only w.r.t. the document: nothing is
/// committed, so the sprite revision cannot move (TASK-774 AC3).
#[wasm_bindgen]
pub fn illumination_preview(
    frame: usize,
    heights_json: &str,
    light_x: f32,
    light_y: f32,
) -> String {
    let Some(doc) = current_sprite_doc() else {
        return err_response(
            "no_source",
            "no sprite document in scene: create one in Sprite Studio first",
        );
    };
    let heights: Vec<f32> = match serde_json::from_str(heights_json) {
        Ok(h) => h,
        Err(e) => return err_response("invalid_heights", e),
    };
    let field = match HeightField::from_data(doc.width, doc.height, heights, false) {
        Ok(f) => f,
        Err(e) => return err_response("invalid_heights", e),
    };
    let flat = match doc.flatten_frame(frame) {
        Ok(p) => p,
        Err(e) => return err_response("invalid_frame", e),
    };
    let generated = match generate_illuminated_maps(
        &flat,
        doc.width,
        doc.height,
        &NormalParams::default(),
        HeightSource::default(),
        false,
    ) {
        Ok(g) => g,
        Err(e) => return err_response("generation_failed", e),
    };
    let normal = match height_to_normal_map(&field, &NormalParams::default()) {
        Ok(n) => n,
        Err(e) => return err_response("generation_failed", e),
    };
    let relief = match height_to_relief_map(&field) {
        Ok(r) => r,
        Err(e) => return err_response("generation_failed", e),
    };
    let direction = match TestLight::direction_from_xy(light_x, light_y) {
        Ok(d) => d,
        Err(e) => return err_response("invalid_light", e),
    };
    let light = match TestLight::new(direction, [1.0, 1.0, 1.0], 0.15, 1.0) {
        Ok(l) => l,
        Err(e) => return err_response("invalid_light", e),
    };
    let lit = match shade_maps(&generated.color, &normal, &generated.emissive, &light) {
        Ok(m) => m,
        Err(e) => return err_response("shade_failed", e),
    };
    serde_json::json!({
        "ok": true,
        "width": doc.width,
        "height": doc.height,
        "revision": sprite_revision(&doc),
        "lit": pixels_json(&lit.pixels),
        "normal": pixels_json(&normal.pixels),
        "relief": pixels_json(&relief.pixels),
    })
    .to_string()
}

/// Apply one relief dab (`raise` / `lower`) to the draft heights
/// in Rust and return the new draft. Draft-only: the document is
/// never mutated (cancelling the panel discards the draft).
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn illumination_paint_height(
    width: u32,
    height: u32,
    heights_json: &str,
    x: i32,
    y: i32,
    radius: u32,
    strength: f32,
    kind: &str,
) -> String {
    let heights: Vec<f32> = match serde_json::from_str(heights_json) {
        Ok(h) => h,
        Err(e) => return err_response("invalid_heights", e),
    };
    let mut field = match HeightField::from_data(width, height, heights, false) {
        Ok(f) => f,
        Err(e) => return err_response("invalid_heights", e),
    };
    let brush_kind = match kind {
        "raise" => BrushKind::Raise,
        "lower" => BrushKind::Lower,
        other => {
            return err_response(
                "invalid_brush",
                format!("relief brush kind must be raise or lower, got {other:?}"),
            );
        }
    };
    let stroke = BrushStroke {
        kind: brush_kind,
        center_x: x,
        center_y: y,
        radius,
        strength,
        target_height: 0.0,
    };
    if let Err(e) = apply_brush(&mut field, &stroke, None) {
        return err_response("invalid_brush", e);
    }
    serde_json::json!({ "ok": true, "heights": field.data }).to_string()
}

/// Apply the generated illuminated maps to a destination entity.
/// A destination without a material preset returns the typed
/// `destination_without_material` limit (TASK-774 AC3); a
/// destination WITH a preset currently returns the declared
/// `illuminated_attach_not_run` limit (the illuminated material
/// plugin is not registered in the scene preview).
#[wasm_bindgen]
pub fn illumination_apply(destination_id: &str) -> String {
    let Some(doc) = crate::scene_session::snapshot_active_doc() else {
        return err_response("no_scene", "no active scene document");
    };
    let entity = doc
        .entities
        .iter()
        .find(|e| e.id.as_str() == destination_id);
    let Some(entity) = entity else {
        return err_response(
            "destination_without_material",
            require_destination_material(destination_id, false)
                .unwrap_err()
                .to_string(),
        );
    };
    let label = if entity.name.is_empty() {
        entity.id.as_str().to_string()
    } else {
        format!("{} ({})", entity.name, entity.id.as_str())
    };
    let has_material = entity
        .components
        .iter()
        .find(|c| c.type_id.as_str() == "editor.Sprite2D")
        .map(|sprite| {
            let parsed = SpriteMaterialSpec::from_values_owned(&sprite.values);
            parsed.unsupported_preset.is_none() && parsed.spec.preset != SpriteMaterialPreset::None
        })
        .unwrap_or(false);
    if let Err(e) = require_destination_material(&label, has_material) {
        return err_response("destination_without_material", e);
    }
    err_response(
        "illuminated_attach_not_run",
        format!(
            "destination {label:?} has a material, but attaching the illuminated material in the scene preview is NOT_RUN in this slice (the IlluminatorMaterialPlugin is not registered there); the maps are generated by the shared service and ready for illuminator-pack-set"
        ),
    )
}
