//! HIGH-1 phase 3d: WASM exports for tile paint/erase operations.
//!
//! Owns `paint_tile_wasm` and `erase_tile_wasm`, both of which route
//! through the AssetCommand surface (HIGH-10) for proper undo/redo.
//!
//! TASK-115: the operation bodies live in the JsValue-free
//! `paint_tile_inner` / `erase_tile_inner` cores so native tests can
//! exercise the exact paint -> log -> dirty -> undo path; the
//! `#[wasm_bindgen]` wrappers only adapt the error type.

use crate::asset_command::{AssetCommand, apply};
use crate::asset_state::{
    with_asset_body_cache, with_asset_body_cache_mut, with_asset_doc, with_asset_log_mut,
};
use crate::scene_asset::SceneAssetDocument;
use crate::tile_layer::TileLayerId;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

/// Paint a tile onto a TileLayer.
///
/// HIGH-10: routes through the AssetCommand surface so undo/redo captures
/// the previous tile state (erase on an empty cell, repaint when
/// overwriting — TASK-115).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn paint_tile(
    asset_ref: &str,
    layer_id: &str,
    x: i32,
    y: i32,
    tileset_id: &str,
    local_index: u32,
) -> Result<JsValue, JsValue> {
    paint_tile_inner(asset_ref, layer_id, x, y, tileset_id, local_index)
        .map_err(|e| JsValue::from_str(&e))?;
    Ok(JsValue::NULL)
}

/// Erase a tile from a TileLayer.
///
/// HIGH-10: routes through the AssetCommand surface so undo/redo captures
/// the erased TileRef via the inverse `PaintTile`.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn erase_tile(asset_ref: &str, layer_id: &str, x: i32, y: i32) -> Result<JsValue, JsValue> {
    erase_tile_inner(asset_ref, layer_id, x, y).map_err(|e| JsValue::from_str(&e))?;
    Ok(JsValue::NULL)
}

/// Load the document a paint/erase applies to. The focused document
/// is the source of truth when it is the target asset (matched by
/// `asset_id` or `logical_path`): undo/redo mutate only the focused
/// document, so the body cache can lag behind them and must not be
/// used as the base for the next paint. Falls back to the body cache
/// (keyed by `asset_ref`, as before).
fn load_doc(asset_ref: &str) -> Option<SceneAssetDocument> {
    let focused = with_asset_doc(|d| d.map(|doc| doc.clone()));
    if let Some(doc) = focused {
        if doc.asset_id == asset_ref || doc.logical_path == asset_ref {
            return Some(doc);
        }
    }
    with_asset_body_cache(|cache| cache.get(asset_ref).cloned())
}

/// Native core of [`paint_tile`]: apply `PaintTile`, record the
/// command + inverse in the asset operation log, sync the body cache
/// and commit the document to the focused asset. Returns the updated
/// document. Errors are plain strings (no JsValue) for native tests.
pub fn paint_tile_inner(
    asset_ref: &str,
    layer_id: &str,
    x: i32,
    y: i32,
    tileset_id: &str,
    local_index: u32,
) -> Result<SceneAssetDocument, String> {
    let mut doc = load_doc(asset_ref).ok_or_else(|| "Scene asset not found".to_string())?;

    // Apply PaintTile through the command surface (captures inverse)
    let cmd = AssetCommand::PaintTile {
        layer_id: TileLayerId::from(layer_id),
        x,
        y,
        old_tile: None,
        tileset_id: tileset_id.to_string(),
        local_index,
    };
    let inverse = apply(&mut doc, &cmd).map_err(|e| format!("paint_tile failed: {}", e))?;
    // Record in the asset operation log so undo restores the previous tile.
    with_asset_log_mut(|log| {
        log.record(&cmd, inverse);
    });

    // Update the cache with modified document
    with_asset_body_cache_mut(|cache| {
        cache.insert(asset_ref.to_string(), doc.clone());
    });

    // Sync to focused asset (H2.4: EditorSession.active_asset) so save_scene_asset persists the change
    crate::set_asset_document(doc.clone()).map_err(|e| e.to_string())?;

    Ok(doc)
}

/// Native core of [`erase_tile`]: apply `EraseTile`, record the
/// command + inverse in the asset operation log, sync the body cache
/// and commit the document to the focused asset. Returns the updated
/// document. Errors are plain strings (no JsValue) for native tests.
pub fn erase_tile_inner(
    asset_ref: &str,
    layer_id: &str,
    x: i32,
    y: i32,
) -> Result<SceneAssetDocument, String> {
    let mut doc = load_doc(asset_ref).ok_or_else(|| "Scene asset not found".to_string())?;

    // Apply EraseTile through the command surface (captures inverse)
    let cmd = AssetCommand::EraseTile {
        layer_id: TileLayerId::from(layer_id),
        x,
        y,
        erased_tile: None,
    };
    let inverse = apply(&mut doc, &cmd).map_err(|e| format!("erase_tile failed: {}", e))?;
    // Record in the asset operation log so undo restores the erased tile.
    with_asset_log_mut(|log| {
        log.record(&cmd, inverse);
    });

    // Update the cache with modified document
    with_asset_body_cache_mut(|cache| {
        cache.insert(asset_ref.to_string(), doc.clone());
    });

    // Sync to focused asset (H2.4: EditorSession.active_asset) so save_scene_asset persists the change
    crate::set_asset_document(doc.clone()).map_err(|e| e.to_string())?;

    Ok(doc)
}
