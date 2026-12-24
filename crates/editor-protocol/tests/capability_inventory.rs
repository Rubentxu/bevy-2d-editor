//! TASK-171: executable capability inventory contract tests.
//!
//! The stub below implements every editor-protocol capability trait.
//! That is the completeness mechanism: adding a trait operation
//! without updating the inventory breaks compilation here, and the
//! per-trait counts assert that no inventoried operation is missing
//! or extra. Each inventoried trait operation is then dispatched
//! against the stub: `available` entries must succeed, and
//! `not-implemented` entries must fail explicitly. No browser or
//! WASM runtime is involved.

use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};

use editor_model::transaction::{DiffSummary, EffectsSummary};
use editor_model::world::{LayoutPolicy, LinkDirection, StreamingPolicy, WorldLinkKind};
use editor_protocol::{
    ApplyReceipt, CAPABILITIES, CapabilityEntry, CapabilityStatus, ChangeApi, ChangeSetSummary,
    CodeApi, DispatchError, HistoryScope, INVENTORY_VERSION, LevelSummary, LogicApi,
    OverrideStatus, PortRef, RebuildReport, ResyncReport, RuntimeApi, RuntimeDelta, SceneApi,
    SceneAssetApi, StableId, TopologyIssue, TopologyIssueCode, TopologySeverity, ValidationApi,
    ValidationReport, WorkspaceSnapshot, WorldApi, WorldSummary, inventory_json,
};

/// Test double implementing the whole protocol surface. Bodies mirror
/// the inventory status: `available` returns a dummy `Ok`,
/// `not-implemented` panics via `unimplemented!`.
struct Stub;

impl SceneApi for Stub {
    fn create_entity(&mut self) -> Result<StableId, DispatchError> {
        unimplemented!("capability not implemented: SceneApi.create_entity")
    }
    fn delete_entity(&mut self, _id: StableId) -> Result<(), DispatchError> {
        unimplemented!("capability not implemented: SceneApi.delete_entity")
    }
    fn duplicate_entity(&mut self, _id: StableId) -> Result<StableId, DispatchError> {
        unimplemented!("capability not implemented: SceneApi.duplicate_entity")
    }
    fn set_field(
        &mut self,
        _entity: StableId,
        _component: String,
        _field: String,
        _value: serde_json::Value,
    ) -> Result<(), DispatchError> {
        unimplemented!("capability not implemented: SceneApi.set_field")
    }
    fn get_field(
        &self,
        _entity: StableId,
        _component: String,
        _field: String,
    ) -> Result<serde_json::Value, DispatchError> {
        unimplemented!("capability not implemented: SceneApi.get_field")
    }
}

impl SceneAssetApi for Stub {
    fn place_instance(
        &mut self,
        _asset_ref: String,
        _position: [f32; 2],
    ) -> Result<StableId, DispatchError> {
        Ok(StableId::new("stub-instance"))
    }
    fn replace_asset(
        &mut self,
        _instance_id: StableId,
        _new_asset_ref: String,
    ) -> Result<(), DispatchError> {
        Ok(())
    }
    fn validate_overrides(
        &self,
        _instance_id: StableId,
    ) -> Result<ValidationReport, DispatchError> {
        unimplemented!("capability not implemented: SceneAssetApi.validate_overrides")
    }
    fn get_override_status(&self, _instance_id: StableId) -> Result<OverrideStatus, DispatchError> {
        unimplemented!("capability not implemented: SceneAssetApi.get_override_status")
    }
}

impl WorldApi for Stub {
    fn get_workspace(&self) -> Result<WorldSummary, DispatchError> {
        unimplemented!("capability not implemented: WorldApi.get_workspace")
    }
    fn add_level_to_world(
        &mut self,
        _asset_ref: String,
        _position: [f32; 2],
    ) -> Result<String, DispatchError> {
        unimplemented!("capability not implemented: WorldApi.add_level_to_world")
    }
    fn remove_level_from_world(&mut self, _level_id: String) -> Result<(), DispatchError> {
        unimplemented!("capability not implemented: WorldApi.remove_level_from_world")
    }
    fn connect_levels(
        &mut self,
        _from: String,
        _to: String,
        _direction: LinkDirection,
        _kind: WorldLinkKind,
    ) -> Result<String, DispatchError> {
        unimplemented!("capability not implemented: WorldApi.connect_levels")
    }
    fn place_level(&mut self, _level_id: String, _position: [f32; 2]) -> Result<(), DispatchError> {
        unimplemented!("capability not implemented: WorldApi.place_level")
    }
    fn set_layout_policy(&mut self, _policy: LayoutPolicy) -> Result<(), DispatchError> {
        unimplemented!("capability not implemented: WorldApi.set_layout_policy")
    }
    fn find_unreachable(&self) -> Result<Vec<String>, DispatchError> {
        unimplemented!("capability not implemented: WorldApi.find_unreachable")
    }
    fn layout_world_proposal(&self) -> Result<Vec<[f32; 2]>, DispatchError> {
        unimplemented!("capability not implemented: WorldApi.layout_world_proposal")
    }
    fn set_streaming_policy(
        &mut self,
        _level_id: String,
        _policy: StreamingPolicy,
    ) -> Result<(), DispatchError> {
        unimplemented!("capability not implemented: WorldApi.set_streaming_policy")
    }
    fn validate_topology(&self) -> Result<Vec<TopologyIssue>, DispatchError> {
        unimplemented!("capability not implemented: WorldApi.validate_topology")
    }
}

impl LogicApi for Stub {
    fn add_node(
        &mut self,
        _graph_id: StableId,
        _node_type: String,
        _position: [f32; 2],
    ) -> Result<StableId, DispatchError> {
        unimplemented!("capability not implemented: LogicApi.add_node")
    }
    fn connect_ports(
        &mut self,
        _edge_id: StableId,
        _from: PortRef,
        _to: PortRef,
    ) -> Result<(), DispatchError> {
        unimplemented!("capability not implemented: LogicApi.connect_ports")
    }
    fn set_node_field(
        &mut self,
        _node_id: StableId,
        _field: String,
        _value: serde_json::Value,
    ) -> Result<(), DispatchError> {
        unimplemented!("capability not implemented: LogicApi.set_node_field")
    }
    fn delete_node(&mut self, _node_id: StableId) -> Result<(), DispatchError> {
        unimplemented!("capability not implemented: LogicApi.delete_node")
    }
}

impl RuntimeApi for Stub {
    fn enter_play_mode(&mut self) -> Result<(), DispatchError> {
        Ok(())
    }
    fn exit_play_mode(&mut self) -> Result<(), DispatchError> {
        Ok(())
    }
    fn get_runtime_deltas(&self) -> Result<Vec<RuntimeDelta>, DispatchError> {
        Ok(Vec::new())
    }
    fn rebuild_preview_world(&mut self) -> Result<RebuildReport, DispatchError> {
        unimplemented!("capability not implemented: RuntimeApi.rebuild_preview_world")
    }
}

impl CodeApi for Stub {
    fn create_source_file(&mut self, _path: String, _content: String) -> Result<(), DispatchError> {
        Ok(())
    }
    fn write_source_file(&mut self, _path: String, _content: String) -> Result<(), DispatchError> {
        Ok(())
    }
}

impl ValidationApi for Stub {
    fn get_validation_issues(&self) -> Result<ValidationReport, DispatchError> {
        Ok(ValidationReport {
            errors: Vec::new(),
            warnings: Vec::new(),
        })
    }
    fn get_resync_reports(
        &self,
        _instance_id: StableId,
    ) -> Result<Vec<ResyncReport>, DispatchError> {
        unimplemented!("capability not implemented: ValidationApi.get_resync_reports")
    }
    fn get_topology_issues(
        &self,
        _world_id: StableId,
    ) -> Result<Vec<TopologyIssue>, DispatchError> {
        unimplemented!("capability not implemented: ValidationApi.get_topology_issues")
    }
}

impl ChangeApi for Stub {
    fn submit_pending_change_set(&mut self) -> Result<ChangeSetSummary, DispatchError> {
        Ok(ChangeSetSummary {
            change_id: 0,
            origin: "stub".into(),
            actor: "stub".into(),
            applied_at_ms: 0,
            ops_touched: 0,
        })
    }
    fn approve_change_set(
        &mut self,
        _id: StableId,
    ) -> Result<ApplyReceipt<serde_json::Value>, DispatchError> {
        Ok(ApplyReceipt {
            change_id: "stub-change-set".into(),
            inverses: Vec::new(),
            revision: 0,
            effects: EffectsSummary::default(),
            diff: DiffSummary::empty(),
        })
    }
    fn reject_change_set(&mut self, _id: StableId, _reason: String) -> Result<(), DispatchError> {
        Ok(())
    }
    fn get_change_history(
        &self,
        _scope: HistoryScope,
    ) -> Result<Vec<ChangeSetSummary>, DispatchError> {
        Ok(Vec::new())
    }
}

/// Operation counts of the traits in `capabilities.rs`. A trait
/// surface change must update this table, the stub above, and the
/// inventory together — any mismatch fails loudly here.
const TRAIT_OPERATION_COUNTS: &[(&str, usize)] = &[
    ("SceneApi", 5),
    ("SceneAssetApi", 4),
    ("WorldApi", 10),
    ("LogicApi", 4),
    ("RuntimeApi", 4),
    ("CodeApi", 2),
    ("ValidationApi", 3),
    ("ChangeApi", 4),
];

fn is_trait_api(api: &str) -> bool {
    TRAIT_OPERATION_COUNTS.iter().any(|(name, _)| *name == api)
}

/// Dispatch one inventoried trait operation against the stub. An
/// inventory-only name hits the fallback arm and panics explicitly.
fn call_inventory_operation(stub: &mut Stub, entry: &CapabilityEntry) -> Result<(), DispatchError> {
    let id = StableId::new("stub-entity");
    match (entry.api, entry.operation) {
        ("SceneApi", "create_entity") => stub.create_entity().map(|_| ()),
        ("SceneApi", "delete_entity") => stub.delete_entity(id),
        ("SceneApi", "duplicate_entity") => stub.duplicate_entity(id).map(|_| ()),
        ("SceneApi", "set_field") => {
            stub.set_field(id, "Transform".into(), "x".into(), serde_json::json!(1))
        }
        ("SceneApi", "get_field") => stub
            .get_field(id, "Transform".into(), "x".into())
            .map(|_| ()),
        ("SceneAssetApi", "place_instance") => stub
            .place_instance("asset://stub".into(), [0.0, 0.0])
            .map(|_| ()),
        ("SceneAssetApi", "replace_asset") => stub.replace_asset(id, "asset://other".into()),
        ("SceneAssetApi", "validate_overrides") => stub.validate_overrides(id).map(|_| ()),
        ("SceneAssetApi", "get_override_status") => stub.get_override_status(id).map(|_| ()),
        ("WorldApi", "get_workspace") => stub.get_workspace().map(|_| ()),
        ("WorldApi", "add_level_to_world") => stub
            .add_level_to_world("asset://level".into(), [0.0, 0.0])
            .map(|_| ()),
        ("WorldApi", "remove_level_from_world") => stub.remove_level_from_world("lvl-1".into()),
        ("WorldApi", "connect_levels") => stub
            .connect_levels(
                "lvl-1".into(),
                "lvl-2".into(),
                LinkDirection::East,
                WorldLinkKind::OneWay,
            )
            .map(|_| ()),
        ("WorldApi", "place_level") => stub.place_level("lvl-1".into(), [1.0, 2.0]),
        ("WorldApi", "set_layout_policy") => stub.set_layout_policy(LayoutPolicy::Free),
        ("WorldApi", "find_unreachable") => stub.find_unreachable().map(|_| ()),
        ("WorldApi", "layout_world_proposal") => stub.layout_world_proposal().map(|_| ()),
        ("WorldApi", "set_streaming_policy") => {
            stub.set_streaming_policy("lvl-1".into(), StreamingPolicy::AlwaysResident)
        }
        ("WorldApi", "validate_topology") => stub.validate_topology().map(|_| ()),
        ("LogicApi", "add_node") => stub
            .add_node(id.clone(), "logic.entry".into(), [0.0, 0.0])
            .map(|_| ()),
        ("LogicApi", "connect_ports") => stub.connect_ports(
            id.clone(),
            PortRef {
                node_id: id.clone(),
                port_id: "out".into(),
            },
            PortRef {
                node_id: id.clone(),
                port_id: "in".into(),
            },
        ),
        ("LogicApi", "set_node_field") => {
            stub.set_node_field(id, "value".into(), serde_json::json!(true))
        }
        ("LogicApi", "delete_node") => stub.delete_node(id),
        ("RuntimeApi", "enter_play_mode") => stub.enter_play_mode(),
        ("RuntimeApi", "exit_play_mode") => stub.exit_play_mode(),
        ("RuntimeApi", "get_runtime_deltas") => stub.get_runtime_deltas().map(|_| ()),
        ("RuntimeApi", "rebuild_preview_world") => stub.rebuild_preview_world().map(|_| ()),
        ("CodeApi", "create_source_file") => {
            stub.create_source_file("src/main.rs".into(), "".into())
        }
        ("CodeApi", "write_source_file") => {
            stub.write_source_file("src/main.rs".into(), "// stub".into())
        }
        ("ValidationApi", "get_validation_issues") => stub.get_validation_issues().map(|_| ()),
        ("ValidationApi", "get_resync_reports") => stub.get_resync_reports(id).map(|_| ()),
        ("ValidationApi", "get_topology_issues") => stub.get_topology_issues(id).map(|_| ()),
        ("ChangeApi", "submit_pending_change_set") => stub.submit_pending_change_set().map(|_| ()),
        ("ChangeApi", "approve_change_set") => stub.approve_change_set(id).map(|_| ()),
        ("ChangeApi", "reject_change_set") => stub.reject_change_set(id, "stub".into()),
        ("ChangeApi", "get_change_history") => {
            stub.get_change_history(HistoryScope::new()).map(|_| ())
        }
        _ => panic!(
            "inventory entry {} ({}.{}) has no protocol operation",
            entry.id, entry.api, entry.operation
        ),
    }
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        s.to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        String::new()
    }
}

#[test]
fn inventory_covers_every_trait_operation() {
    let mut ids = HashSet::new();
    for entry in CAPABILITIES {
        assert!(
            ids.insert(entry.id),
            "duplicate capability id: {}",
            entry.id
        );
        match entry.status {
            CapabilityStatus::NotImplemented => assert_eq!(
                entry.adapter, "none",
                "{} is not-implemented but names adapter {}",
                entry.id, entry.adapter
            ),
            CapabilityStatus::Available => assert_ne!(
                entry.adapter, "none",
                "{} is available but names no adapter",
                entry.id
            ),
            CapabilityStatus::UiOnly => assert_eq!(
                entry.adapter, "frontend",
                "{} is ui-only but names adapter {}",
                entry.id, entry.adapter
            ),
        }
    }

    for (api, expected) in TRAIT_OPERATION_COUNTS {
        let found = CAPABILITIES.iter().filter(|e| e.api == *api).count();
        assert_eq!(
            found, *expected,
            "inventory must list every {api} operation (trait surface changed?)"
        );
    }

    let mut stub = Stub;
    for entry in CAPABILITIES.iter().filter(|e| is_trait_api(e.api)) {
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            call_inventory_operation(&mut stub, entry)
        }));
        match entry.status {
            CapabilityStatus::Available => {
                let result = outcome.unwrap_or_else(|_| {
                    panic!(
                        "{} is available but its operation is not implemented",
                        entry.id
                    )
                });
                assert!(
                    result.is_ok(),
                    "{} is available but dispatch failed: {:?}",
                    entry.id,
                    result.err()
                );
            }
            CapabilityStatus::NotImplemented => {
                let payload = outcome.expect_err(&format!(
                    "{} is not-implemented but its operation succeeded; \
                     update its inventory status",
                    entry.id
                ));
                assert!(
                    panic_message(&*payload).contains("not implemented"),
                    "{} must fail explicitly as not implemented, got: {}",
                    entry.id,
                    panic_message(&*payload)
                );
            }
            CapabilityStatus::UiOnly => {
                panic!(
                    "{} is ui-only but belongs to trait api {}",
                    entry.id, entry.api
                )
            }
        }
    }
}

/// Frontend kinds from `catalog.ts` (workspace controller commands),
/// reconciled by hand at inventory introduction; keep in sync when
/// the catalog gains or loses a command.
const WORKSPACE_UI_ONLY: &[&str] = &[
    "editor.openConfirmDialog",
    "editor.openPromptDialog",
    "editor.openSaveSceneModal",
    "editor.openExportRustModal",
    "editor.openValidationCenter",
    "editor.closeModal",
    "editor.setEditorMode",
    "editor.selectEntity",
    "editor.setSelection",
    "editor.clearSelection",
    "editor.selectAll",
    "editor.markClean",
    "editor.markDirty",
    "editor.requestSceneSwitch",
    "editor.sceneCreate",
    "editor.sceneSwitch",
    "editor.sceneDelete",
    "editor.sceneRename",
];

const WORKSPACE_AVAILABLE: &[&str] = &["editor.dispatchCommand", "editor.getSceneSnapshot"];

/// TASK-45 semantic commands from `editorCommands.ts`.
const EDITOR_COMMANDS: &[(&str, CapabilityStatus)] = &[
    ("edit.delete", CapabilityStatus::Available),
    ("edit.undo", CapabilityStatus::Available),
    ("edit.redo", CapabilityStatus::Available),
];

#[test]
fn inventory_covers_frontend_catalogs() {
    let workspace: Vec<(&str, CapabilityStatus)> = CAPABILITIES
        .iter()
        .filter(|e| e.api == "frontend-workspace")
        .map(|e| (e.operation, e.status))
        .collect();
    for op in WORKSPACE_UI_ONLY {
        assert!(
            workspace.contains(&(op, CapabilityStatus::UiOnly)),
            "frontend-workspace inventory is missing ui-only {op}"
        );
    }
    for op in WORKSPACE_AVAILABLE {
        assert!(
            workspace.contains(&(op, CapabilityStatus::Available)),
            "frontend-workspace inventory is missing available {op}"
        );
    }
    assert_eq!(
        workspace.len(),
        WORKSPACE_UI_ONLY.len() + WORKSPACE_AVAILABLE.len(),
        "frontend-workspace inventory has entries the catalog does not declare"
    );

    let editor_commands: Vec<(&str, CapabilityStatus)> = CAPABILITIES
        .iter()
        .filter(|e| e.api == "frontend-editor-commands")
        .map(|e| (e.operation, e.status))
        .collect();
    assert_eq!(editor_commands.len(), EDITOR_COMMANDS.len());
    for expected in EDITOR_COMMANDS {
        assert!(
            editor_commands.contains(expected),
            "frontend-editor-commands inventory is missing {expected:?}"
        );
    }
}

#[test]
fn inventory_matches_committed_json() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities.json");
    let expected = format!("{}\n", inventory_json());
    if std::env::var_os("CAPABILITY_INVENTORY_UPDATE").is_some() {
        std::fs::write(&path, &expected).expect("write capabilities.json golden file");
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "missing golden inventory {} ({e}); regenerate with \
             CAPABILITY_INVENTORY_UPDATE=1 cargo test -p editor-protocol",
            path.display()
        )
    });
    assert_eq!(
        committed, expected,
        "capabilities.json is stale; regenerate with \
         CAPABILITY_INVENTORY_UPDATE=1 cargo test -p editor-protocol"
    );

    let parsed: serde_json::Value =
        serde_json::from_str(&committed).expect("capabilities.json is valid JSON");
    assert_eq!(parsed["version"], INVENTORY_VERSION);
    assert_eq!(
        parsed["capabilities"].as_array().map(Vec::len),
        Some(CAPABILITIES.len())
    );
}

/// Scene contract without a browser: the protocol DTOs that cross
/// the WASM boundary round-trip through serde unchanged.
#[test]
fn scene_contract_dtos_roundtrip() {
    fn roundtrip<T>(value: T)
    where
        T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
    {
        let json = serde_json::to_string(&value).expect("serialize DTO");
        let back: T = serde_json::from_str(&json).expect("deserialize DTO");
        assert_eq!(back, value);
    }

    roundtrip(ValidationReport {
        errors: vec!["invalid override".into()],
        warnings: vec!["stale override".into()],
    });
    roundtrip(OverrideStatus {
        active: 4,
        stale: 3,
        orphaned: 2,
        conflict: 1,
    });
    roundtrip(PortRef {
        node_id: StableId::new("node-1"),
        port_id: "out".into(),
    });
    roundtrip(RuntimeDelta {
        instance_id: "instance-1".into(),
        target_local_id: "entity-1".into(),
        component_type_id: "editor.Transform2D".into(),
        field_path: "translation.x".into(),
        baseline_value: serde_json::json!(1),
        runtime_value: serde_json::json!(2),
        captured_at_ms: 42,
        apply_back_eligible: true,
    });
    roundtrip(WorkspaceSnapshot {
        levels: vec![LevelSummary {
            id: StableId::new("level-1"),
            name: "Level 1".into(),
            entity_count: 2,
        }],
    });
    roundtrip(TopologyIssue {
        code: TopologyIssueCode::Unreachable,
        world_id: "world-1".into(),
        level_id: Some("level-1".into()),
        link_id: None,
        severity: TopologySeverity::Warning,
        message: "unreachable from entry".into(),
    });
    roundtrip(ChangeSetSummary {
        change_id: 1,
        origin: "test".into(),
        actor: "capability-inventory-test".into(),
        applied_at_ms: 42,
        ops_touched: 1,
    });
}
