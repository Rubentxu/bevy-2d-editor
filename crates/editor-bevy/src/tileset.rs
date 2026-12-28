//! Tileset types for the Bevy 2D Editor level design tools.
//!
//! PR2 refactoring: pure types moved to editor_model::tileset.
//! This module is now a thin re-export wrapper, plus the OPFS
//! persistence cores owned here since TASK-731 (R26 b32): the
//! `editor-bevy` root keeps only the `#[wasm_bindgen]` wrappers.

pub use editor_model::tileset::{
    AsepriteFrame, AsepriteMetadata, AsepriteSlice, AsepriteTag, TileCoord, TileGrid, TileRef,
    TilesetAsset, TilesetId, TilesetManager, TilesetMetadata,
};

// ─────────────────────────────────────────────────────────────────────────────
// Pure cores (TASK-731, R26 b32)
//
// The typed-string core of the tileset persistence surface: parsing,
// id validation and serialization, with the historical error texts.
// The `#[cfg(target_arch = "wasm32")]` OPFS workflows below compose
// these cores with the `crate::js_*` ProjectStore port.
// ─────────────────────────────────────────────────────────────────────────────

/// Parse a `TilesetAsset` from its JSON shape (`{metadata: {...}}`).
/// Flat objects without `metadata` are rejected by the parse.
pub fn parse_tileset_asset(tileset_json: &str) -> Result<TilesetAsset, String> {
    serde_json::from_str(tileset_json).map_err(|e| format!("Parse error: {}", e))
}

/// A tileset id must be non-empty to resolve an OPFS path.
pub fn validate_tileset_id(id: &str) -> Result<(), String> {
    if id.is_empty() {
        return Err("Tileset id cannot be empty".to_string());
    }
    Ok(())
}

/// Serialize a `TilesetAsset` back to its JSON shape.
pub fn tileset_asset_json(tileset: &TilesetAsset) -> Result<String, String> {
    serde_json::to_string(tileset).map_err(|e| format!("Serialization error: {}", e))
}

// ─────────────────────────────────────────────────────────────────────────────
// OPFS persistence workflows (TASK-731, R26 b32) — moved from the
// `editor-bevy` root. Bodies, error strings and serialization are
// unchanged; only crate paths were qualified and the pure steps now
// go through the cores above. The root keeps the `#[wasm_bindgen]`
// wrappers with the historical signatures.
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsValue;

/// Save a TilesetAsset to OPFS at `tilesets/<id>.tileset.json`.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn save_tileset_file(tileset_json: &str) -> Result<String, JsValue> {
    let tileset = parse_tileset_asset(tileset_json).map_err(|e| JsValue::from_str(&e))?;

    validate_tileset_id(tileset.metadata.id.as_str()).map_err(|e| JsValue::from_str(&e))?;

    let path = crate::persistence::tileset_path(tileset.metadata.id.as_str());
    let json = tileset_asset_json(&tileset).map_err(|e| JsValue::from_str(&e))?;

    crate::js_save_file(&path, &json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    Ok(path)
}

/// Load a TilesetAsset from OPFS by tileset ID.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn load_tileset_file(id: &str) -> Result<String, JsValue> {
    validate_tileset_id(id).map_err(|e| JsValue::from_str(&e))?;

    let path = crate::persistence::tileset_path(id);

    let json_str = crate::js_load_file(&path)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    let tileset = parse_tileset_asset(&json_str).map_err(|e| JsValue::from_str(&e))?;

    tileset_asset_json(&tileset).map_err(|e| JsValue::from_str(&e))
}

/// Delete a TilesetAsset from OPFS by tileset ID.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn delete_tileset_file(id: &str) -> Result<(), JsValue> {
    validate_tileset_id(id).map_err(|e| JsValue::from_str(&e))?;

    let path = crate::persistence::tileset_path(id);
    crate::js_delete_file(&path)
        .await
        .map_err(|e| JsValue::from_str(&e))?;
    Ok(())
}

/// List all tilesets in the `tilesets/` directory.
/// Returns a JSON array of TilesetMetadata objects.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn list_tileset_metadata() -> Result<String, JsValue> {
    let dir = crate::persistence::TILESETS_DIR;
    let files = crate::js_list_files(dir)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    let mut tilesets: Vec<TilesetMetadata> = Vec::new();

    for file in files {
        // Only process .tileset.json files
        if !file.ends_with(".tileset.json") {
            continue;
        }
        let path = listed_tileset_path(&file);
        match crate::js_load_file(&path).await {
            Ok(json_str) => {
                if let Ok(tileset) = parse_tileset_asset(&json_str) {
                    tilesets.push(tileset.metadata);
                }
                // Skip invalid tileset files
            }
            Err(_) => {
                // Skip files that can't be read
            }
        }
    }

    serde_json::to_string(&tilesets)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

/// Resolve the load path for a file listed under the tilesets directory.
///
/// `js_list_files` (via `store.list(prefix)`) returns full store paths
/// (`tilesets/<id>.tileset.json`), not bare filenames, so a listed path
/// that already carries the `tilesets/` prefix is used verbatim;
/// rebuilding `tilesets/<listed>` would double the prefix and every
/// load would miss. A bare filename (no prefix) gets the directory
/// prefix prepended.
pub(crate) fn listed_tileset_path(file: &str) -> String {
    let prefix = format!("{}/", crate::persistence::TILESETS_DIR);
    if file.starts_with(&prefix) {
        file.to_string()
    } else {
        format!("{}/{}", crate::persistence::TILESETS_DIR, file)
    }
}

#[cfg(test)]
mod tileset_list_path_tests {
    use super::listed_tileset_path;

    /// TASK-75 regression: `store.list()` returns full store paths, so
    /// listing must not rebuild `tilesets/<listed>` (the old code
    /// produced `tilesets/tilesets/<id>.tileset.json` and listed
    /// nothing).
    #[test]
    fn listed_tileset_full_store_path_is_used_verbatim() {
        assert_eq!(
            listed_tileset_path("tilesets/t75-grass.tileset.json"),
            "tilesets/t75-grass.tileset.json"
        );
    }

    #[test]
    fn listed_tileset_bare_filename_gets_dir_prefix() {
        assert_eq!(
            listed_tileset_path("t75-grass.tileset.json"),
            "tilesets/t75-grass.tileset.json"
        );
    }

    /// TASK-75 contract: `save_tileset` deserializes `TilesetAsset`
    /// (`{metadata: {...}}`); the frontend service must send that shape
    /// (flat objects without `metadata` are rejected by the parse).
    #[test]
    fn tileset_asset_contract_shape_parses_and_flat_shape_is_rejected() {
        let contractual = r#"{"metadata":{"id":"t75-grass","name":"t75-grass","image_ref":"assets/tilesets/grass.png","tile_width":16,"tile_height":16,"columns":16,"spacing":0,"created_at":"2026-01-01T00:00:00Z"}}"#;
        let parsed: crate::tileset::TilesetAsset =
            serde_json::from_str(contractual).expect("contractual TilesetAsset JSON must parse");
        assert_eq!(parsed.metadata.id.as_str(), "t75-grass");
        assert_eq!(parsed.metadata.name, "t75-grass");
        assert_eq!(parsed.metadata.tile_width, 16);
        assert_eq!(parsed.metadata.created_at, "2026-01-01T00:00:00Z");

        let flat = r#"{"name":"t75-grass","image_ref":"assets/tilesets/grass.png","tile_width":16,"tile_height":16,"columns":16,"spacing":0}"#;
        assert!(
            serde_json::from_str::<crate::tileset::TilesetAsset>(flat).is_err(),
            "flat shape without metadata must be rejected"
        );
    }
}
