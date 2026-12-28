//! Launch construction seam (TASK-677; scoped by TASK-739):
//! the flat scene-asset conversion and projection diagnostics
//! `runtime.launch` builds its runner world from. Change
//! reason: launch materialization shape.

use serde_json::{Value, json};

use editor_model::SceneDocument;
use editor_model::scene_asset::{SceneAssetDocument, SceneAssetEntity, SceneAssetRole};

/// TASK-677: the flat `SceneDocument` → `SceneAssetDocument`
/// conversion `runtime.launch` has always built (authored
/// entities only; no layers, relationships or instances).
/// Kept as one helper so the launched asset and the
/// scene-path fallback of the instance resolver share the
/// exact same shape.
pub(super) fn flat_scene_asset(doc: &SceneDocument, path: &str) -> SceneAssetDocument {
    let entities: Vec<SceneAssetEntity> = doc
        .entities
        .iter()
        .map(|e| SceneAssetEntity {
            local_id: editor_model::ids::SceneAssetLocalId::new(e.id.to_string()),
            local_path: e.id.to_string(),
            name: e.name.clone(),
            components: e.components.clone(),
            extension_data: Default::default(),
        })
        .collect();
    SceneAssetDocument {
        asset_id: doc.scene_id.clone(),
        logical_path: path.to_string(),
        role: SceneAssetRole::Level,
        version: 1,
        entities,
        relationships: Vec::new(),
        exposed_properties: Vec::new(),
        metadata: Default::default(),
        layers: Vec::new(),
        extension_data: Default::default(),
    }
}

/// TASK-677: world name of one projected preview entity — its
/// `editor.Name` component when authored, else its asset-local
/// id (the same fallback the loaders use).
pub(super) fn projected_entity_name(preview: &crate::instance_projection::PreviewEntity) -> String {
    preview
        .component_values
        .iter()
        .find(|c| c.type_id.to_string() == "editor.Name")
        .and_then(|c| c.values.get("name"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| preview.local_id.as_str().to_string())
}

/// TASK-677: one incomplete-projection diagnostic in wire
/// shape, reusing the preview diagnostic's own cause code,
/// detail and warning message.
pub(super) fn instance_diagnostic_json(
    diagnostic: &crate::instance_projection::InstanceProjectionDiagnostic,
) -> Value {
    json!({
        "instance_id": diagnostic.instance_id.as_str(),
        "asset_ref": diagnostic.asset_ref,
        "local_id": diagnostic.local_id.as_ref().map(|l| l.as_str()),
        "code": diagnostic.cause.code(),
        "detail": diagnostic.cause.detail(),
        "message": diagnostic.warning_message(),
    })
}

pub(super) fn layer_kind_name(layer: &editor_model::scene_asset::LevelLayer) -> &'static str {
    match layer {
        editor_model::scene_asset::LevelLayer::SceneInstance(_) => "scene_instance",
        editor_model::scene_asset::LevelLayer::Tile(_) => "tile",
        editor_model::scene_asset::LevelLayer::Auto(_) => "auto",
        editor_model::scene_asset::LevelLayer::IntGrid(_) => "int_grid",
    }
}
