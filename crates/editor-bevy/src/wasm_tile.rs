//! HIGH-1 phase 3d: WASM exports for tile layer/paint/erase operations.
//!
//! Owns `create_tile_layer`, `paint_tile` and `erase_tile`, all of which
//! route through the AssetCommand surface (HIGH-10) for proper undo/redo.
//!
//! TASK-115: the operation bodies live in the JsValue-free
//! `paint_tile_inner` / `erase_tile_inner` cores so native tests can
//! exercise the exact paint -> log -> dirty -> undo path; the
//! `#[wasm_bindgen]` wrappers only adapt the error type.
//!
//! TASK-768: `create_tile_layer` (native core `create_tile_layer_inner`)
//! mirrors the public `asset.create_tile_layer` contract (TASK-564):
//! validation, next free order across every layer kind and default
//! 50×50 dimensions. Routing through `AssetCommand::CreateTileLayer`
//! appends one layer on the focused document instead of replacing the
//! whole document JSON, so layers already present (for example imported
//! Tiled layers) are never dropped and layer creation is undoable.

use crate::asset_command::{AssetCommand, apply};
use crate::asset_state::{
    with_asset_body_cache, with_asset_body_cache_mut, with_asset_doc, with_asset_log_mut,
};
use crate::scene_asset::{LevelLayer, SceneAssetDocument};
use crate::tile_layer::{TileLayer, TileLayerId};
use editor_model::ids::LayerId;
use editor_model::tileset::TilesetId;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

/// Create an empty TileLayer on the asset identified by `asset_ref`.
///
/// TASK-768: browser counterpart of the public `asset.create_tile_layer`
/// operation (TASK-564). Empty `layer_id` / `tileset_id` are rejected
/// before mutating; a duplicate layer id is rejected by the command
/// apply, so the document stays unchanged on failure. `grid_width` /
/// `grid_height` of 0 select the model default (50×50).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn create_tile_layer(
    asset_ref: &str,
    layer_id: &str,
    name: &str,
    tileset_id: &str,
    grid_width: u32,
    grid_height: u32,
) -> Result<JsValue, JsValue> {
    create_tile_layer_inner(
        asset_ref,
        layer_id,
        name,
        tileset_id,
        grid_width,
        grid_height,
    )
    .map_err(|e| JsValue::from_str(&e))?;
    Ok(JsValue::NULL)
}

/// Native core of [`create_tile_layer`]: apply `CreateTileLayer`, record
/// the command + inverse in the asset operation log, sync the body
/// cache and commit the document to the focused asset. Returns the
/// updated document.
pub fn create_tile_layer_inner(
    asset_ref: &str,
    layer_id: &str,
    name: &str,
    tileset_id: &str,
    grid_width: u32,
    grid_height: u32,
) -> Result<SceneAssetDocument, String> {
    if layer_id.trim().is_empty() {
        return Err("create_tile_layer failed: layer_id must not be empty".to_string());
    }
    if tileset_id.trim().is_empty() {
        return Err("create_tile_layer failed: tileset_id must not be empty".to_string());
    }
    let mut doc = load_doc(asset_ref).ok_or_else(|| "Scene asset not found".to_string())?;

    // Same next free order across every layer kind as the public service.
    let next_order = doc
        .layers
        .iter()
        .map(|l| match l {
            LevelLayer::SceneInstance(s) => s.order,
            LevelLayer::Tile(t) => t.order,
            LevelLayer::Auto(a) => a.order,
            LevelLayer::IntGrid(i) => i.order,
        })
        .max()
        .map(|o| o + 1)
        .unwrap_or(0);
    let grid_width = if grid_width == 0 { 50 } else { grid_width };
    let grid_height = if grid_height == 0 { 50 } else { grid_height };
    let mut layer = TileLayer::with_dimensions(
        LayerId::new(layer_id.to_string()),
        name.to_string(),
        TilesetId::new(tileset_id.to_string()),
        grid_width,
        grid_height,
    );
    layer.order = next_order;

    let cmd = AssetCommand::CreateTileLayer { layer };
    let inverse = apply(&mut doc, &cmd).map_err(|e| format!("create_tile_layer failed: {e}"))?;
    with_asset_log_mut(|log| {
        log.record(&cmd, inverse);
    });
    with_asset_body_cache_mut(|cache| {
        cache.insert(asset_ref.to_string(), doc.clone());
    });
    crate::set_asset_document(doc.clone()).map_err(|e| e.to_string())?;
    Ok(doc)
}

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
