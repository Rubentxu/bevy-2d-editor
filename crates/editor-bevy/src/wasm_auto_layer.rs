//! HIGH-1 phase 3d: WASM exports for AutoLayer operations.
//!
//! Owns 8 functions: is_auto_layer_stale_wasm (read-only stale check),
//! regenerate_auto_layer_wasm (regen via dispatch_asset_command),
//! preview_auto_layer_wasm + regenerate_auto_layer_checked_wasm
//! (TASK-769 read-only preview and revision-checked apply), and
//! add/update/remove_auto_rule_wasm (rule mutations through the
//! AssetCommand surface + operation log).

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
use crate::asset_command::AssetCommand;
#[cfg(target_arch = "wasm32")]
use crate::asset_state::{with_asset_body_cache, with_asset_body_cache_mut, with_asset_log_mut};
#[cfg(target_arch = "wasm32")]
use crate::auto_layer::AutoLayerId;

/// Check if an AutoLayer's cached grid is stale — i.e., whether the source
/// TileLayer has been modified since the cache was last built.
///
/// Returns `true` if stale, `false` if the cache is up-to-date.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn is_auto_layer_stale_wasm(asset_ref: &str, layer_id: &str) -> Result<bool, JsValue> {
    use crate::scene_asset::LevelLayer;

    // Load from asset_body_cache
    let doc = with_asset_body_cache(|cache| cache.get(asset_ref).cloned())
        .ok_or_else(|| JsValue::from_str("Scene asset not found"))?;

    // Find the AutoLayer
    let auto_layer = doc
        .layers
        .iter()
        .find(|l| matches!(l, LevelLayer::Auto(al) if al.id.as_str() == layer_id))
        .ok_or_else(|| JsValue::from_str("AutoLayer not found"))?;

    let LevelLayer::Auto(al) = auto_layer else {
        return Err(JsValue::from_str("Layer is not an AutoLayer"));
    };

    // Find the source TileLayer
    let source_tl = doc
        .layers
        .iter()
        .find(
            |l| matches!(l, LevelLayer::Tile(tl) if tl.id.as_str() == al.source_layer_id.as_str()),
        )
        .ok_or_else(|| JsValue::from_str("Source TileLayer not found"))?;

    let LevelLayer::Tile(tl) = source_tl else {
        return Err(JsValue::from_str("Source layer is not a TileLayer"));
    };

    Ok(al.source_generation != tl.generation)
}

/// Preview regenerating an AutoLayer without mutating anything (TASK-769).
///
/// Read-only: computes the would-be cached grid through the same Rust core
/// as regeneration, diffs it against the current cache and reports the
/// affected cells plus the input (source) grid and the source generation
/// revision token. Cancelling a preview is therefore a pure frontend
/// discard — nothing was ever written.
///
/// Returns JSON: `{source_generation, result, input, grid_width,
/// grid_height, affected:[{coord:{x,y}, before, after, rule_index}]}`.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn preview_auto_layer_wasm(asset_ref: &str, layer_id: &str) -> Result<String, JsValue> {
    use crate::auto_layer::preview as preview_auto_layer;
    use crate::scene_asset::LevelLayer;

    let doc = with_asset_body_cache(|cache| cache.get(asset_ref).cloned())
        .ok_or_else(|| JsValue::from_str("Scene asset not found"))?;

    let auto_layer = doc
        .layers
        .iter()
        .find(|l| matches!(l, LevelLayer::Auto(al) if al.id.as_str() == layer_id))
        .ok_or_else(|| JsValue::from_str("AutoLayer not found"))?;
    let LevelLayer::Auto(al) = auto_layer else {
        return Err(JsValue::from_str("Layer is not an AutoLayer"));
    };
    let al = al.clone();

    let source_tl = doc
        .layers
        .iter()
        .find(|l| matches!(l, LevelLayer::Tile(tl) if tl.id.as_str() == al.source_layer_id.as_str()))
        .ok_or_else(|| JsValue::from_str("Source TileLayer not found"))?;
    let LevelLayer::Tile(tl) = source_tl else {
        return Err(JsValue::from_str("Source layer is not a TileLayer"));
    };
    let tl = tl.clone();

    let p = preview_auto_layer(&al, &tl);
    let affected: Vec<serde_json::Value> = p
        .affected
        .iter()
        .map(|c| {
            serde_json::json!({
                "coord": { "x": c.coord.x, "y": c.coord.y },
                "before": c.before,
                "after": c.after,
                "rule_index": c.rule_index,
            })
        })
        .collect();
    let payload = serde_json::json!({
        "source_generation": p.source_generation,
        "result": p.result,
        "input": tl.grid,
        "grid_width": tl.grid_width,
        "grid_height": tl.grid_height,
        "affected": affected,
    });
    Ok(payload.to_string())
}

/// Regenerate an AutoLayer's cached tile grid from its source TileLayer.
///
/// Routes through `dispatch_asset_command` so the operation is recorded in the
/// asset operation log for undo/redo.
///
/// Returns the updated SceneAssetDocument JSON on success.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn regenerate_auto_layer_wasm(asset_ref: &str, layer_id: &str) -> Result<String, JsValue> {
    regenerate_inner(asset_ref, layer_id, None)
}

/// Regenerate only if the source layer is still at the previewed revision
/// (TASK-769, AC3). When the source generation moved since the preview
/// was computed this fails with a preview-conflict error and writes
/// nothing; otherwise it behaves exactly like
/// [`regenerate_auto_layer_wasm`].
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn regenerate_auto_layer_checked_wasm(
    asset_ref: &str,
    layer_id: &str,
    expected_source_generation: u64,
) -> Result<String, JsValue> {
    regenerate_inner(asset_ref, layer_id, Some(expected_source_generation))
}

#[cfg(target_arch = "wasm32")]
fn regenerate_inner(
    asset_ref: &str,
    layer_id: &str,
    expected_source_generation: Option<u64>,
) -> Result<String, JsValue> {
    use crate::scene_asset::{LayerId, LevelLayer};

    // Load the doc from cache to find the AutoLayer
    let doc_for_layer = with_asset_body_cache(|cache| cache.get(asset_ref).cloned())
        .ok_or_else(|| JsValue::from_str("Scene asset not found"))?;

    // Find AutoLayer and capture old cached/source_generation for the command
    let (old_cached, old_source_generation, source_layer_id) = match doc_for_layer
        .layers
        .iter()
        .find(|l| matches!(l, LevelLayer::Auto(al) if al.id.as_str() == layer_id))
    {
        Some(LevelLayer::Auto(al)) => (
            al.cached.clone(),
            al.source_generation,
            al.source_layer_id.clone(),
        ),
        _ => return Err(JsValue::from_str("AutoLayer not found")),
    };

    // TASK-769 (AC3): revision check for preview-apply. The generation is
    // read from the same cached document regeneration would use, so a
    // conflict rejects before any dispatch or mutation.
    if let Some(expected) = expected_source_generation {
        let actual = doc_for_layer
            .layers
            .iter()
            .find(|l| matches!(l, LevelLayer::Tile(tl) if tl.id.as_str() == source_layer_id.as_str()))
            .and_then(|l| match l {
                LevelLayer::Tile(tl) => Some(tl.generation),
                _ => None,
            })
            .ok_or_else(|| JsValue::from_str("Source TileLayer not found"))?;
        if actual != expected {
            return Err(JsValue::from_str(&format!(
                "preview conflict: source layer changed since preview (expected generation {}, found {}); re-preview before applying",
                expected, actual
            )));
        }
    }

    // Build the RegenerateAutoLayer command
    let cmd = AssetCommand::RegenerateAutoLayer {
        layer_id: LayerId::new(layer_id.to_string()),
        old_cached,
        old_source_generation,
    };
    let cmd_json = serde_json::to_string(&cmd)
        .map_err(|e| JsValue::from_str(&format!("Failed to serialize command: {}", e)))?;

    // Route through dispatch_asset_command for operation log recording
    super::dispatch_asset_command(&cmd_json)?;

    // Fetch the updated doc and sync to asset_body_cache and the focused
    // asset (H2.4: both live on `EditorSession.active_asset` /
    // `EditorSession.asset_states[_active]`).
    let updated_doc = crate::asset_state::with_asset_doc(|doc_opt| {
        // E0382/lifetime fix: clone the owned value out of the borrow
        // (the closure's &SceneAssetDocument only lives for the call;
        // we need an owned SceneAssetDocument that outlives the closure).
        // SceneAssetDocument is Clone but not Copy, so use .map(|d| d.clone())
        // instead of .cloned().
        doc_opt.map(|d| d.clone())
    })
    .ok_or_else(|| JsValue::from_str("No asset open — asset doc was not set"))?;

    // Update asset_body_cache
    with_asset_body_cache_mut(|cache| {
        cache.insert(asset_ref.to_string(), updated_doc.clone());
    });

    // Sync the focused asset via set_asset_document_wasm
    let updated_json = serde_json::to_string(&updated_doc)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))?;
    super::set_asset_document_wasm(&updated_json)?;

    Ok(updated_json)
}

/// Add an AutoRule to an AutoLayer.
///
/// MED-8: routes through the AssetCommand surface so undo/redo captures
/// the inverse (RemoveAutoRule at the appended index).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn add_auto_rule_wasm(
    asset_ref: &str,
    layer_id: &str,
    rule_json: &str,
) -> Result<String, JsValue> {
    use crate::auto_layer::AutoRule;

    let rule: AutoRule = serde_json::from_str(rule_json)
        .map_err(|e| JsValue::from_str(&format!("Invalid rule JSON: {}", e)))?;

    let mut doc = with_asset_body_cache(|cache| cache.get(asset_ref).cloned())
        .ok_or_else(|| JsValue::from_str("Scene asset not found"))?;

    let cmd = AssetCommand::AddAutoRule {
        layer_id: AutoLayerId::from(layer_id),
        rule: rule.clone(),
    };
    let inverse = crate::asset_command::apply(&mut doc, &cmd)
        .map_err(|e| JsValue::from_str(&format!("add_auto_rule failed: {}", e)))?;
    // Record in the asset operation log so undo removes the added rule.
    with_asset_log_mut(|log| {
        log.record(&cmd, inverse);
    });

    with_asset_body_cache_mut(|cache| {
        cache.insert(asset_ref.to_string(), doc.clone());
    });
    let doc_json = serde_json::to_string(&doc)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))?;
    super::set_asset_document_wasm(&doc_json)?;
    Ok(doc_json)
}

/// Update an AutoRule in an AutoLayer at the given index.
///
/// MED-8: routes through the AssetCommand surface.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn update_auto_rule_wasm(
    asset_ref: &str,
    layer_id: &str,
    rule_index: usize,
    rule_json: &str,
) -> Result<String, JsValue> {
    use crate::auto_layer::AutoRule;

    let new_rule: AutoRule = serde_json::from_str(rule_json)
        .map_err(|e| JsValue::from_str(&format!("Invalid rule JSON: {}", e)))?;

    let mut doc = with_asset_body_cache(|cache| cache.get(asset_ref).cloned())
        .ok_or_else(|| JsValue::from_str("Scene asset not found"))?;

    let cmd = AssetCommand::UpdateAutoRule {
        layer_id: AutoLayerId::from(layer_id),
        index: rule_index,
        old_rule: None,
        new_rule: new_rule.clone(),
    };
    let inverse = crate::asset_command::apply(&mut doc, &cmd)
        .map_err(|e| JsValue::from_str(&format!("update_auto_rule failed: {}", e)))?;
    // Record in the asset operation log so undo restores the old rule.
    with_asset_log_mut(|log| {
        log.record(&cmd, inverse);
    });

    with_asset_body_cache_mut(|cache| {
        cache.insert(asset_ref.to_string(), doc.clone());
    });
    let doc_json = serde_json::to_string(&doc)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))?;
    super::set_asset_document_wasm(&doc_json)?;
    Ok(doc_json)
}

/// Remove an AutoRule from an AutoLayer at the given index.
///
/// MED-8: routes through the AssetCommand surface.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn remove_auto_rule_wasm(
    asset_ref: &str,
    layer_id: &str,
    rule_index: usize,
) -> Result<String, JsValue> {
    let mut doc = with_asset_body_cache(|cache| cache.get(asset_ref).cloned())
        .ok_or_else(|| JsValue::from_str("Scene asset not found"))?;

    let cmd = AssetCommand::RemoveAutoRule {
        layer_id: AutoLayerId::from(layer_id),
        index: rule_index,
        removed_rule: None,
    };
    let inverse = crate::asset_command::apply(&mut doc, &cmd)
        .map_err(|e| JsValue::from_str(&format!("remove_auto_rule failed: {}", e)))?;
    // Record in the asset operation log so undo restores the removed rule.
    with_asset_log_mut(|log| {
        log.record(&cmd, inverse);
    });

    with_asset_body_cache_mut(|cache| {
        cache.insert(asset_ref.to_string(), doc.clone());
    });
    let doc_json = serde_json::to_string(&doc)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))?;
    super::set_asset_document_wasm(&doc_json)?;
    Ok(doc_json)
}
