//! TASK-797: guarded graphic-session logic lane (WebMCP
//! `logic.open` / `logic.validate` / `logic.apply_command` /
//! `logic.bind`).
//!
//! The four logic tools derived from their passports execute on
//! the open graphic session through this JSON envelope API. The
//! domain is the same one the Logic Graph editor and the CLI/MCP
//! dispatch run: the model's own `logic_operation_log::apply`
//! (with its mechanical inverses recorded in the session log, so
//! GUI undo stays coherent), `validate_logic_graph` against the
//! production evaluator registry, and the
//! `editor.LogicBinding` component write of
//! `SceneService::bind_logic_to_entity` — with the shared
//! `LogicPublicError` projection for the typed `{code, message}`
//! error objects, byte-identical to the native service.
//!
//! The graphic session scope is the focused Logic Graph (the
//! session slot's active document, the same live copy the GUI
//! editor edits and the evaluator registry publishes) plus the
//! focused scene for `logic.bind`. Every mutation is guarded by
//! the graph identity (the caller's `logical_path` must name the
//! focused graph, else typed `session_changed` and nothing
//! mutates), by the focused graph revision CAS
//! (`expected_revision` over the canonical-bytes digest the
//! native service stores, else typed `revision_conflict`), and —
//! for `logic.bind` — by the scene session identity
//! (`expected_scene_id`) and scene revision CAS. Mutations apply
//! on a clone so a rejected operation leaves the focused graph
//! and scene untouched. Success returns `{ok, revision, delta{
//! before_revision, after_revision, changed}, response_mode,
//! ...effect}` plus, when requested, the full post-command
//! document as `state`.
//!
//! `logic_studio_tick` is the lane's bounded one-tick read (the
//! `get_*_studio` GUI-side read sibling): it evaluates the graph
//! bound to one scene entity for exactly one headless tick with
//! a fixed held-key set — the same interpreter, sensor →
//! actuator translation and bus the Play preview uses
//! (`evaluate_logic_binding_headless`, TASK-579) — and returns
//! only that entity's outputs. An entity without a binding
//! evaluates nothing (`bound: false`, empty outputs): a bound
//! rule can only ever act on the actor it is bound to.

use std::collections::HashSet;

use editor_model::logic_operation_log::{LogicCommand, LogicPublicError};
use wasm_bindgen::prelude::*;

/// Component type id of an entity's logic binding (mirrors
/// `editor_application::LOGIC_BINDING_TYPE_ID`).
const LOGIC_BINDING_TYPE_ID: &str = "editor.LogicBinding";

/// TASK-797: typed error envelope (never `ok`).
fn logic_error_json(error: serde_json::Value) -> String {
    serde_json::json!({ "ok": false, "error": error }).to_string()
}

/// TASK-797: shared public error object (code/message), the exact
/// shape CLI/MCP return for the same domain rejection.
fn logic_public_error_json(error: &LogicPublicError) -> String {
    logic_error_json(error.error_object())
}

fn logic_store_error(message: String) -> String {
    logic_error_json(serde_json::json!({ "code": "store_error", "message": message }))
}

/// TASK-797: the focused graph's revision under the native
/// service's single rule (SHA-256 digest of the canonical stored
/// bytes, as `SceneService::graph_info` reports). The canonical
/// form is pretty JSON plus a final newline — the rule
/// `editor_application::logic_animation::canonical_graph_bytes`
/// applies natively; that module is not compiled for wasm32, so
/// the lane states the same bytes locally instead of depending
/// on a native-only path.
fn logic_graph_revision(doc: &crate::logic_graph::LogicGraphAsset) -> String {
    let mut text = serde_json::to_string_pretty(doc).expect("a LogicGraphAsset always serializes");
    text.push('\n');
    editor_model::revision::revision_of_bytes(text.as_bytes())
}

/// TASK-797: the focused scene's revision under the single
/// revision rule (TASK-285 canonical JSON digest).
fn logic_scene_revision(doc: &crate::document::SceneDocument) -> Result<String, String> {
    editor_model::revision::try_revision_of_json(doc)
        .map_err(|e| format!("scene document revision failed: {e}"))
}

/// TASK-797: focused-graph summary (the native `LogicGraphInfo`
/// identity subset the session can attest without a store).
fn logic_graph_summary(doc: &crate::logic_graph::LogicGraphAsset) -> serde_json::Value {
    serde_json::json!({
        "asset_id": doc.asset_id,
        "logical_path": doc.logical_path,
        "version": doc.version,
        "builtin": doc.builtin,
        "node_count": doc.nodes.len(),
        "edge_count": doc.edges.len(),
    })
}

/// TASK-797: graph session-identity refusal (nothing mutated).
fn logic_graph_session_changed_error(
    expected: &str,
    actual: Option<&crate::logic_graph::LogicGraphAsset>,
) -> String {
    match actual {
        Some(doc) => logic_error_json(serde_json::json!({
            "code": "session_changed",
            "message": format!(
                "graphic session changed: expected graph {}, actual {}; nothing was mutated",
                expected, doc.logical_path
            ),
            "expected_logical_path": expected,
            "actual_logical_path": doc.logical_path,
            "actual_asset_id": doc.asset_id,
        })),
        None => logic_error_json(serde_json::json!({
            "code": "session_changed",
            "message": format!(
                "no logic graph is open in the graphic session; expected graph {}; nothing was mutated",
                expected
            ),
            "expected_logical_path": expected,
            "actual_logical_path": null,
            "actual_asset_id": null,
        })),
    }
}

/// TASK-797: graph revision CAS refusal carrying
/// expected/actual tokens.
fn logic_revision_conflict_error(expected: &str, actual: &str) -> String {
    logic_error_json(serde_json::json!({
        "code": "revision_conflict",
        "message": format!(
            "logic graph revision conflict: expected {expected}, actual {actual}; refusing to overwrite"
        ),
        "expected_revision": expected,
        "actual_revision": actual,
    }))
}

/// TASK-797: scene session-identity refusal for `logic.bind`
/// (nothing mutated).
fn logic_scene_session_changed_error(
    expected: Option<&str>,
    actual: Option<&crate::document::SceneDocument>,
) -> String {
    match actual {
        Some(doc) => logic_error_json(serde_json::json!({
            "code": "session_changed",
            "message": format!(
                "graphic session changed: expected scene {}, actual {}; nothing was mutated",
                expected.unwrap_or("<any>"),
                doc.scene_id
            ),
            "expected_scene_id": expected,
            "actual_scene_id": doc.scene_id,
        })),
        None => logic_error_json(serde_json::json!({
            "code": "session_changed",
            "message": format!(
                "no scene is open in the graphic session; expected scene {}; nothing was mutated",
                expected.unwrap_or("<any>")
            ),
            "expected_scene_id": expected,
            "actual_scene_id": null,
        })),
    }
}

/// TASK-797: scene revision CAS refusal for `logic.bind`.
fn logic_scene_revision_conflict_error(expected: &str, actual: &str) -> String {
    logic_error_json(serde_json::json!({
        "code": "revision_conflict",
        "message": format!(
            "scene revision conflict: expected {expected}, actual {actual}; refusing to overwrite"
        ),
        "expected_revision": expected,
        "actual_revision": actual,
    }))
}

/// TASK-797: the focused graph (live session copy), if any.
fn focused_graph() -> Option<crate::logic_graph::LogicGraphAsset> {
    crate::logic_state::with_logic_graph(|doc| doc.clone())
}

/// TASK-797 native core of `get_logic_studio`: the focused
/// scene identity plus its revision and the focused graph
/// identity plus its revision, or explicit nulls when nothing
/// is focused.
pub fn get_logic_studio_inner() -> String {
    let scene = crate::scene_session::snapshot_active_doc();
    let (scene_id, scene_revision) = match &scene {
        None => (serde_json::Value::Null, serde_json::Value::Null),
        Some(doc) => match logic_scene_revision(doc) {
            Ok(revision) => (serde_json::json!(doc.scene_id), serde_json::json!(revision)),
            Err(message) => return logic_store_error(message),
        },
    };
    let (graph, graph_revision) = match focused_graph() {
        None => (serde_json::Value::Null, serde_json::Value::Null),
        Some(doc) => (
            logic_graph_summary(&doc),
            serde_json::json!(logic_graph_revision(&doc)),
        ),
    };
    serde_json::json!({
        "ok": true,
        "scene_id": scene_id,
        "scene_revision": scene_revision,
        "graph": graph,
        "graph_revision": graph_revision,
    })
    .to_string()
}

/// TASK-797 native core of `logic_studio_open_target`: resolve a
/// logical path against the in-session logic catalog (built-in
/// recipes seeded first, exactly like the GUI catalog read). A
/// miss is the shared `not_found` object naming the store path
/// the native service names.
pub fn logic_studio_open_target_inner(logical_path: &str) -> String {
    let normalized = crate::normalize_logical_path(logical_path);
    crate::logic_state::seed_builtin_recipes_to_catalog();
    let entry = crate::logic_state::with_logic_graph_catalog(|catalog| {
        catalog
            .list_all()
            .into_iter()
            .find(|entry| entry.logical_path == normalized)
    });
    match entry {
        Some(entry) => serde_json::json!({
            "ok": true,
            "asset_id": entry.asset_id,
            "logical_path": entry.logical_path,
            "builtin": entry.builtin,
        })
        .to_string(),
        None => logic_public_error_json(&LogicPublicError::not_found(format!(
            "logic_graphs/{normalized}.logic.json"
        ))),
    }
}

/// TASK-797: resolve the guarded focused graph for `logical_path`
/// (normalized), or the typed `session_changed` refusal.
fn guard_focused_graph(logical_path: &str) -> Result<crate::logic_graph::LogicGraphAsset, String> {
    let requested = crate::normalize_logical_path(logical_path);
    let Some(doc) = focused_graph() else {
        return Err(logic_graph_session_changed_error(&requested, None));
    };
    if doc.logical_path != requested {
        return Err(logic_graph_session_changed_error(&requested, Some(&doc)));
    }
    Ok(doc)
}

/// TASK-797 native core of `logic_studio_apply_command`: the
/// public `logic.apply_command` contract on the focused graph
/// with the session + revision guards. The command applies on a
/// clone through the model's own `apply`; success commits the
/// clone as the live session copy, records the mechanical
/// inverse in the session operation log (the GUI undo history)
/// and re-registers the graph for evaluation. The effect echoes
/// the inverse, byte-identical to the native service's.
pub fn logic_studio_apply_command_inner(
    logical_path: &str,
    command_json: &str,
    expected_revision: Option<&str>,
    include_snapshot: bool,
) -> String {
    let requested = crate::normalize_logical_path(logical_path);
    let mut next = match guard_focused_graph(&requested) {
        Ok(doc) => doc,
        Err(error) => return error,
    };
    let before_revision = logic_graph_revision(&next);
    if let Some(expected) = expected_revision
        && expected != before_revision
    {
        return logic_revision_conflict_error(expected, &before_revision);
    }
    let command: LogicCommand = match serde_json::from_str(command_json) {
        Ok(command) => command,
        Err(error) => {
            return logic_public_error_json(&LogicPublicError::invalid_input(format!(
                "--command-json is not a LogicCommand: {error}"
            )));
        }
    };
    let inverse = match editor_model::logic_operation_log::apply(&mut next, &command) {
        Ok(inverse) => inverse,
        Err(error) => {
            return logic_public_error_json(&LogicPublicError::from_logic_command_error(&error));
        }
    };
    let after_revision = logic_graph_revision(&next);
    if after_revision == before_revision {
        return logic_error_json(serde_json::json!({
            "code": "effect_no_op",
            "message": "logic.apply_command made no change: the logic graph is unchanged; nothing was committed",
        }));
    }
    let snapshot = if include_snapshot {
        match serde_json::to_value(&next) {
            Ok(state) => Some(state),
            Err(error) => {
                return logic_store_error(format!("logic graph snapshot failed: {error}"));
            }
        }
    } else {
        None
    };
    let summary = logic_graph_summary(&next);
    crate::logic_state::with_logic_graph_mut(|doc| {
        *doc = Some(next.clone());
    });
    crate::logic_state::with_logic_log_mut(|log| {
        log.record(&command, inverse.clone());
    });
    crate::logic_evaluator::register_logic_graph(next);
    let response_mode = if include_snapshot {
        "snapshot"
    } else {
        "delta"
    };
    let mut payload = serde_json::json!({
        "ok": true,
        "revision": after_revision,
        "asset_id": summary["asset_id"],
        "logical_path": summary["logical_path"],
        "version": summary["version"],
        "node_count": summary["node_count"],
        "edge_count": summary["edge_count"],
        "delta": {
            "before_revision": before_revision,
            "after_revision": after_revision,
            "changed": ["logic_graph"],
        },
        "response_mode": response_mode,
        "inverse": inverse,
    });
    if let Some(state) = snapshot {
        payload["state"] = state;
    }
    payload.to_string()
}

/// TASK-797 native core of `logic_studio_validate`: the public
/// `logic.validate` contract on the focused graph (read-only).
/// Issues come from the model's own `validate_logic_graph`
/// against the production evaluator registry — the same list the
/// GUI validation poll and the native service report.
pub fn logic_studio_validate_inner(logical_path: &str) -> String {
    let requested = crate::normalize_logical_path(logical_path);
    let doc = match guard_focused_graph(&requested) {
        Ok(doc) => doc,
        Err(error) => return error,
    };
    let issues = crate::logic_validation::validate_logic_graph(
        &doc,
        crate::logic_evaluator::global_node_registry(),
    );
    let valid = issues.is_empty();
    let listed: Vec<serde_json::Value> = issues
        .iter()
        .map(|issue| serde_json::to_value(issue).expect("validation issue serializes"))
        .collect();
    serde_json::json!({
        "ok": true,
        "logical_path": doc.logical_path,
        "asset_id": doc.asset_id,
        "valid": valid,
        "issues": listed,
    })
    .to_string()
}

/// TASK-797 native core of `logic_studio_bind`: the public
/// `logic.bind` contract on the focused scene with the graph +
/// scene session guards and both revision CAS tokens. Writes
/// (or replaces) the entity's `editor.LogicBinding` component
/// with the focused graph's `{asset_id, version}` — the model's
/// own projection the native service and the GUI store — on a
/// clone, committing only when the scene actually changes.
pub fn logic_studio_bind_inner(
    entity_id: &str,
    logical_path: &str,
    expected_scene_id: Option<&str>,
    expected_revision: Option<&str>,
    include_snapshot: bool,
) -> String {
    let requested = crate::normalize_logical_path(logical_path);
    let graph = match guard_focused_graph(&requested) {
        Ok(doc) => doc,
        Err(error) => return error,
    };
    let Some(mut next) = crate::scene_session::snapshot_active_doc() else {
        return logic_scene_session_changed_error(expected_scene_id, None);
    };
    if let Some(expected) = expected_scene_id
        && expected != next.scene_id
    {
        return logic_scene_session_changed_error(expected_scene_id, Some(&next));
    }
    let before_revision = match logic_scene_revision(&next) {
        Ok(revision) => revision,
        Err(message) => return logic_store_error(message),
    };
    if let Some(expected) = expected_revision
        && expected != before_revision
    {
        return logic_scene_revision_conflict_error(expected, &before_revision);
    }
    let component =
        crate::logic_graph::editor_logic_binding_component(&crate::logic_graph::LogicInstance {
            asset_id: graph.asset_id.clone(),
            version: graph.version,
        });
    let previous = {
        let stable = crate::document::StableId::new(entity_id);
        let Some(entity) = next.entities.iter_mut().find(|e| e.id == stable) else {
            return logic_public_error_json(&LogicPublicError::not_found(entity_id));
        };
        match entity
            .components
            .iter_mut()
            .find(|c| c.type_id.as_str() == LOGIC_BINDING_TYPE_ID)
        {
            Some(existing) => {
                let old = existing.clone();
                existing.values = component.values.clone();
                Some(old)
            }
            None => {
                entity.components.push(component.clone());
                None
            }
        }
    };
    let after_revision = match logic_scene_revision(&next) {
        Ok(revision) => revision,
        Err(message) => return logic_store_error(message),
    };
    if after_revision == before_revision {
        return logic_error_json(serde_json::json!({
            "code": "effect_no_op",
            "message": "logic.bind made no change: the entity already binds this graph at this version; nothing was committed",
        }));
    }
    let snapshot = if include_snapshot {
        match serde_json::to_value(&next) {
            Ok(state) => Some(state),
            Err(error) => {
                return logic_store_error(format!("scene state snapshot failed: {error}"));
            }
        }
    } else {
        None
    };
    let scene_id = next.scene_id.clone();
    let committed = crate::scene_session::with_active_doc_mut(|doc| {
        *doc = next.clone();
    });
    if committed.is_none() {
        return logic_scene_session_changed_error(expected_scene_id, None);
    }
    crate::scene_state::mark_dirty();
    let response_mode = if include_snapshot {
        "snapshot"
    } else {
        "delta"
    };
    let mut payload = serde_json::json!({
        "ok": true,
        "revision": after_revision,
        "scene_id": scene_id,
        "entity_id": entity_id,
        "delta": {
            "before_revision": before_revision,
            "after_revision": after_revision,
            "changed": ["entities"],
        },
        "response_mode": response_mode,
        "component": component,
        "previous_component": previous,
    });
    if let Some(state) = snapshot {
        payload["state"] = state;
    }
    payload.to_string()
}

/// TASK-797: deterministic per-entity bits for the one-tick
/// read (FNV-1a over the stable entity id, never zero). The
/// tick attributes outputs to exactly these bits, so only the
/// evaluated entity can receive them.
fn logic_tick_bits(entity_id: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in entity_id.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    if hash == 0 { 1 } else { hash }
}

/// TASK-797: typed value of one actuator output on the wire
/// (floats/bools stay raw scalars; vectors stay `{x, y}`).
fn logic_port_value_json(value: &editor_model::runtime::PortValue) -> serde_json::Value {
    match value {
        editor_model::runtime::PortValue::Bool(b) => serde_json::json!(b),
        editor_model::runtime::PortValue::Float(f) => serde_json::json!(f),
        editor_model::runtime::PortValue::Vec2 { x, y } => {
            serde_json::json!({ "x": x, "y": y })
        }
        editor_model::runtime::PortValue::EntityRef(s) => serde_json::json!(s),
        editor_model::runtime::PortValue::Action(s) => serde_json::json!(s),
    }
}

/// TASK-797 native core of `logic_studio_tick`: evaluate the
/// graph bound to `entity_id` for one fixed tick with the given
/// held keys and return only that entity's actuator outputs.
/// No binding means nothing is evaluated.
pub fn logic_studio_tick_inner(entity_id: &str, held_keys_json: &str) -> String {
    let Some(doc) = crate::scene_session::snapshot_active_doc() else {
        return logic_scene_session_changed_error(None, None);
    };
    let stable = crate::document::StableId::new(entity_id);
    let Some(entity) = doc.entities.iter().find(|e| e.id == stable) else {
        return logic_public_error_json(&LogicPublicError::not_found(entity_id));
    };
    let binding = entity
        .components
        .iter()
        .find(|c| c.type_id.as_str() == LOGIC_BINDING_TYPE_ID);
    let Some(binding) = binding else {
        return serde_json::json!({
            "ok": true,
            "entity_id": entity_id,
            "bound": false,
            "asset_id": null,
            "version": null,
            "held_keys": [],
            "outputs": [],
        })
        .to_string();
    };
    let asset_id = binding
        .values
        .get("asset_id")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let version = binding
        .values
        .get("version")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;
    let held_values: serde_json::Value = match serde_json::from_str(held_keys_json) {
        Ok(value) => value,
        Err(error) => {
            return logic_public_error_json(&LogicPublicError::invalid_input(format!(
                "held keys are not a JSON array of strings: {error}"
            )));
        }
    };
    let Some(held_items) = held_values.as_array() else {
        return logic_public_error_json(&LogicPublicError::invalid_input(
            "held keys are not a JSON array of strings",
        ));
    };
    let mut held_keys: HashSet<String> = HashSet::new();
    for item in held_items {
        match item.as_str() {
            Some(key) => {
                held_keys.insert(key.to_string());
            }
            None => {
                return logic_public_error_json(&LogicPublicError::invalid_input(
                    "held keys are not a JSON array of strings",
                ));
            }
        }
    }
    let bits = logic_tick_bits(entity_id);
    let outputs = match crate::logic_evaluator::evaluate_logic_binding_headless(
        &asset_id, version, bits, &held_keys,
    ) {
        Ok(outputs) => outputs,
        Err(crate::logic_evaluator::LogicError::AssetNotFound(_)) => {
            return logic_public_error_json(&LogicPublicError::not_found(&asset_id));
        }
        Err(error) => {
            return logic_public_error_json(&LogicPublicError::invalid_input(error.to_string()));
        }
    };
    let listed: Vec<serde_json::Value> = outputs
        .iter()
        .map(|output| {
            serde_json::json!({
                "field": output.field,
                "value": logic_port_value_json(&output.value),
            })
        })
        .collect();
    let mut held_list: Vec<&String> = held_keys.iter().collect();
    held_list.sort();
    serde_json::json!({
        "ok": true,
        "entity_id": entity_id,
        "bound": true,
        "asset_id": asset_id,
        "version": version,
        "held_keys": held_list,
        "outputs": listed,
    })
    .to_string()
}

/// TASK-797: read the focused graphic-session scene/graph
/// identity and revisions.
#[wasm_bindgen]
pub fn get_logic_studio() -> String {
    get_logic_studio_inner()
}

/// TASK-797: resolve a logic logical path against the
/// in-session catalog.
#[wasm_bindgen]
pub fn logic_studio_open_target(logical_path: &str) -> String {
    logic_studio_open_target_inner(logical_path)
}

/// TASK-797: guarded `logic.apply_command` on the focused graph.
#[wasm_bindgen]
pub fn logic_studio_apply_command(
    logical_path: &str,
    command_json: &str,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    logic_studio_apply_command_inner(
        logical_path,
        command_json,
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// TASK-797: guarded `logic.validate` on the focused graph.
#[wasm_bindgen]
pub fn logic_studio_validate(logical_path: &str) -> String {
    logic_studio_validate_inner(logical_path)
}

/// TASK-797: guarded `logic.bind` on the focused scene.
#[wasm_bindgen]
pub fn logic_studio_bind(
    entity_id: &str,
    logical_path: &str,
    expected_scene_id: Option<String>,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    logic_studio_bind_inner(
        entity_id,
        logical_path,
        expected_scene_id.as_deref(),
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// TASK-797: one fixed evaluation tick for a bound entity.
#[wasm_bindgen]
pub fn logic_studio_tick(entity_id: &str, held_keys_json: &str) -> String {
    logic_studio_tick_inner(entity_id, held_keys_json)
}
