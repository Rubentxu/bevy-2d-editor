//! TASK-142 (D137-H) — importer approval materializes new scene assets.
//!
//! The built-in importers emit `AssetCommand::AddComponent` ops with
//! `type_id = "editor.LevelDocument"` whose `values.document` is the full
//! serialized `SceneAssetDocument` to create. Approval must turn that
//! payload into a catalogued project asset (body file + catalog entry +
//! `project.json`), mirroring `create_scene_asset` — previously the
//! approval path parsed those ops as scene `Command`s and failed with
//! "missing field `entity_id`", leaving the asset uncreated.

#[path = "support/mod.rs"]
mod support;

use editor_bevy::asset_state::{with_asset_body_cache, with_asset_catalog};
use editor_bevy::scene_asset::{SceneAssetDocument, SceneAssetRole};
use editor_model::ports::{ProjectStore, StoreEntry, StoreError};
use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

/// Minimal in-memory `ProjectStore` for native materialization tests.
#[derive(Default)]
struct MapStore {
    files: Mutex<HashMap<String, Vec<u8>>>,
}

impl MapStore {
    fn get(&self, path: &str) -> Option<Vec<u8>> {
        self.files.lock().unwrap().get(path).cloned()
    }
}

impl ProjectStore for MapStore {
    fn list(&self, _prefix: &str) -> Result<Vec<StoreEntry>, StoreError> {
        Ok(vec![])
    }
    fn read(&self, path: &str) -> Result<Vec<u8>, StoreError> {
        self.files
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .ok_or_else(|| StoreError::NotFound(path.to_string()))
    }
    fn write(&self, path: &str, bytes: &[u8], _atomic: bool) -> Result<(), StoreError> {
        self.files
            .lock()
            .unwrap()
            .insert(path.to_string(), bytes.to_vec());
        Ok(())
    }
    fn delete(&self, path: &str) -> Result<(), StoreError> {
        self.files.lock().unwrap().remove(path);
        Ok(())
    }
    fn exists(&self, path: &str) -> Result<bool, StoreError> {
        Ok(self.files.lock().unwrap().contains_key(path))
    }
    fn flush(&self) -> Pin<Box<dyn Future<Output = Result<(), StoreError>> + '_>> {
        Box::pin(async { Ok(()) })
    }
}

fn fresh_session(store: Arc<MapStore>) {
    let session: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
        Arc::new(Mutex::new(support::FakeSessionWithDefaults::default()));
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new()
            .with_editor_session(session)
            .with_project_store(store),
    );
}

fn level_doc_json(asset_id: &str, logical_path: &str) -> String {
    let doc = SceneAssetDocument {
        asset_id: asset_id.to_string(),
        logical_path: logical_path.to_string(),
        role: SceneAssetRole::Level,
        version: 1,
        entities: vec![],
        relationships: vec![],
        exposed_properties: vec![],
        metadata: Default::default(),
        layers: vec![],
        extension_data: BTreeMap::new(),
    };
    serde_json::to_string(&doc).unwrap()
}

#[test]
fn materialize_creates_body_catalog_and_project_entry() {
    let store = Arc::new(MapStore::default());
    fresh_session(store.clone());

    let path = editor_bevy::materialize_imported_scene_asset(&level_doc_json(
        "lvl_levels_map",
        "levels/map",
    ))
    .expect("materialize must succeed");
    assert_eq!(path, "levels/map");

    // Body file written at the ADR-0008 asset path.
    let body = store
        .get("assets/levels/map.asset.json")
        .expect("body file must exist");
    let parsed: SceneAssetDocument = serde_json::from_slice(&body).expect("body must parse");
    assert_eq!(parsed.asset_id, "lvl_levels_map");
    assert_eq!(parsed.logical_path, "levels/map");

    // Catalog entry registered and resolvable by (normalized) path.
    let entry = with_asset_catalog(|cat| {
        cat.resolve_path("Levels/Map")
            .and_then(|id| cat.get(id).cloned())
    })
    .expect("catalog entry must exist");
    assert_eq!(entry.asset_id, "lvl_levels_map");
    assert_eq!(entry.current_version, 1);
    assert_eq!(entry.role, SceneAssetRole::Level);

    // project.json carries the entry (reload persistence).
    let project_raw = store.get("project.json").expect("project.json must exist");
    let project: editor_model::project_metadata::ProjectMetadata =
        serde_json::from_slice(&project_raw).expect("project.json must parse");
    assert_eq!(project.scene_assets.len(), 1);
    assert_eq!(project.scene_assets[0].logical_path, "levels/map");

    // Body cache warmed for in-session placement.
    let cached = with_asset_body_cache(|cache| cache.get("levels/map").cloned());
    assert!(cached.is_some(), "body cache must be warmed");
}

#[test]
fn rematerialize_same_path_bumps_version_and_duplicate_id_is_rejected() {
    let store = Arc::new(MapStore::default());
    fresh_session(store.clone());

    editor_bevy::materialize_imported_scene_asset(&level_doc_json("lvl_a", "levels/map"))
        .expect("first materialize");
    editor_bevy::materialize_imported_scene_asset(&level_doc_json("lvl_a", "levels/map"))
        .expect("reimport materialize (same id+path) must replace");

    let entry = with_asset_catalog(|cat| cat.get("lvl_a").cloned()).expect("entry must exist");
    assert_eq!(entry.current_version, 2, "reimport approval bumps version");

    // Same path under a different asset id is an explicit duplicate error,
    // never a silent overwrite of another asset.
    let err =
        editor_bevy::materialize_imported_scene_asset(&level_doc_json("lvl_other", "levels/map"))
            .expect_err("duplicate path with different id must fail");
    assert!(err.contains("Duplicate logical path"), "got: {err}");
    assert!(with_asset_catalog(|cat| cat.get("lvl_other").is_none()));
}

#[test]
fn attach_imported_component_synthesizes_root_entity() {
    let store = Arc::new(MapStore::default());
    fresh_session(store.clone());

    editor_bevy::materialize_imported_scene_asset(&level_doc_json("lvl_levels_map", "levels/map"))
        .expect("materialize");

    editor_bevy::attach_imported_component(
        "levels/map",
        "lvl_levels_map_root",
        "editor.TextureRef",
        serde_json::json!({ "path": "resources/hero.png" }),
    )
    .expect("attach must succeed");

    let body = store.get("assets/levels/map.asset.json").expect("body");
    let parsed: SceneAssetDocument = serde_json::from_slice(&body).unwrap();
    assert_eq!(parsed.entities.len(), 1);
    assert_eq!(parsed.entities[0].local_id.as_str(), "lvl_levels_map_root");
    assert_eq!(parsed.entities[0].components.len(), 1);
    assert_eq!(
        parsed.entities[0].components[0].type_id,
        "editor.TextureRef"
    );
}
