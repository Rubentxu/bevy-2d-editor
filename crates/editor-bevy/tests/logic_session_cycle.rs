//! TASK-14 — logic/validation session-state cycle (AC1–AC3).
//!
//! Characterization gap this file pins down:
//! - Pre-migration, production logic accessors (`with_logic_graph*` /
//!   `with_logic_log*`) read thread_locals in `logic_state.rs` while
//!   `EditorSession::logic_states["_active"]`
//!   (`LogicSessionState::graph_docs`) was written only by test
//!   helpers. The two routes diverged: a graph written through the
//!   session slot was invisible to the accessors, and a graph written
//!   through the accessors survived a session-owner swap (proven RED
//!   before the migration).
//! - Post-migration there is one owner: `LogicSessionState` on the
//!   registered `EditorSession`. AC1: edit/undo/redo and validation
//!   warnings reproduce the same result through the accessor route
//!   and through direct session-slot access. AC2: a second (fresh)
//!   session shares neither logic state nor validation warnings.
//!   AC3: a failed dispatch must not lose the focused graph, its log,
//!   or the stored validation issues (TASK-13 take/write-back lesson),
//!   and the fitness guard rejects new `thread_local!` declarations
//!   in the logic modules.
//!
//! Route 1 = legacy `with_*` accessors + WASM entry points.
//! Route 2 = direct `EditorSession` slot access via `with_session_mut`.

#[path = "support/mod.rs"]
mod support;

use editor_bevy::logic_command::LogicCommand;
use editor_bevy::logic_graph::{
    LogicEdge, LogicGraphAsset, LogicNode, LogicNodeRole, NodeId, NodeTypeId, PortId,
};
use editor_bevy::logic_state::{
    ACTIVE_LOGIC_GRAPH_PATH, apply_bind_logic_graph_to_instance, get_logic_validation_issues,
    with_binding_registry, with_logic_graph, with_logic_graph_catalog,
    with_logic_graph_catalog_mut, with_logic_graph_mut,
};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

fn fresh_session() {
    let session: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
        Arc::new(Mutex::new(support::FakeSessionWithDefaults::default()));
    editor_model::ports::install_composition_root(editor_model::ports::CompositionRoot::new().with_editor_session(session));
}

fn graph(asset_id: &str) -> LogicGraphAsset {
    LogicGraphAsset {
        asset_id: asset_id.to_string(),
        logical_path: format!("logic/{asset_id}"),
        version: 1,
        ..Default::default()
    }
}

fn node(id: &str) -> LogicNode {
    LogicNode {
        node_id: NodeId::new(id),
        role: LogicNodeRole::Sensor,
        node_type_id: NodeTypeId::new("sensor.key_down"),
        field_values: serde_json::json!({}),
        controller_id: None,
    }
}

/// Graph with one valid node and one dangling edge (n1 -> ghost).
fn dangling_graph() -> LogicGraphAsset {
    let mut g = graph("logic-a");
    g.nodes.push(node("n1"));
    g.edges.push(LogicEdge {
        from_node: NodeId::new("n1"),
        from_port: PortId::new("out"),
        to_node: NodeId::new("ghost"),
        to_port: PortId::new("in"),
    });
    g
}

/// Route 2 write: focus a graph directly in the session slot.
fn focus(d: LogicGraphAsset) {
    let _ = editor_bevy::ports_bridge::with_session_mut(|s| {
        let state = s.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH));
        state.active_doc = Some(d);
        state.active_log = Some(editor_bevy::logic_command::LogicOperationLog::new());
    });
}

fn route1_node_ids() -> Option<Vec<String>> {
    with_logic_graph(|g| {
        g.as_ref().map(|d| {
            d.nodes
                .iter()
                .map(|n| n.node_id.as_str().to_string())
                .collect()
        })
    })
}

fn route2_node_ids() -> Option<Vec<String>> {
    editor_bevy::ports_bridge::with_session_mut(|s| {
        s.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH))
            .active_doc
            .as_ref()
            .map(|d| {
                d.nodes
                    .iter()
                    .map(|n| n.node_id.as_str().to_string())
                    .collect()
            })
    })
    .flatten()
}

fn log_state() -> serde_json::Value {
    serde_json::from_str(&editor_bevy::get_logic_log_state()).unwrap()
}

/// Logic-category issues from the WASM poll, as (code, message) pairs.
fn wasm_logic_issues() -> Vec<(String, String)> {
    let json = editor_bevy::get_validation_issues_wasm().expect("validation poll");
    let issues: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
    issues
        .iter()
        .filter(|i| i["category"] == "logic")
        .map(|i| {
            (
                i["code"].as_str().unwrap_or_default().to_string(),
                i["message"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

fn slot_logic_issues() -> Vec<(String, String)> {
    get_logic_validation_issues()
        .iter()
        .map(|i| (i.code.clone(), i.message.clone()))
        .collect()
}

fn cmd_add_node(node_id: &str) -> String {
    serde_json::json!({
        "type": "AddNode",
        "node_id": node_id,
        "role": "sensor",
        "node_type_id": "sensor.key_down",
        "field_values": {},
    })
    .to_string()
}

#[test]
fn edit_undo_redo_parity_between_accessor_and_session_routes() {
    fresh_session();
    focus(graph("logic-a"));

    editor_bevy::dispatch_logic_command(&cmd_add_node("n1")).expect("dispatch AddNode");
    assert_eq!(route1_node_ids(), Some(vec!["n1".to_string()]));
    assert_eq!(
        route1_node_ids(),
        route2_node_ids(),
        "accessor route and session-slot route must agree after edit"
    );
    let st = log_state();
    assert_eq!(st["size"], 1);
    assert_eq!(st["can_undo"], true);

    editor_bevy::undo_logic().expect("undo_logic after edit");
    assert_eq!(route1_node_ids(), Some(vec![]));
    assert_eq!(
        route1_node_ids(),
        route2_node_ids(),
        "routes agree after undo"
    );
    assert_eq!(log_state()["can_redo"], true);

    editor_bevy::redo_logic().expect("redo_logic after undo");
    assert_eq!(route1_node_ids(), Some(vec!["n1".to_string()]));
    assert_eq!(
        route1_node_ids(),
        route2_node_ids(),
        "routes agree after redo"
    );
}

#[test]
fn validation_warnings_parity_between_wasm_and_session_slot() {
    fresh_session();
    focus(dangling_graph());

    let wasm = wasm_logic_issues();
    assert!(
        wasm.iter()
            .any(|(code, _)| code == "dangling-edge-endpoint"),
        "dangling edge must produce a logic validation issue: {wasm:?}"
    );
    assert_eq!(
        wasm,
        slot_logic_issues(),
        "stored session validation issues must match the wasm poll route"
    );
    let slot_len = editor_bevy::ports_bridge::with_session_mut(|s| {
        s.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH))
            .validation_issues
            .len()
    })
    .unwrap();
    assert_eq!(slot_len, wasm.len());
}

#[test]
fn session_slot_and_accessor_agree_in_both_directions() {
    fresh_session();
    // Session slot write (route 2) -> accessor read (route 1).
    let _ = editor_bevy::ports_bridge::with_session_mut(|s| {
        s.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH)).active_doc = Some(graph("route-probe"));
    });
    let seen = with_logic_graph(|g| g.as_ref().map(|d| d.asset_id.clone()));
    assert_eq!(seen, Some("route-probe".to_string()));

    // Accessor write (route 1) -> session slot read (route 2).
    with_logic_graph_mut(|g| *g = Some(graph("accessor-probe")));
    let slotted = editor_bevy::ports_bridge::with_session_mut(|s| {
        s.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH))
            .active_doc
            .as_ref()
            .map(|d| d.asset_id.clone())
    })
    .flatten();
    assert_eq!(slotted, Some("accessor-probe".to_string()));
}

#[test]
fn second_session_shares_neither_logic_nor_validation_warnings() {
    fresh_session();
    focus(dangling_graph());
    editor_bevy::dispatch_logic_command(&cmd_add_node("n2")).expect("dispatch AddNode");
    let bind = apply_bind_logic_graph_to_instance(
        editor_model::ids::StableId::new("inst-a"),
        "lga_recipe_jump",
        BTreeMap::new(),
    );
    assert!(bind.is_ok(), "bind on session A must succeed: {bind:?}");
    with_logic_graph_catalog_mut(|cat| {
        let _ = cat.register(editor_bevy::logic_graph::LogicGraphCatalogEntry {
            asset_id: "user-graph".to_string(),
            logical_path: "logic/user-graph".to_string(),
            builtin: false,
            created_at: 1,
            updated_at: 1,
        });
    });
    assert!(
        !wasm_logic_issues().is_empty(),
        "session A must have warnings"
    );
    assert!(!slot_logic_issues().is_empty());

    fresh_session();
    assert_eq!(route1_node_ids(), None, "session B must not see A's graph");
    assert_eq!(route2_node_ids(), None, "session B slot must be empty");
    assert_eq!(log_state()["size"], 0, "session B log must be empty");
    assert!(
        slot_logic_issues().is_empty(),
        "session B must not share A's validation warnings"
    );
    assert!(
        wasm_logic_issues().is_empty(),
        "session B validation poll must have no logic issues"
    );
    assert!(
        with_logic_graph_catalog(|cat| cat.get("user-graph").is_none()),
        "session B catalog must not contain A's user graph"
    );
    assert_eq!(
        with_binding_registry(|reg| reg.len()),
        0,
        "session B bindings must be empty"
    );
}

#[test]
fn failed_dispatch_preserves_graph_log_and_validation_slot() {
    fresh_session();
    focus(dangling_graph());
    let slot_before = {
        let _ = wasm_logic_issues();
        slot_logic_issues()
    };
    assert!(!slot_before.is_empty(), "precondition: warnings stored");

    editor_bevy::dispatch_logic_command(&cmd_add_node("n2")).expect("dispatch AddNode");
    let slot_after_edit = {
        let _ = wasm_logic_issues();
        slot_logic_issues()
    };

    // A command the kernel must reject (node does not exist). Go
    // through the kernel inner directly: the `JsValue`-returning wasm
    // wrapper panics on non-wasm32 when it constructs the error value,
    // while the inner is the exact code path the wrapper delegates to.
    let err = editor_bevy::dispatch_logic_command_via_kernel(LogicCommand::RemoveNode {
        node_id: NodeId::new("ghost-node"),
    });
    assert!(err.is_err(), "removing a missing node must fail: {err:?}");

    assert_eq!(
        route1_node_ids(),
        Some(vec!["n1".to_string(), "n2".to_string()]),
        "failed dispatch must keep the focused graph"
    );
    let st = log_state();
    assert_eq!(st["size"], 1, "failed dispatch must keep the log: {st}");
    assert_eq!(st["can_undo"], true, "failed dispatch must keep undo: {st}");
    assert_eq!(
        slot_logic_issues(),
        slot_after_edit,
        "failed dispatch must keep the stored validation issues"
    );
    assert_eq!(slot_after_edit, slot_before);

    editor_bevy::undo_logic().expect("undo after failed dispatch");
    assert_eq!(route1_node_ids(), Some(vec!["n1".to_string()]));
}

#[test]
fn logic_modules_declare_no_thread_local_state() {
    // AC3 fitness guard (TASK-13 idiom, bounded to the logic modules):
    // a `thread_local!` macro invocation is not allowed; comments
    // mentioning the removed globals are fine.
    for rel in [
        "src/logic_state.rs",
        "src/logic_command.rs",
        "../editor-model/src/logic_operation_log.rs",
        "../editor-model/src/logic_catalog.rs",
    ] {
        let path = format!("{}/{rel}", env!("CARGO_MANIFEST_DIR"));
        let src = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {path}: {e} (TASK-14 AC3 guard)"));
        assert!(
            !src.contains("thread_local!"),
            "{rel} must not declare thread_local state (TASK-14 AC3)"
        );
    }
}
