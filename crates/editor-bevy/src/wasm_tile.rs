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
    with_asset_body_cache, with_asset_body_cache_mut, with_asset_doc, with_asset_doc_and_log_mut,
    with_asset_log_mut,
};
use crate::scene_asset::{LevelLayer, SceneAssetDocument};
use crate::tile_layer::{TileLayer, TileLayerId};
use editor_model::asset_operation_log::AssetCommandPublicError;
use editor_model::ids::LayerId;
use editor_model::revision::try_revision_of_json;
use editor_model::scene_asset_catalog::normalize_logical_path;
use editor_model::tileset::{TileCoord, TilesetId};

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

// ─────────────────────────────────────────────────────────────────────────
// TASK-796: guarded graphic-session level lane (WebMCP `asset.open` /
// `asset.create_tile_layer` / `asset.paint_tile` / `asset.erase_tile`)
//
// The four level tools derived from the asset passports execute on the
// open graphic session through this JSON envelope API. The domain is the
// same one the Map studio and the CLI/MCP dispatch run: `AssetCommand`
// apply over the focused `SceneAssetDocument`, the asset operation log
// (undo / dirty) and the shared `AssetCommandPublicError` projection
// for the typed `{code, message}` error objects — no per-surface
// reimplementation.
//
// Unlike the historical string-error wrappers above (kept unchanged for
// the GUI), every mutation is guarded by the session identity (the
// focused asset must be the caller's `logical_path`, else typed
// `session_changed` and nothing mutates) and by the focused document
// revision (`expected_revision` CAS, else typed `revision_conflict`);
// it never steals focus nor falls back to the body cache. Success
// returns `{ok, asset_id, logical_path, revision, delta{before_revision,
// after_revision, changed}, response_mode, …}` plus the effect (`layer` /
// `cell`) and, when requested, the full post-command document as `state`.
// ─────────────────────────────────────────────────────────────────────────

/// TASK-796: typed error envelope (never `ok`).
fn level_error_json(error: serde_json::Value) -> String {
    serde_json::json!({ "ok": false, "error": error }).to_string()
}

/// TASK-796: shared public error object (code/message), the exact
/// shape CLI/MCP return for the same domain rejection.
fn public_error_json(error: &AssetCommandPublicError) -> String {
    level_error_json(error.error_object())
}

fn level_store_error(message: String) -> String {
    level_error_json(serde_json::json!({ "code": "store_error", "message": message }))
}

/// TASK-796: the focused document's revision under the single revision
/// rule (TASK-285 canonical JSON digest) — the same rule the rig lane
/// uses for its state token.
fn level_revision(doc: &SceneAssetDocument) -> Result<String, String> {
    try_revision_of_json(doc).map_err(|e| format!("scene asset revision failed: {e}"))
}

/// TASK-796: session-identity refusal (nothing mutated).
fn level_session_changed_error(requested: &str, actual: Option<&SceneAssetDocument>) -> String {
    match actual {
        Some(doc) => level_error_json(serde_json::json!({
            "code": "session_changed",
            "message": format!(
                "graphic session changed: focused asset is '{}' ({}), expected '{}'; nothing was mutated",
                doc.logical_path, doc.asset_id, requested
            ),
            "expected_logical_path": requested,
            "actual_logical_path": doc.logical_path,
            "actual_asset_id": doc.asset_id,
        })),
        None => level_error_json(serde_json::json!({
            "code": "session_changed",
            "message": format!(
                "no asset is open in the graphic session; expected '{}'; nothing was mutated",
                requested
            ),
            "expected_logical_path": requested,
            "actual_logical_path": null,
            "actual_asset_id": null,
        })),
    }
}

/// TASK-796: revision CAS refusal carrying expected/actual tokens.
fn level_revision_conflict_error(expected: &str, actual: &str) -> String {
    level_error_json(serde_json::json!({
        "code": "revision_conflict",
        "message": format!(
            "level studio revision conflict: expected {expected}, actual {actual}; refusing to overwrite"
        ),
        "expected_revision": expected,
        "actual_revision": actual,
    }))
}

fn tile_layer_summary(layer: &TileLayer) -> serde_json::Value {
    serde_json::json!({
        "id": layer.id.as_str(),
        "name": layer.name,
        "order": layer.order,
        "tileset_id": layer.tileset_id.as_str(),
        "grid_width": layer.grid_width,
        "grid_height": layer.grid_height,
        "generation": layer.generation,
        "tile_count": layer.tile_count(),
    })
}

fn find_tile_layer<'a>(doc: &'a SceneAssetDocument, layer_id: &str) -> Option<&'a TileLayer> {
    doc.layers.iter().find_map(|layer| match layer {
        LevelLayer::Tile(t) if t.id.as_str() == layer_id => Some(t),
        _ => None,
    })
}

/// TASK-796: bounded identity summary of the focused asset.
fn level_asset_summary(doc: &SceneAssetDocument) -> serde_json::Value {
    let layer_ids: Vec<&str> = doc
        .layers
        .iter()
        .map(|layer| match layer {
            LevelLayer::SceneInstance(s) => s.id.as_str(),
            LevelLayer::Tile(t) => t.id.as_str(),
            LevelLayer::Auto(a) => a.id.as_str(),
            LevelLayer::IntGrid(i) => i.id.as_str(),
        })
        .collect();
    let tile_layers: Vec<serde_json::Value> = doc
        .layers
        .iter()
        .filter_map(|layer| match layer {
            LevelLayer::Tile(t) => Some(tile_layer_summary(t)),
            _ => None,
        })
        .collect();
    serde_json::json!({
        "asset_id": doc.asset_id,
        "logical_path": doc.logical_path,
        "role": doc.role,
        "version": doc.version,
        "entity_count": doc.entities.len(),
        "layer_ids": layer_ids,
        "tile_layers": tile_layers,
    })
}

/// TASK-796 native core of `get_level_studio`: the focused asset
/// identity summary plus its revision, or explicit `asset: null` /
/// `revision: null` when no asset is open.
pub fn get_level_studio_inner() -> String {
    match with_asset_doc(|doc| doc.cloned()) {
        None => serde_json::json!({ "ok": true, "asset": null, "revision": null }).to_string(),
        Some(doc) => match level_revision(&doc) {
            Ok(revision) => serde_json::json!({
                "ok": true,
                "asset": level_asset_summary(&doc),
                "revision": revision,
            })
            .to_string(),
            Err(message) => level_store_error(message),
        },
    }
}

/// TASK-796 native core of `level_studio_open_target`: resolve a logical
/// path against the in-session asset catalog. A miss is the shared
/// `not_found` object naming the store path the CLI/MCP dispatch names.
pub fn level_studio_open_target_inner(logical_path: &str) -> String {
    let normalized = normalize_logical_path(logical_path);
    let entry = crate::asset_state::with_asset_catalog(|catalog| {
        catalog
            .list_all()
            .into_iter()
            .find(|entry| entry.logical_path == normalized)
            .cloned()
    });
    match entry {
        Some(entry) => serde_json::json!({
            "ok": true,
            "asset_id": entry.asset_id,
            "logical_path": entry.logical_path,
            "role": entry.role,
            "current_version": entry.current_version,
        })
        .to_string(),
        None => public_error_json(&AssetCommandPublicError::NotFound(crate::asset_path(
            &normalized,
        ))),
    }
}

/// TASK-796: shared guarded mutation flow for the level tools.
fn run_level_mutation(
    tool: &'static str,
    asset_ref: &str,
    expected_revision: Option<&str>,
    include_snapshot: bool,
    changed: &[&str],
    command: AssetCommand,
    effect: impl FnOnce(&SceneAssetDocument, &AssetCommand) -> serde_json::Value,
) -> String {
    let requested = normalize_logical_path(asset_ref);
    let Some(doc) = with_asset_doc(|doc| doc.cloned()) else {
        return level_session_changed_error(&requested, None);
    };
    if doc.logical_path != requested && doc.asset_id != asset_ref {
        return level_session_changed_error(&requested, Some(&doc));
    }
    let before_revision = match level_revision(&doc) {
        Ok(revision) => revision,
        Err(message) => return level_store_error(message),
    };
    if let Some(expected) = expected_revision {
        if expected != before_revision {
            return level_revision_conflict_error(expected, &before_revision);
        }
    }
    // Apply on a clone: a rejected command leaves the focused document
    // untouched (nothing is committed or logged).
    let mut next = doc.clone();
    let inverse = match apply(&mut next, &command) {
        Ok(inverse) => inverse,
        Err(error) => {
            return public_error_json(&AssetCommandPublicError::from_asset_error(&error));
        }
    };
    let after_revision = match level_revision(&next) {
        Ok(revision) => revision,
        Err(message) => return level_store_error(message),
    };
    if after_revision == before_revision {
        return level_error_json(serde_json::json!({
            "code": "effect_no_op",
            "message": format!(
                "{tool} made no change: the document is unchanged; nothing was committed"
            ),
        }));
    }
    let snapshot = if include_snapshot {
        match serde_json::to_value(&next) {
            Ok(state) => Some(state),
            Err(error) => {
                return level_store_error(format!("level state snapshot failed: {error}"));
            }
        }
    } else {
        None
    };
    let effect = effect(&next, &inverse);
    let committed = with_asset_doc_and_log_mut(|doc, log| {
        *doc = next.clone();
        log.record(&command, inverse.clone());
    });
    if committed.is_err() {
        return level_session_changed_error(&requested, None);
    }
    // Keep the active-path body cache coherent with the focused
    // document (same sync the historical tile wrappers perform).
    with_asset_body_cache_mut(|cache| {
        cache.insert(next.logical_path.clone(), next.clone());
    });
    let response_mode = if include_snapshot { "snapshot" } else { "delta" };
    let mut payload = serde_json::json!({
        "ok": true,
        "revision": after_revision,
        "asset_id": next.asset_id,
        "logical_path": next.logical_path,
        "delta": {
            "before_revision": before_revision,
            "after_revision": after_revision,
            "changed": changed,
        },
        "response_mode": response_mode,
    });
    if let (Some(map), Some(extra)) = (payload.as_object_mut(), effect.as_object()) {
        for (key, value) in extra {
            map.insert(key.clone(), value.clone());
        }
    }
    if let Some(state) = snapshot {
        payload["state"] = state;
    }
    payload.to_string()
}

/// TASK-796 native core of `level_studio_create_tile_layer`: the public
/// `asset.create_tile_layer` contract (TASK-564) on the focused asset
/// with the session + revision guards. Validation, next free order and
/// default 50×50 dimensions match the service.
#[allow(clippy::too_many_arguments)]
pub fn level_studio_create_tile_layer_inner(
    asset_ref: &str,
    layer_id: &str,
    name: &str,
    tileset_id: &str,
    grid_width: Option<u32>,
    grid_height: Option<u32>,
    expected_revision: Option<&str>,
    include_snapshot: bool,
) -> String {
    if layer_id.trim().is_empty() {
        return public_error_json(&AssetCommandPublicError::InvalidInput(
            "layer_id must not be empty".to_string(),
        ));
    }
    if tileset_id.trim().is_empty() {
        return public_error_json(&AssetCommandPublicError::InvalidInput(
            "tileset_id must not be empty".to_string(),
        ));
    }
    // Next free order across every layer kind, read from the focused
    // document exactly like the service computes it.
    let next_order = with_asset_doc(|doc| {
        doc.map(|doc| {
            doc.layers
                .iter()
                .map(|layer| match layer {
                    LevelLayer::SceneInstance(s) => s.order,
                    LevelLayer::Tile(t) => t.order,
                    LevelLayer::Auto(a) => a.order,
                    LevelLayer::IntGrid(i) => i.order,
                })
                .max()
                .map(|order| order + 1)
                .unwrap_or(0)
        })
    })
    .unwrap_or(0);
    let mut layer = TileLayer::with_dimensions(
        LayerId::new(layer_id),
        name.to_string(),
        TilesetId::new(tileset_id),
        grid_width.unwrap_or(50),
        grid_height.unwrap_or(50),
    );
    layer.order = next_order;
    let command = AssetCommand::CreateTileLayer { layer };
    let layer_id_owned = layer_id.to_string();
    run_level_mutation(
        "asset.create_tile_layer",
        asset_ref,
        expected_revision,
        include_snapshot,
        &["layers"],
        command,
        move |doc, _inverse| {
            let mut out = serde_json::json!({ "layer_id": layer_id_owned.as_str() });
            if let Some(layer) = find_tile_layer(doc, &layer_id_owned) {
                out["layer"] = tile_layer_summary(layer);
            }
            out
        },
    )
}

/// TASK-796 native core of `level_studio_paint_tile`: the public
/// `asset.paint_tile` contract on the focused asset with the session +
/// revision guards; the effect is the post-command cell.
#[allow(clippy::too_many_arguments)]
pub fn level_studio_paint_tile_inner(
    asset_ref: &str,
    layer_id: &str,
    x: i32,
    y: i32,
    tileset_id: &str,
    local_index: u32,
    expected_revision: Option<&str>,
    include_snapshot: bool,
) -> String {
    let command = AssetCommand::PaintTile {
        layer_id: LayerId::from(layer_id),
        x,
        y,
        old_tile: None,
        tileset_id: tileset_id.to_string(),
        local_index,
    };
    let layer_id_owned = layer_id.to_string();
    run_level_mutation(
        "asset.paint_tile",
        asset_ref,
        expected_revision,
        include_snapshot,
        &["tiles"],
        command,
        move |doc, _inverse| {
            let mut out = serde_json::json!({ "layer_id": layer_id_owned.as_str() });
            if let Some(layer) = find_tile_layer(doc, &layer_id_owned) {
                out["layer"] = tile_layer_summary(layer);
                if let Some(tile) = layer.get_tile(&TileCoord::new(x, y)) {
                    out["cell"] = serde_json::json!({
                        "layer_id": layer_id_owned.as_str(),
                        "x": x,
                        "y": y,
                        "tileset_id": tile.tileset_id,
                        "local_index": tile.local_index,
                    });
                }
            }
            out
        },
    )
}

/// TASK-796 native core of `level_studio_erase_tile`: the public
/// `asset.erase_tile` contract on the focused asset with the session +
/// revision guards; the effect is the erased cell (from the inverse).
pub fn level_studio_erase_tile_inner(
    asset_ref: &str,
    layer_id: &str,
    x: i32,
    y: i32,
    expected_revision: Option<&str>,
    include_snapshot: bool,
) -> String {
    let command = AssetCommand::EraseTile {
        layer_id: LayerId::from(layer_id),
        x,
        y,
        erased_tile: None,
    };
    let layer_id_owned = layer_id.to_string();
    run_level_mutation(
        "asset.erase_tile",
        asset_ref,
        expected_revision,
        include_snapshot,
        &["tiles"],
        command,
        move |doc, inverse| {
            let mut out = serde_json::json!({ "layer_id": layer_id_owned.as_str() });
            if let Some(layer) = find_tile_layer(doc, &layer_id_owned) {
                out["layer"] = tile_layer_summary(layer);
            }
            // EraseTile inverts to PaintTile carrying the erased TileRef.
            if let AssetCommand::PaintTile {
                tileset_id,
                local_index,
                ..
            } = inverse
            {
                out["cell"] = serde_json::json!({
                    "layer_id": layer_id_owned.as_str(),
                    "x": x,
                    "y": y,
                    "tileset_id": tileset_id,
                    "local_index": local_index,
                    "erased": true,
                });
            }
            out
        },
    )
}

/// TASK-796: read the focused graphic-session asset summary + revision.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn get_level_studio() -> String {
    get_level_studio_inner()
}

/// TASK-796: resolve an `asset.open` logical path to its catalog target.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn level_studio_open_target(logical_path: &str) -> String {
    level_studio_open_target_inner(logical_path)
}

/// TASK-796: guarded `asset.create_tile_layer` on the focused asset.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn level_studio_create_tile_layer(
    asset_ref: &str,
    layer_id: &str,
    name: &str,
    tileset_id: &str,
    grid_width: Option<u32>,
    grid_height: Option<u32>,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    level_studio_create_tile_layer_inner(
        asset_ref,
        layer_id,
        name,
        tileset_id,
        grid_width,
        grid_height,
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// TASK-796: guarded `asset.paint_tile` on the focused asset.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn level_studio_paint_tile(
    asset_ref: &str,
    layer_id: &str,
    x: i32,
    y: i32,
    tileset_id: &str,
    local_index: u32,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    level_studio_paint_tile_inner(
        asset_ref,
        layer_id,
        x,
        y,
        tileset_id,
        local_index,
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// TASK-796: guarded `asset.erase_tile` on the focused asset.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn level_studio_erase_tile(
    asset_ref: &str,
    layer_id: &str,
    x: i32,
    y: i32,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    level_studio_erase_tile_inner(
        asset_ref,
        layer_id,
        x,
        y,
        expected_revision.as_deref(),
        include_snapshot,
    )
}
