//! TASK-771: WASM surface for reproducible region regeneration review.
//!
//! Owns `world_studio_save_manifest`, `world_studio_preview_region`
//! and `world_studio_adopt_region`. The domain (generation, region
//! diff, reviewed adoption) lives in `editor_model::world_studio`;
//! these wrappers only adapt JSON strings across the bridge and sync
//! the level asset document.
//!
//! The saved manifest is a [`WorldStudioState`] persisted under
//! [`WORLD_STUDIO_KEY`] in the asset document's `extension_data`
//! (forward-compatible unknown fields, ADR-0046), so saving the
//! manifest alone suffices to repeat a generation. Preview is a pure
//! read: it never commits the document, so discarding a preview
//! leaves the document byte-identical. Save/adopt commit through the
//! body cache + focused asset (the same tail as `create_tile_layer`)
//! and the async wrappers persist the focused asset file; they are
//! deliberately not recorded in the asset operation log — undoing a
//! manifest write is NOT_RUN (a log entry whose apply cannot revert
//! the extension write would lie about undoability).

use crate::asset_state::{with_asset_body_cache_mut, with_asset_doc};
use crate::scene_asset::SceneAssetDocument;
use crate::wasm_tile::load_doc;
use editor_model::world_studio::{
    WORLD_STUDIO_KEY, WorldGenParams, WorldRegenerationPreview, WorldRegion, WorldStudioState,
    adopt_regeneration, preview_regeneration,
};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

/// Read the saved world studio state from an asset document.
/// Absent key yields the default state (never generated); a malformed
/// stored value fails loudly instead of being silently replaced.
fn stored_state(doc: &SceneAssetDocument) -> Result<WorldStudioState, String> {
    match doc.extension_data.get(WORLD_STUDIO_KEY) {
        None => Ok(WorldStudioState::default()),
        Some(value) => serde_json::from_value(value.clone())
            .map_err(|e| format!("stored world_studio state is malformed: {e}")),
    }
}

fn parse_params(params_json: &str, lane: &str) -> Result<WorldGenParams, String> {
    serde_json::from_str(params_json)
        .map_err(|e| format!("{lane} failed: parameters are not a WorldGenParams: {e}"))
}

fn parse_region(region_json: &str, lane: &str) -> Result<WorldRegion, String> {
    serde_json::from_str(region_json)
        .map_err(|e| format!("{lane} failed: region is not a WorldRegion: {e}"))
}

/// Persist `state` into the document's extension data and commit it
/// to the session (body cache + focused asset), mirroring the
/// commit tail of `create_tile_layer_inner`.
fn persist_state(doc: &mut SceneAssetDocument, state: &WorldStudioState) -> Result<(), String> {
    let value = serde_json::to_value(state)
        .map_err(|e| format!("world_studio state is not serializable: {e}"))?;
    doc.extension_data
        .insert(WORLD_STUDIO_KEY.to_string(), value);
    with_asset_body_cache_mut(|cache| {
        cache.insert(doc.logical_path.clone(), doc.clone());
    });
    crate::set_asset_document(doc.clone()).map_err(|e| e.to_string())
}

/// Save `params_json` (a `WorldGenParams` manifest) as the asset's
/// world studio manifest, preserving recorded overrides and portals.
/// Validation is the domain's: a missing seed fails typed before any
/// mutation. Returns the saved state as JSON.
pub fn world_studio_save_manifest_inner(
    asset_ref: &str,
    params_json: &str,
) -> Result<String, String> {
    let params = parse_params(params_json, "world_studio_save_manifest")?;
    params
        .validate()
        .map_err(|e| format!("world_studio_save_manifest failed: {e}"))?;
    let mut doc = load_doc(asset_ref).ok_or_else(|| "Scene asset not found".to_string())?;
    let mut state = stored_state(&doc)?;
    let mut params = params;
    params.portals = state.portals.clone();
    state.params = Some(params);
    persist_state(&mut doc, &state)?;
    serde_json::to_string(&state).map_err(|e| e.to_string())
}

/// Preview a candidate regeneration over a region for `asset_ref`:
/// pure read of the stored state, returns the
/// [`WorldRegenerationPreview`] as JSON. Never mutates the document.
pub fn world_studio_preview_region_inner(
    asset_ref: &str,
    candidate_params_json: &str,
    region_json: &str,
) -> Result<String, String> {
    let candidate = parse_params(candidate_params_json, "world_studio_preview_region")?;
    let region = parse_region(region_json, "world_studio_preview_region")?;
    let doc = load_doc(asset_ref).ok_or_else(|| "Scene asset not found".to_string())?;
    let state = stored_state(&doc)?;
    let preview = preview_regeneration(&state, &candidate, &region)
        .map_err(|e| format!("world_studio_preview_region failed: {e}"))?;
    serde_json::to_string(&preview).map_err(|e| e.to_string())
}

/// Adopt a candidate manifest for `asset_ref`. `preview_json` is the
/// reviewed preview JSON (empty string for none); the domain gate
/// refuses an unreviewed seed change over manual overrides. Returns
/// `{"state": <saved state>, "world_hash": "<effective hash>"}`.
pub fn world_studio_adopt_region_inner(
    asset_ref: &str,
    candidate_params_json: &str,
    preview_json: &str,
) -> Result<String, String> {
    let candidate = parse_params(candidate_params_json, "world_studio_adopt_region")?;
    let reviewed: Option<WorldRegenerationPreview> = if preview_json.trim().is_empty() {
        None
    } else {
        Some(serde_json::from_str(preview_json).map_err(|e| {
            format!("world_studio_adopt_region failed: reviewed preview is malformed: {e}")
        })?)
    };
    let mut doc = load_doc(asset_ref).ok_or_else(|| "Scene asset not found".to_string())?;
    let mut state = stored_state(&doc)?;
    let world = adopt_regeneration(&mut state, &candidate, reviewed.as_ref())
        .map_err(|e| format!("world_studio_adopt_region failed: {e}"))?;
    let world_hash = world.world_hash();
    persist_state(&mut doc, &state)?;
    let state_json: serde_json::Value =
        serde_json::to_value(&state).map_err(|e| e.to_string())?;
    Ok(serde_json::json!({ "state": state_json, "world_hash": world_hash }).to_string())
}

/// True when the focused asset is the one `asset_ref` resolves to
/// (the only case where the async file save below may run).
fn focused_matches(asset_ref: &str) -> bool {
    with_asset_doc(|doc_opt| {
        doc_opt.is_some_and(|doc| doc.asset_id == asset_ref || doc.logical_path == asset_ref)
    })
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn world_studio_save_manifest(
    asset_ref: &str,
    params_json: &str,
) -> Result<String, JsValue> {
    let out = world_studio_save_manifest_inner(asset_ref, params_json)
        .map_err(|e| JsValue::from_str(&e))?;
    // Persist the focused asset file so the saved manifest survives a
    // reload (the panel focuses the asset before saving).
    if focused_matches(asset_ref) {
        crate::save_scene_asset().await.map_err(|e| {
            JsValue::from_str(&format!("manifest saved in session, but saving the asset failed: {e:?}"))
        })?;
    }
    Ok(out)
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn world_studio_preview_region(
    asset_ref: &str,
    candidate_params_json: &str,
    region_json: &str,
) -> Result<String, JsValue> {
    world_studio_preview_region_inner(asset_ref, candidate_params_json, region_json)
        .map_err(|e| JsValue::from_str(&e))
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn world_studio_adopt_region(
    asset_ref: &str,
    candidate_params_json: &str,
    preview_json: &str,
) -> Result<String, JsValue> {
    let out = world_studio_adopt_region_inner(asset_ref, candidate_params_json, preview_json)
        .map_err(|e| JsValue::from_str(&e))?;
    // Persist the focused asset file so the adopted manifest survives
    // a reload (the panel focuses the asset before adopting).
    if focused_matches(asset_ref) {
        crate::save_scene_asset()
            .await
            .map_err(|e| JsValue::from_str(&format!("adopted, but saving the asset failed: {e:?}")))?;
    }
    Ok(out)
}
