//! TASK-171/TASK-277: executable capability inventory contract tests.
//!
//! The inventory is the single contract per operation, derived from
//! the real dispatch adapters (`editor-application` scene-CLI/MCP
//! dispatch, frontend catalogs). The former protocol capability
//! traits, their stub implementation, and the stub-dispatch test are
//! deleted (TASK-277): no test may pass only against a stub that
//! production does not use. This suite asserts structural coherence
//! (unique ids, status/adapter coherence, no trait-API entries),
//! the frontend catalogs, and the committed golden.

use std::collections::HashSet;

use editor_model::RuntimeDelta;
use editor_model::session::ChangeSetSummary;
use editor_model::transaction::ValidationReport;
use editor_protocol::{
    CAPABILITIES, CapabilityStatus, INVENTORY_VERSION, TopologyIssue, TopologyIssueCode,
    TopologySeverity, inventory_json,
};

/// Trait surfaces deleted in TASK-277. Their operations are covered
/// by the dispatch entries (`editor-cli` entity.*, logic.*, ...);
/// a trait row reappearing here means a second contract came back.
const FORMER_TRAIT_APIS: &[&str] = &[
    "SceneApi",
    "SceneAssetApi",
    "WorldApi",
    "LogicApi",
    "RuntimeApi",
    "CodeApi",
    "ValidationApi",
    "ChangeApi",
];

#[test]
fn inventory_is_structurally_coherent() {
    let mut ids = HashSet::new();
    for entry in CAPABILITIES {
        assert!(
            ids.insert(entry.id),
            "duplicate capability id: {}",
            entry.id
        );
        assert!(
            !FORMER_TRAIT_APIS.contains(&entry.api),
            "{} belongs to deleted trait api {}; the dispatch entry \
             is the single contract (TASK-277)",
            entry.id,
            entry.api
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
            // TASK-290: execution-evidence variants (`pass` /
            // `not-run` / `wired`) are derived passport/matrix
            // states, never inventory declarations.
            other => panic!(
                "{} declares execution-evidence variant {other:?}; \
                 entries carry only the availability axis",
                entry.id
            ),
        }
        assert!(
            entry.status.is_availability(),
            "{} status {:?} must be an availability variant",
            entry.id,
            entry.status
        );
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

/// Scene contract without a browser: the DTOs that cross the WASM
/// boundary round-trip through serde unchanged. The protocol-owned
/// DTO is `TopologyIssue` (TASK-277 kept only production wire DTOs);
/// the model types cross as their single editor-model definitions.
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
        origin: editor_model::transaction::ChangeOrigin::Unknown,
        actor: editor_model::Principal::Unknown("capability-inventory-test".to_string()),
        applied_at_ms: 42,
        ops_touched: 1,
    });
}
