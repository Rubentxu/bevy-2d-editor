//! HIGH-1 phase 3d: WASM exports for Scene Instance Layer operations.
//!
//! Owns 3 functions: list/create/delete SceneInstanceLayer entries on
//! a SceneAssetDocument. All operate on a JSON document and return the
//! updated JSON (caller is responsible for persisting via set_asset_document).

use wasm_bindgen::prelude::*;

use crate::scene_asset::{
    LevelLayer, SceneAssetDocument, SceneInstanceLayer, SceneInstanceLayerKind,
};
use editor_model::ids::LayerId;

/// Parse the asset JSON once; helper to reduce boilerplate across the 3 fns.
fn parse_asset_doc(asset_json: &str) -> Result<SceneAssetDocument, JsValue> {
    serde_json::from_str(asset_json)
        .map_err(|e| JsValue::from_str(&format!("Invalid asset JSON: {}", e)))
}

/// Build the list-affordance summaries for every level layer in `doc`.
///
/// TASK-98: Tile, Auto and IntGrid layers are included alongside Scene
/// Instance layers so the AssetAuthoringView Layers panel can render a
/// row for every layer in the document. Scene Instance rows keep the
/// historical `{ id, name, kind, order, instances_count }` shape (with
/// `kind` = the SceneInstanceLayerKind). Tile/Auto/IntGrid rows carry
/// `kind` = `"tile"` / `"auto"` / `"int_grid"`, `instances_count` mirrored
/// by `tile_count` (painted tiles, cached tiles or IntGrid cells), and
/// their backend-specific detail (`tileset_id`, grid size, source layer).
fn list_layer_summaries(doc: &SceneAssetDocument) -> Vec<serde_json::Value> {
    let mut out: Vec<serde_json::Value> = Vec::with_capacity(doc.layers.len());
    for layer in &doc.layers {
        match layer {
            LevelLayer::SceneInstance(scene_layer) => {
                out.push(serde_json::json!({
                    "id": scene_layer.id.as_str(),
                    "name": scene_layer.name,
                    "kind": scene_layer.kind,
                    "order": scene_layer.order,
                    "instances_count": scene_layer.instances.len(),
                }));
            }
            LevelLayer::Tile(tile_layer) => {
                out.push(serde_json::json!({
                    "id": tile_layer.id.as_str(),
                    "name": tile_layer.name,
                    "kind": "tile",
                    "order": tile_layer.order,
                    "instances_count": tile_layer.grid.len(),
                    "tile_count": tile_layer.grid.len(),
                    "tileset_id": tile_layer.tileset_id.as_str(),
                    "grid_width": tile_layer.grid_width,
                    "grid_height": tile_layer.grid_height,
                }));
            }
            LevelLayer::Auto(auto_layer) => {
                out.push(serde_json::json!({
                    "id": auto_layer.id.as_str(),
                    "name": auto_layer.name,
                    "kind": "auto",
                    "order": auto_layer.order,
                    "instances_count": auto_layer.cached.len(),
                    "tile_count": auto_layer.cached.len(),
                    "tileset_id": auto_layer.tileset_id.as_str(),
                    "source_layer_id": auto_layer.source_layer_id.as_str(),
                }));
            }
            LevelLayer::IntGrid(int_grid_layer) => {
                out.push(serde_json::json!({
                    "id": int_grid_layer.id.as_str(),
                    "name": int_grid_layer.name,
                    "kind": "int_grid",
                    "order": int_grid_layer.order,
                    "instances_count": int_grid_layer.values.len(),
                    "tile_count": int_grid_layer.values.len(),
                }));
            }
        }
    }
    out
}

/// List Scene Instance Layers of a Scene Asset document.
///
/// Returns a JSON array of `{ id, name, kind, order, instances_count }`,
/// omitting the `instances` vector for brevity at this level. Tile, Auto
/// and IntGrid layers are included too (see `list_layer_summaries`).
#[wasm_bindgen]
pub fn list_scene_instance_layers_wasm(asset_json: &str) -> Result<String, JsValue> {
    let doc: SceneAssetDocument = parse_asset_doc(asset_json)?;
    let out = list_layer_summaries(&doc);
    serde_json::to_string(&out)
        .map_err(|e| JsValue::from_str(&format!("Failed to serialize layers: {}", e)))
}

/// Create a new Scene Instance Layer in the asset document and return the
/// updated asset JSON. Rejects unknown `kind` values.
#[wasm_bindgen]
pub fn create_scene_instance_layer_wasm(
    asset_json: &str,
    name: &str,
    kind: &str,
) -> Result<String, JsValue> {
    let mut doc: SceneAssetDocument = parse_asset_doc(asset_json)?;

    // Parse kind
    let parsed_kind: SceneInstanceLayerKind = match kind {
        "actors" => SceneInstanceLayerKind::Actors,
        "props" => SceneInstanceLayerKind::Props,
        "spawns" => SceneInstanceLayerKind::Spawns,
        "triggers" => SceneInstanceLayerKind::Triggers,
        "collision" => SceneInstanceLayerKind::Collision,
        "custom" => SceneInstanceLayerKind::Custom,
        other => {
            return Err(JsValue::from_str(&format!(
                "Unknown layer kind '{}'. Allowed: actors, props, spawns, triggers, collision, custom",
                other
            )));
        }
    };

    // Generate a stable layer id.
    let now = crate::time::now_nanos();
    let new_id = LayerId::new(format!("lyr_{:x}", now));

    // Compute next order = max(order) + 1, falling back to 0. Every
    // layer kind counts (TASK-98: tile/auto/int_grid orders share the
    // same z-order space now that the list API returns them too).
    let next_order = doc
        .layers
        .iter()
        .filter_map(|l| match l {
            LevelLayer::SceneInstance(s) => Some(s.order),
            LevelLayer::Tile(t) => Some(t.order),
            LevelLayer::Auto(a) => Some(a.order),
            LevelLayer::IntGrid(i) => Some(i.order),
        })
        .max()
        .map(|o| o + 1)
        .unwrap_or(0);

    doc.layers
        .push(LevelLayer::SceneInstance(SceneInstanceLayer {
            id: new_id,
            name: name.to_string(),
            kind: parsed_kind,
            order: next_order,
            instances: Vec::new(),
        }));

    serde_json::to_string(&doc)
        .map_err(|e| JsValue::from_str(&format!("Failed to serialize asset: {}", e)))
}

/// Delete a Scene Instance Layer by id and return the updated asset JSON.
/// If the layer id is unknown, the asset is returned unchanged.
#[wasm_bindgen]
pub fn delete_scene_instance_layer_wasm(
    asset_json: &str,
    layer_id: &str,
) -> Result<String, JsValue> {
    let mut doc: SceneAssetDocument = parse_asset_doc(asset_json)?;
    let before = doc.layers.len();
    doc.layers.retain(|l| match l {
        LevelLayer::SceneInstance(s) => s.id.as_str() != layer_id,
        _ => true,
    });
    if doc.layers.len() == before {
        // Unknown id is a no-op; return current asset.
        // Doc comment in spec: "Delete unknown layer is a no-op".
    }
    serde_json::to_string(&doc)
        .map_err(|e| JsValue::from_str(&format!("Failed to serialize asset: {}", e)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_model::auto_layer::AutoLayer;
    use editor_model::ids::LayerId;
    use editor_model::int_grid::IntGridLayer;
    use editor_model::scene_asset::{SceneAssetMetadata, SceneAssetRole};
    use editor_model::tile_layer::TileLayer;
    use editor_model::tileset::{TileCoord, TileRef, TilesetId};
    use std::collections::BTreeMap;

    fn level_doc_with_layers(layers: Vec<LevelLayer>) -> SceneAssetDocument {
        SceneAssetDocument {
            asset_id: "lvl_task98".to_string(),
            logical_path: "levels/task98".to_string(),
            role: SceneAssetRole::Level,
            version: 1,
            entities: vec![],
            relationships: vec![],
            exposed_properties: vec![],
            metadata: SceneAssetMetadata::default(),
            layers,
            extension_data: BTreeMap::new(),
        }
    }

    #[test]
    fn wasm_layer_list_includes_tile_layer_with_type_and_count() {
        let mut tile = TileLayer::new(
            LayerId::new("lyr_tile1".to_string()),
            "Ground".to_string(),
            TilesetId::new("ts_grass".to_string()),
        );
        tile.order = 3;
        tile.paint_tile(
            TileCoord::new(2, 1),
            TileRef {
                tileset_id: "ts_grass".to_string(),
                local_index: 0,
            },
        );
        let doc = level_doc_with_layers(vec![LevelLayer::Tile(tile)]);

        let out = list_layer_summaries(&doc);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["id"], "lyr_tile1");
        assert_eq!(out[0]["name"], "Ground");
        assert_eq!(out[0]["kind"], "tile");
        assert_eq!(out[0]["order"], 3);
        assert_eq!(out[0]["instances_count"], 1);
        assert_eq!(out[0]["tile_count"], 1);
        assert_eq!(out[0]["tileset_id"], "ts_grass");
    }

    #[test]
    fn wasm_layer_list_includes_auto_and_int_grid_and_keeps_scene_rows() {
        let scene = SceneInstanceLayer {
            id: LayerId::new("lyr_scene1".to_string()),
            name: "Actors".to_string(),
            kind: SceneInstanceLayerKind::Actors,
            order: 0,
            instances: vec![],
        };
        let auto = AutoLayer {
            id: LayerId::new("lyr_auto1".to_string()),
            name: "AutoGround".to_string(),
            order: 4,
            source_layer_id: LayerId::new("lyr_tile1".to_string()),
            tileset_id: TilesetId::new("ts_grass".to_string()),
            rules: vec![],
            cached: Default::default(),
            source_generation: 0,
        };
        let mut int_grid =
            IntGridLayer::new(LayerId::new("lyr_ig1".to_string()), "Collision".to_string());
        int_grid.order = 5;
        int_grid.paint_cell(0, 0, 1, Some("solid".to_string()));
        let doc = level_doc_with_layers(vec![
            LevelLayer::SceneInstance(scene),
            LevelLayer::Auto(auto),
            LevelLayer::IntGrid(int_grid),
        ]);

        let out = list_layer_summaries(&doc);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0]["kind"], "actors");
        assert_eq!(out[0]["instances_count"], 0);
        assert_eq!(out[1]["kind"], "auto");
        assert_eq!(out[1]["source_layer_id"], "lyr_tile1");
        assert_eq!(out[1]["tile_count"], 0);
        assert_eq!(out[2]["kind"], "int_grid");
        assert_eq!(out[2]["tile_count"], 1);
    }

    /// TASK-117: the exact JSON shapes the TilesetPanel GUI sends for
    /// `auto` and `int_grid` creation (document-mutation path reused
    /// from TASK-96) must parse into `LevelLayer::Auto` /
    /// `LevelLayer::IntGrid` and surface in the list summaries. This
    /// guards the frontend payload contract without any new backend
    /// create command.
    #[test]
    fn frontend_auto_and_int_grid_payloads_parse_and_list() {
        let doc_json = r#"{
            "asset_id": "lvl_task117",
            "logical_path": "levels/task117",
            "role": "level",
            "version": 1,
            "entities": [],
            "metadata": {},
            "layers": [
                {
                    "kind": "tile",
                    "id": "tile_abc",
                    "name": "Ground-t117",
                    "tileset_id": "ts_grass",
                    "grid": {},
                    "order": 0,
                    "generation": 0,
                    "grid_width": 50,
                    "grid_height": 50
                },
                {
                    "kind": "auto",
                    "id": "auto_xyz",
                    "name": "Auto-t117",
                    "order": 1,
                    "source_layer_id": "tile_abc",
                    "tileset_id": "ts_grass",
                    "rules": [],
                    "cached": {},
                    "source_generation": 0
                },
                {
                    "kind": "int_grid",
                    "id": "intgrid_xyz",
                    "name": "Collision-t117",
                    "order": 2,
                    "schema_kind": { "kind": "values" },
                    "values": {},
                    "generation": 0,
                    "grid_width": 50,
                    "grid_height": 50
                }
            ]
        }"#;
        let doc = parse_asset_doc(doc_json).expect("frontend payloads must parse");
        assert_eq!(doc.layers.len(), 3);
        match &doc.layers[1] {
            LevelLayer::Auto(al) => {
                assert_eq!(al.id.as_str(), "auto_xyz");
                assert_eq!(al.source_layer_id.as_str(), "tile_abc");
                assert_eq!(al.tileset_id.as_str(), "ts_grass");
                assert!(al.rules.is_empty());
            }
            other => panic!("expected LevelLayer::Auto, got {other:?}"),
        }
        match &doc.layers[2] {
            LevelLayer::IntGrid(ig) => {
                assert_eq!(ig.id.as_str(), "intgrid_xyz");
                assert_eq!(
                    ig.schema_kind,
                    editor_model::int_grid::IntGridSchemaKind::Values
                );
                assert!(ig.values.is_empty());
                assert_eq!(ig.grid_width, 50);
                assert_eq!(ig.grid_height, 50);
            }
            other => panic!("expected LevelLayer::IntGrid, got {other:?}"),
        }

        let out = list_layer_summaries(&doc);
        assert_eq!(out.len(), 3);
        assert_eq!(out[1]["kind"], "auto");
        assert_eq!(out[1]["source_layer_id"], "tile_abc");
        assert_eq!(out[1]["tileset_id"], "ts_grass");
        assert_eq!(out[2]["kind"], "int_grid");
        assert_eq!(out[2]["tile_count"], 0);

        // Round-trip: re-serializing the parsed document must keep the
        // auto/int_grid tags so a save + reload preserves the layers.
        let serialized = serde_json::to_string(&doc).unwrap();
        let reparsed = parse_asset_doc(&serialized).unwrap();
        assert_eq!(reparsed.layers.len(), 3);
        assert!(matches!(reparsed.layers[1], LevelLayer::Auto(_)));
        assert!(matches!(reparsed.layers[2], LevelLayer::IntGrid(_)));
    }

    #[test]
    fn wasm_layer_list_empty_document_returns_empty_array() {
        let doc = level_doc_with_layers(vec![]);
        assert!(list_layer_summaries(&doc).is_empty());
    }
}
