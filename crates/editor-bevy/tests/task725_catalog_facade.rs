//! TASK-725 (R26 b31): characterization of the catalog/asset/schema/logic
//! workflows now owned by `schema`, `asset_state` and `logic_state`
//! (moved from the `editor-bevy` root). One sequential test drives the
//! three families because the session and the schema registry are
//! process-global singletons.
//!
//! The typed cores are exercised here; the thin `#[wasm_bindgen]` root
//! wrappers only translate errors back to the historical JS encodings,
//! so preserving the core error texts preserves the JS contract. Root
//! wrappers whose success path never constructs a `JsValue` are also
//! called directly.

#[path = "support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use editor_bevy::StableId;
use editor_bevy::asset_state::{
    asset_log_state_json, close_asset, dispatch_asset_command_via_kernel,
    focused_asset_document_json, list_scene_asset_entries, redo_asset, scene_asset_catalog_entries,
    undo_asset, with_asset_catalog_mut, with_asset_doc,
};
use editor_bevy::document::{ComponentInstance, Entity, SceneDocument};
use editor_bevy::logic_graph::{LogicNodeRole, NodeId, NodeTypeId};
use editor_bevy::logic_state::{
    create_logic_graph_asset_in_memory, list_logic_graph_assets_json, logic_graph_catalog_revision,
    logic_graph_json, logic_log_state_json, node_descriptors_json, redo_logic, undo_logic,
    with_logic_graph, with_logic_graph_mut,
};
use editor_bevy::scene_asset::{SceneAssetDocument, SceneAssetRole};
use editor_bevy::schema::{
    SchemaCatalogError, bind_scene_to_schema, combined_registry_size, combined_schemas_json,
    create_scene_component, entity_ids_with_component_type, list_scene_component_schemas,
    list_schema_type_ids, register_schema_from_json, schema_json, source_location_json,
};
use editor_model::EditorSessionPort;

fn fresh_session() {
    let session = support::FakeSessionWithDefaults(support::FakeSession::new());
    let arc: Arc<Mutex<dyn EditorSessionPort>> = Arc::new(Mutex::new(session));
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new().with_editor_session(arc),
    );
}

fn asset_doc(asset_id: &str, path: &str) -> SceneAssetDocument {
    SceneAssetDocument {
        layers: vec![],
        asset_id: asset_id.to_string(),
        logical_path: path.to_string(),
        role: SceneAssetRole::Actor,
        version: 1,
        entities: vec![],
        relationships: vec![],
        exposed_properties: vec![],
        metadata: Default::default(),
        extension_data: Default::default(),
    }
}

/// Mirror of `open_scene_asset`'s session transition (wasm32-only fn).
fn focus_asset(doc: SceneAssetDocument) {
    let _ = editor_bevy::ports_bridge::with_asset_mut(|s| {
        s.focus_asset(editor_model::AssetFocus::Focused {
            doc,
            log: editor_model::AssetOperationLog::new(),
        });
    });
}

fn cmd_add_entity(local_id: &str, name: &str) -> editor_bevy::AssetCommand {
    let json = serde_json::json!({
        "type": "AddEntity",
        "local_id": local_id,
        "name": name,
        "local_path": format!("./{local_id}"),
        "components": [],
    })
    .to_string();
    serde_json::from_str(&json).expect("AddEntity command parses")
}

fn schema_json_fixture(type_id: &str, kind: &str, bound: Option<&str>) -> String {
    let mut value = serde_json::json!({
        "type_id": type_id,
        "display_name": type_id,
        "fields": [],
        "exports_to_bevy": true,
        "kind": kind,
    });
    if let Some(bound) = bound {
        value["bound_scene_asset_ref"] = serde_json::json!(bound);
    }
    value.to_string()
}

#[test]
fn catalog_dispatch_and_undo_families_keep_contract() {
    fresh_session();
    editor_bevy::schema::__test_only::register_builtins();

    // ── Schema catalog ──────────────────────────────────────────────────
    let before = combined_registry_size();
    register_schema_from_json(&schema_json_fixture("game.Health725", "simple", None))
        .expect("register user schema from JSON");
    assert_eq!(combined_registry_size(), before + 1);
    assert!(
        list_schema_type_ids()
            .iter()
            .any(|t| t.as_str() == "game.Health725"),
        "registered type_id must be listed"
    );
    assert!(
        combined_schemas_json().contains("game.Health725"),
        "combined JSON must carry the new schema"
    );

    // Parse failures keep the historical `Parse error: …` text.
    let err = register_schema_from_json("{bad json").unwrap_err();
    assert!(matches!(err, SchemaCatalogError::Parse(_)), "{err:?}");
    assert!(err.to_string().starts_with("Parse error:"), "{err}");

    // create_scene_component guards: kind first, then non-empty binding.
    let err =
        create_scene_component(&schema_json_fixture("game.Wrong725", "simple", None)).unwrap_err();
    assert!(matches!(err, SchemaCatalogError::WrongKind), "{err:?}");
    assert_eq!(
        err.to_string(),
        "create_scene_component requires kind = SceneComponent"
    );
    let err = create_scene_component(&schema_json_fixture(
        "game.Unbound725",
        "scene_component",
        None,
    ))
    .unwrap_err();
    assert!(matches!(err, SchemaCatalogError::MissingBinding), "{err:?}");
    assert_eq!(
        err.to_string(),
        "create_scene_component requires non-empty bound_scene_asset_ref"
    );

    // A bound SceneComponent registers and lists; clearing the binding
    // downgrades it back to Simple.
    let type_id = create_scene_component(&schema_json_fixture(
        "game.Bound725",
        "scene_component",
        Some("assets/bound-725.asset.json"),
    ))
    .expect("create bound SceneComponent");
    assert_eq!(type_id, "game.Bound725");
    assert!(
        list_scene_component_schemas()
            .iter()
            .any(|s| s.type_id.as_str() == "game.Bound725"),
        "bound SceneComponent must be listed"
    );
    bind_scene_to_schema("game.Bound725", None).expect("clear binding");
    assert!(
        !list_scene_component_schemas()
            .iter()
            .any(|s| s.type_id.as_str() == "game.Bound725"),
        "cleared binding must downgrade to Simple"
    );

    // Unknown types keep the historical not-found / null behaviors.
    let err = bind_scene_to_schema("game.Nope725", Some("assets/x.asset.json")).unwrap_err();
    assert_eq!(err.to_string(), "Schema not found: game.Nope725");
    let err = schema_json("game.Nope725").unwrap_err();
    assert_eq!(err.to_string(), "Schema not found: game.Nope725");
    assert_eq!(source_location_json("game.Nope725"), "null");

    // ── Asset dispatch / undo / catalog ─────────────────────────────────
    focus_asset(asset_doc("asset-725", "a725.asset.json"));
    let inverse = dispatch_asset_command_via_kernel(cmd_add_entity("e725", "Hero725"))
        .expect("kernel dispatch AddEntity");
    assert!(!inverse.is_empty(), "dispatch returns the inverse JSON");
    assert_eq!(with_asset_doc(|d| d.map(|doc| doc.entities.len())), Some(1));

    // Undo/redo cores, then the root wrappers on the same state.
    undo_asset().expect("undo_asset core");
    assert_eq!(with_asset_doc(|d| d.map(|doc| doc.entities.len())), Some(0));
    redo_asset().expect("redo_asset core");
    assert_eq!(with_asset_doc(|d| d.map(|doc| doc.entities.len())), Some(1));
    assert_eq!(
        editor_bevy::undo_asset().expect("root undo_asset wrapper"),
        ""
    );
    let st: serde_json::Value = serde_json::from_str(&asset_log_state_json()).unwrap();
    assert_eq!(st["size"], 1);
    assert_eq!(st["can_undo"], false);
    assert_eq!(st["can_redo"], true);
    let st: serde_json::Value = serde_json::from_str(&editor_bevy::get_asset_log_state()).unwrap();
    assert_eq!(st["size"], 1, "root log-state wrapper delegates: {st}");

    // Catalog reads: role filter, unknown-role fallback, root wrapper.
    let entry = editor_model::scene_asset_catalog::SceneAssetCatalogEntry {
        asset_id: "a725".to_string(),
        logical_path: "a725.asset.json".to_string(),
        role: SceneAssetRole::Actor,
        current_version: 1,
        tags: vec![],
        created_at: 1,
        updated_at: 1,
        preview_resource: None,
    };
    with_asset_catalog_mut(|cat| cat.register(entry).expect("register catalog entry"));
    let ids = |entries: Vec<editor_model::scene_asset_catalog::SceneAssetCatalogEntry>| {
        entries.into_iter().map(|e| e.asset_id).collect::<Vec<_>>()
    };
    assert_eq!(ids(list_scene_asset_entries(Some("actor"))), vec!["a725"]);
    assert_eq!(
        ids(list_scene_asset_entries(Some("bogus-role"))),
        vec!["a725"],
        "unknown role falls back to the full catalog"
    );
    assert_eq!(ids(scene_asset_catalog_entries()), vec!["a725"]);
    let listed: Vec<serde_json::Value> =
        serde_json::from_str(&editor_bevy::list_scene_assets(None).expect("root list wrapper"))
            .unwrap();
    assert_eq!(listed[0]["asset_id"], "a725");

    // Focused-document read, then close: reads and dispatch fail closed
    // with the historical texts (no silent empty success).
    let doc_json = focused_asset_document_json().expect("focused asset JSON");
    assert!(doc_json.contains("asset-725"), "{doc_json}");
    close_asset();
    assert_eq!(with_asset_doc(|d| d.is_some()), false);
    assert_eq!(focused_asset_document_json().unwrap_err(), "No asset open");
    assert_eq!(
        dispatch_asset_command_via_kernel(cmd_add_entity("e726", "Late")).unwrap_err(),
        "No asset open — call open_scene_asset first"
    );

    // Import materialization validates the body before touching any store.
    let err = editor_bevy::materialize_imported_scene_asset("{bad json").unwrap_err();
    assert!(
        err.starts_with("Imported document is not a valid SceneAssetDocument:"),
        "{err}"
    );

    // ── Logic dispatch / undo / catalog ─────────────────────────────────
    let created =
        create_logic_graph_asset_in_memory("g725", "logic/g725.graph.json").expect("create graph");
    assert!(created.contains("g725"), "{created}");
    assert!(logic_graph_json().expect("graph JSON").contains("g725"));

    let add = editor_model::LogicCommand::AddNode {
        node_id: NodeId::new("n725"),
        role: LogicNodeRole::Sensor,
        node_type_id: NodeTypeId::new("sensor.key_down"),
        field_values: serde_json::json!({}),
        controller_id: None,
    };
    editor_bevy::dispatch_logic_command_via_kernel(add).expect("kernel dispatch AddNode");
    let node_ids = || {
        with_logic_graph(|g| {
            g.as_ref().map(|d| {
                d.nodes
                    .iter()
                    .map(|n| n.node_id.as_str().to_string())
                    .collect::<Vec<_>>()
            })
        })
    };
    assert_eq!(node_ids(), Some(vec!["n725".to_string()]));

    // Undo/redo cores return the historical "null" JSON result.
    assert_eq!(undo_logic().expect("undo_logic core"), "null");
    assert_eq!(node_ids(), Some(vec![]));
    assert_eq!(redo_logic().expect("redo_logic core"), "null");
    assert_eq!(node_ids(), Some(vec!["n725".to_string()]));
    assert_eq!(
        editor_bevy::undo_logic().expect("root undo wrapper"),
        "null"
    );

    let st: serde_json::Value = serde_json::from_str(&logic_log_state_json()).unwrap();
    assert_eq!(st["size"], 1);
    assert_eq!(st["can_redo"], true);
    let st: serde_json::Value = serde_json::from_str(&editor_bevy::get_logic_log_state()).unwrap();
    assert_eq!(st["size"], 1, "root log-state wrapper delegates: {st}");

    // Catalog: reading the revision is side-effect free; listing seeds
    // the built-in recipes and moves the revision.
    let revision_before = logic_graph_catalog_revision();
    let listed: Vec<serde_json::Value> =
        serde_json::from_str(&list_logic_graph_assets_json().expect("list logic assets")).unwrap();
    assert!(listed.len() >= 4, "seeded built-ins listed: {listed:?}");
    assert!(
        logic_graph_catalog_revision() > revision_before,
        "seeding must move the catalog revision"
    );
    let descriptors: Vec<serde_json::Value> =
        serde_json::from_str(&node_descriptors_json().expect("node descriptors")).unwrap();
    assert!(
        !descriptors.is_empty(),
        "global registry exposes descriptors"
    );

    // No focused graph: dispatch fails closed and reads report it.
    with_logic_graph_mut(|g| *g = None);
    assert_eq!(logic_graph_json().unwrap_err(), "No logic graph open");
    let add_late = editor_model::LogicCommand::AddNode {
        node_id: NodeId::new("n726"),
        role: LogicNodeRole::Sensor,
        node_type_id: NodeTypeId::new("sensor.key_down"),
        field_values: serde_json::json!({}),
        controller_id: None,
    };
    assert_eq!(
        editor_bevy::dispatch_logic_command_via_kernel(add_late).unwrap_err(),
        "No logic graph open — call create_logic_graph_asset first"
    );
}

#[test]
fn entity_ids_with_component_type_reads_doc_components() {
    // Pure core: no session involved.
    let doc = SceneDocument {
        version: "0.1".to_string(),
        scene_id: "scene-725".to_string(),
        name: "Scene725".to_string(),
        entities: vec![
            Entity {
                id: StableId::new("ent-with"),
                local_id: editor_model::ids::LocalId::new(""),
                name: "With".to_string(),
                parent: None,
                components: vec![ComponentInstance {
                    type_id: editor_bevy::schema::ComponentTypeId::new("game.Health725"),
                    values: serde_json::json!({}),
                }],
                extension_data: BTreeMap::new(),
            },
            Entity {
                id: StableId::new("ent-without"),
                local_id: editor_model::ids::LocalId::new(""),
                name: "Without".to_string(),
                parent: None,
                components: vec![],
                extension_data: BTreeMap::new(),
            },
        ],
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    };
    assert_eq!(
        entity_ids_with_component_type(&doc, "game.Health725"),
        vec!["ent-with".to_string()]
    );
    assert!(entity_ids_with_component_type(&doc, "game.Absent725").is_empty());
}
