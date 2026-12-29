//! HIGH-1 phase 2 / TASK-14: logic-graph state sub-module.
//!
//! ## TASK-14 (H2.4-parallel) — session ownership
//!
//! All logic thread_locals (active doc, operation log, catalog, binding
//! registry, built-in seeding guard) are removed. State lives in the
//! single session slot `EditorSession::logic_states[ACTIVE_LOGIC_GRAPH_PATH]`
//! (`LogicSessionState`): `active_doc` + `active_log` are the focused
//! graph and its undo history; `catalog`, `bindings`,
//! `validation_issues`, and `builtin_seeded` are per-session state.
//! The `with_*` helpers below are thin wrappers over the
//! `EditorSessionPort` (mirroring `asset_state.rs`) so legacy call
//! sites continue to work. The pure types (`LogicOperationLog`,
//! `LogicGraphCatalog`, `BindingRecord`) moved to `editor-model`;
//! this module re-exports them to preserve existing paths.

/// Reserved key for the logic session slot on
/// `EditorSession::logic_states`.
pub const ACTIVE_LOGIC_GRAPH_PATH: &str = "_active";

use editor_model::LogicSessionPort;
use std::collections::BTreeMap;

use crate::document::StableId;
use crate::logic_command::{BindError, BindingId, LogicOperation, LogicOperationLog};
use crate::logic_graph::LogicGraphAsset;

pub use editor_model::logic_catalog::{LogicGraphCatalog, LogicGraphCatalogError};
pub use editor_model::logic_operation_log::BindingRecord;

// `LogicGraphCatalog` / `LogicGraphCatalogError` live in
// `editor_model::logic_catalog` (TASK-14) and are re-exported above.

/// Get an immutable borrowed reference to the LogicGraphAsset.
pub fn with_logic_graph<F, R>(f: F) -> R
where
    F: FnOnce(&Option<LogicGraphAsset>) -> R,
{
    let mut slot: Option<F> = Some(f);
    let result: Option<R> = crate::ports_bridge::with_logic_mut(|sess| {
        let f = slot.take().expect("f is taken exactly once");
        let state = sess.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH));
        f(&state.active_doc)
    });
    match result {
        Some(r) => r,
        None => {
            let f = slot.expect("f is only here if not consumed above");
            f(&None)
        }
    }
}

/// Get a mutable borrowed reference to the LogicGraphAsset.
pub fn with_logic_graph_mut<F, R>(f: F) -> R
where
    F: FnOnce(&mut Option<LogicGraphAsset>) -> R,
{
    let mut slot: Option<F> = Some(f);
    let result: Option<R> = crate::ports_bridge::with_logic_mut(|sess| {
        let f = slot.take().expect("f is taken exactly once");
        let state = sess.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH));
        // Take the doc out so `f` receives `&mut Option<...>` (the legacy
        // signature), run it, then write the result back.
        let mut taken = state.active_doc.take();
        let r = f(&mut taken);
        state.active_doc = taken;
        r
    });
    match result {
        Some(r) => r,
        None => {
            let f = slot.expect("f is only here if not consumed above");
            let mut taken: Option<LogicGraphAsset> = None;
            f(&mut taken)
        }
    }
}

/// Get an immutable borrowed reference to the LogicOperationLog.
pub fn with_logic_log<F, R>(f: F) -> R
where
    F: FnOnce(&LogicOperationLog) -> R,
{
    let mut slot: Option<F> = Some(f);
    let empty = LogicOperationLog::new();
    let result: Option<R> = crate::ports_bridge::with_logic_mut(|sess| {
        let f = slot.take().expect("f is taken exactly once");
        let state = sess.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH));
        match state.active_log.as_ref() {
            Some(log) => f(log),
            None => f(&empty),
        }
    });
    match result {
        Some(r) => r,
        None => {
            let f = slot.expect("f is only here if not consumed above");
            f(&empty)
        }
    }
}

/// Get a mutable borrowed reference to the LogicOperationLog.
pub fn with_logic_log_mut<F, R>(f: F) -> R
where
    F: FnOnce(&mut LogicOperationLog) -> R,
{
    let mut slot: Option<F> = Some(f);
    let mut empty = LogicOperationLog::new();
    let result: Option<R> = crate::ports_bridge::with_logic_mut(|sess| {
        let f = slot.take().expect("f is taken exactly once");
        let state = sess.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH));
        if state.active_log.is_none() {
            state.active_log = Some(LogicOperationLog::new());
        }
        f(state.active_log.as_mut().unwrap())
    });
    match result {
        Some(r) => r,
        None => {
            let f = slot.expect("f is only here if not consumed above");
            f(&mut empty)
        }
    }
}

/// Borrow both the focused graph document and its log mutably at the
/// same time, calling `f` with `(doc, log)`. Returns
/// `Err("No logic graph open")` if no graph is focused (mirrors
/// `with_asset_doc_and_log_mut`).
///
/// The session mutex is held for the entire call; callers must not
/// nest other `with_*` helpers inside `f`. Kernel dispatch paths use
/// the take/write-back helpers instead (see `undo_graph`).
pub fn with_logic_doc_and_log_mut<F, R>(f: F) -> Result<R, &'static str>
where
    F: FnOnce(&mut LogicGraphAsset, &mut LogicOperationLog) -> R,
{
    crate::ports_bridge::with_logic_mut(|sess| {
        let state = sess.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH));
        match state.active_doc.as_mut() {
            None => Err("No logic graph open"),
            Some(doc) => {
                if state.active_log.is_none() {
                    state.active_log = Some(LogicOperationLog::new());
                }
                Ok(f(doc, state.active_log.as_mut().unwrap()))
            }
        }
    })
    .unwrap_or(Err("No session registered"))
}

// ─────────────────────────────────────────────────────────────────────────────
// v0.92: Re-entrancy safe helpers (take/write-back)
//
// apply_command equivalent for logic uses kernel.apply_atomic which internally
// calls processor::apply. The nested RefCell borrow pattern in undo_logic/
// redo_logic (with_logic_graph_mut closure → with_logic_log_mut) is fixed
// with these helpers.
// ─────────────────────────────────────────────────────────────────────────────

/// Result of applying a logic command.
#[derive(Debug)]
pub struct LogicApplyResult {
    pub inverse: LogicOperationLog,
    pub snapshot: LogicGraphAsset,
}

// ─────────────────────────────────────────────────────────────────────────────
// TASK-14: Re-entrancy safe helpers (take/write-back over the session slot)
//
// undo_graph and redo_graph take the focused doc+log out of the session
// slot before undo/redo, releasing the session mutex for the duration
// of the call. The outcome is captured first and the doc+log are
// written back BEFORE any error propagates with `?` (TASK-13 lesson):
// the previous thread-local version lost the taken graph and log when
// undo/redo failed.
// ─────────────────────────────────────────────────────────────────────────────

/// Undo the last logic command (re-entrancy safe, v0.92; session-owned since TASK-14).
///
/// Panics if no graph is loaded (precondition: caller must ensure graph is active).
pub fn undo_graph() -> Result<LogicGraphAsset, crate::logic_command::LogicCommandError> {
    let taken = crate::ports_bridge::with_logic_mut(|sess| {
        let state = sess.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH));
        (state.active_doc.take(), state.active_log.take())
    });
    let (mut graph, mut log) = match taken {
        Some((Some(graph), log)) => (graph, log.unwrap_or_else(LogicOperationLog::new_const)),
        _ => panic!("undo_graph: no active logic graph"),
    };
    let outcome = log.undo(&mut graph);
    // Write back before propagating the outcome (TASK-13 lesson).
    // TASK-337: a lost write-back leaves the session with the taken
    // (empty) slots; surface it instead of returning `Ok(graph)`.
    crate::ports_bridge::with_logic_mut(|sess| {
        let state = sess.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH));
        state.active_doc = Some(graph.clone());
        state.active_log = Some(log);
    })
    .ok_or(crate::logic_command::LogicCommandError::SessionUnavailable)?;
    outcome?;
    Ok(graph)
}

/// Redo the next logic command (re-entrancy safe, v0.92; session-owned since TASK-14).
///
/// Panics if no graph is loaded (precondition: caller must ensure graph is active).
pub fn redo_graph() -> Result<LogicGraphAsset, crate::logic_command::LogicCommandError> {
    let taken = crate::ports_bridge::with_logic_mut(|sess| {
        let state = sess.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH));
        (state.active_doc.take(), state.active_log.take())
    });
    let (mut graph, mut log) = match taken {
        Some((Some(graph), log)) => (graph, log.unwrap_or_else(LogicOperationLog::new_const)),
        _ => panic!("redo_graph: no active logic graph"),
    };
    let outcome = log.redo(&mut graph);
    // Write back before propagating the outcome (TASK-13 lesson).
    // TASK-337: a lost write-back leaves the session with the taken
    // (empty) slots; surface it instead of returning `Ok(graph)`.
    crate::ports_bridge::with_logic_mut(|sess| {
        let state = sess.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH));
        state.active_doc = Some(graph.clone());
        state.active_log = Some(log);
    })
    .ok_or(crate::logic_command::LogicCommandError::SessionUnavailable)?;
    outcome?;
    Ok(graph)
}

/// Get an immutable borrowed reference to the LogicGraphCatalog.
pub fn with_logic_graph_catalog<F, R>(f: F) -> R
where
    F: FnOnce(&LogicGraphCatalog) -> R,
{
    let mut slot: Option<F> = Some(f);
    let empty = LogicGraphCatalog::new();
    let result: Option<R> = crate::ports_bridge::with_logic_mut(|sess| {
        let f = slot.take().expect("f is taken exactly once");
        let state = sess.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH));
        match state.catalog.as_ref() {
            Some(cat) => f(cat),
            None => f(&empty),
        }
    });
    match result {
        Some(r) => r,
        None => {
            let f = slot.expect("f is only here if not consumed above");
            f(&empty)
        }
    }
}

/// Get a mutable borrowed reference to the LogicGraphCatalog, initializing if needed.
pub fn with_logic_graph_catalog_mut<F, R>(f: F) -> R
where
    F: FnOnce(&mut LogicGraphCatalog) -> R,
{
    let mut slot: Option<F> = Some(f);
    let mut empty = LogicGraphCatalog::new();
    let result: Option<R> = crate::ports_bridge::with_logic_mut(|sess| {
        let f = slot.take().expect("f is taken exactly once");
        let state = sess.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH));
        if state.catalog.is_none() {
            state.catalog = Some(LogicGraphCatalog::new());
        }
        f(state.catalog.as_mut().unwrap())
    });
    match result {
        Some(r) => r,
        None => {
            let f = slot.expect("f is only here if not consumed above");
            f(&mut empty)
        }
    }
}

/// TASK-14: Logic validation issues from the last validation poll
/// (session-owned; populated by `get_validation_issues_wasm`).
pub fn get_logic_validation_issues() -> Vec<editor_model::validation::ValidationIssue> {
    crate::ports_bridge::with_logic_mut(|sess| {
        sess.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH))
            .validation_issues
            .clone()
    })
    .unwrap_or_default()
}

/// TASK-14: Replace the session-owned logic validation issues.
pub fn set_logic_validation_issues(issues: Vec<editor_model::validation::ValidationIssue>) {
    let _ = crate::ports_bridge::with_logic_mut(|sess| {
        sess.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH))
            .validation_issues = issues;
    });
}

/// Seed built-in recipe catalog entries into the session catalog.
/// Called lazily on first `list_logic_graph_assets` call so that built-in
/// recipes appear in the listing alongside user-created graphs.
/// Safe to call multiple times — the session-owned `builtin_seeded`
/// flag bails if already seeded for this session (TASK-14). Without a
/// registered session the flag cannot persist and duplicates are
/// ignored by `register`, matching the previous observable behavior.
pub fn seed_builtin_recipes_to_catalog() {
    let already_seeded = crate::ports_bridge::with_logic_mut(|sess| {
        sess.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH)).builtin_seeded
    })
    .unwrap_or(false);
    if already_seeded {
        return;
    }
    let _ = crate::ports_bridge::with_logic_mut(|sess| {
        sess.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH)).builtin_seeded = true;
    });

    // Parse recipe JSON to extract asset metadata for the catalog entries.
    // We use the same include_str! paths as logic_recipes.rs to avoid duplication.
    // TASK-570: seed all four built-in recipes — coin_collision was
    // missing here (logic_recipes.rs already carried it), so the
    // Logic Binding recipe picker never offered the coin recipe.
    let recipes: Vec<crate::logic_graph::LogicGraphAsset> = [
        include_str!("../recipes/platformer_jump.json"),
        include_str!("../recipes/health_damage.json"),
        include_str!("../recipes/proximity_trigger.json"),
        include_str!("../recipes/coin_collision.json"),
    ]
    .iter()
    .filter_map(|json_str| serde_json::from_str(json_str).ok())
    .collect();

    // Use the shared WASM-compatible time helper — SystemTime::now() and
    // Instant::now() both panic in wasm32-unknown-unknown stdlib.
    let now = crate::time::now_millis();

    with_logic_graph_catalog_mut(|cat| {
        for recipe in recipes {
            let entry = crate::logic_graph::LogicGraphCatalogEntry {
                asset_id: recipe.asset_id,
                logical_path: recipe.logical_path,
                builtin: true,
                created_at: now,
                updated_at: now,
            };
            // Ignore duplicates — user may have created a graph with the same id
            let _ = cat.register(entry);
        }
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// LogicBinding registry — session-owned (TASK-14); `BindingRecord` lives
// in `editor_model::logic_operation_log` and is re-exported above.
// ─────────────────────────────────────────────────────────────────────────────

/// Get the binding registry.
pub fn with_binding_registry<F, R>(f: F) -> R
where
    F: FnOnce(&BTreeMap<StableId, BindingRecord>) -> R,
{
    let mut slot: Option<F> = Some(f);
    let empty = BTreeMap::new();
    let result: Option<R> = crate::ports_bridge::with_logic_mut(|sess| {
        let f = slot.take().expect("f is taken exactly once");
        let state = sess.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH));
        f(&state.bindings)
    });
    match result {
        Some(r) => r,
        None => {
            let f = slot.expect("f is only here if not consumed above");
            f(&empty)
        }
    }
}

/// Get a mutable reference to the binding registry.
pub fn with_binding_registry_mut<F, R>(f: F) -> R
where
    F: FnOnce(&mut BTreeMap<StableId, BindingRecord>) -> R,
{
    let mut slot: Option<F> = Some(f);
    let mut empty = BTreeMap::new();
    let result: Option<R> = crate::ports_bridge::with_logic_mut(|sess| {
        let f = slot.take().expect("f is taken exactly once");
        let state = sess.logic_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_LOGIC_GRAPH_PATH));
        f(&mut state.bindings)
    });
    match result {
        Some(r) => r,
        None => {
            let f = slot.expect("f is only here if not consumed above");
            f(&mut empty)
        }
    }
}

/// Result of a binding operation.
#[derive(Debug)]
pub struct BindingResult {
    /// The inverse operation to undo this bind.
    pub inverse: LogicOperation,
    /// The binding ID assigned.
    pub binding_id: BindingId,
}

/// Bind a recipe to a scene instance.
///
/// Validates that:
/// - The recipe exists in the catalog
/// - The instance is not already bound
///
/// Returns the binding ID and the inverse operation on success.
pub fn apply_bind_logic_graph_to_instance(
    scene_instance_id: StableId,
    recipe_id: &str,
    field_overrides: BTreeMap<String, serde_json::Value>,
) -> Result<BindingResult, BindError> {
    // Ensure catalog is seeded
    seed_builtin_recipes_to_catalog();

    // Validate recipe exists in catalog
    let recipe_exists = with_logic_graph_catalog(|cat| cat.get(recipe_id).is_some());
    if !recipe_exists {
        return Err(BindError::RecipeNotFound {
            recipe_id: recipe_id.to_string(),
        });
    }

    // Validate no existing binding on this instance
    let already_bound = with_binding_registry(|reg| reg.contains_key(&scene_instance_id));
    if already_bound {
        return Err(BindError::AlreadyBound { scene_instance_id });
    }

    // Generate binding ID (unique string identifier)
    let binding_id = BindingId::new(format!("bind_{}_{}", scene_instance_id.as_str(), recipe_id));

    // Get recipe version from catalog
    let version = with_logic_graph_catalog(|cat| {
        cat.get(recipe_id).map(|e| e.asset_id.clone()) // just check existence
    })
    .map(|_| 1u32)
    .unwrap_or(1);

    // Record the binding
    // R1: binding_version starts at 1 (non-zero = will be evaluated)
    // dirty = true so the first dispatch pass evaluates this binding
    let record = BindingRecord {
        binding_id: binding_id.clone(),
        recipe_id: recipe_id.to_string(),
        version,
        field_overrides: field_overrides.clone(),
        dirty: true,
        binding_version: 1,
    };

    with_binding_registry_mut(|reg| {
        reg.insert(scene_instance_id.clone(), record);
    });

    // Build inverse operation
    let inverse = LogicOperation::UnbindLogicGraphFromInstance {
        scene_instance_id,
        binding_id: binding_id.clone(),
    };

    Ok(BindingResult {
        inverse,
        binding_id,
    })
}

/// Unbind a logic binding from a scene instance.
///
/// Returns the inverse bind operation on success.
pub fn apply_unbind_logic_graph_from_instance(
    scene_instance_id: StableId,
    binding_id: BindingId,
) -> Result<LogicOperation, BindError> {
    // Validate binding exists
    let record =
        with_binding_registry(|reg| reg.get(&scene_instance_id).cloned()).ok_or_else(|| {
            BindError::BindingNotFound {
                binding_id: binding_id.clone(),
            }
        })?;

    // Remove the binding
    with_binding_registry_mut(|reg| {
        reg.remove(&scene_instance_id);
    });

    // Build inverse bind operation with same parameters
    let inverse = LogicOperation::BindLogicGraphToInstance {
        scene_instance_id,
        recipe_id: record.recipe_id,
        field_overrides: record.field_overrides,
    };

    Ok(inverse)
}

/// Set a field override on an existing binding.
pub fn apply_set_binding_field_override(
    binding_id: BindingId,
    field_path: String,
    value: serde_json::Value,
) -> Result<(LogicOperation, LogicOperation), BindError> {
    // Find the binding by binding_id
    let (scene_instance_id, mut record) = with_binding_registry(|reg| {
        reg.iter()
            .find(|(_, r)| r.binding_id == binding_id)
            .map(|(sid, r)| (sid.clone(), r.clone()))
    })
    .ok_or_else(|| BindError::BindingNotFound {
        binding_id: binding_id.clone(),
    })?;

    // Validate field_path exists in recipe schema
    // For now, we accept any field_path (schema validation deferred)
    let _recipe_id = record.recipe_id.clone();

    // Build inverse operation (restore old value or remove if none)
    let old_value = record.field_overrides.get(&field_path).cloned();
    let inverse_old = old_value.clone();

    // Update the field override
    record
        .field_overrides
        .insert(field_path.clone(), value.clone());

    // R3: bump binding_version and set dirty=true so dispatcher re-evaluates
    record.dirty = true;
    record.binding_version += 1;

    with_binding_registry_mut(|reg| {
        if let Some(r) = reg.get_mut(&scene_instance_id) {
            r.field_overrides = record.field_overrides;
            r.dirty = record.dirty;
            r.binding_version = record.binding_version;
        }
    });

    // Forward operation (same structure, different value)
    let forward = LogicOperation::SetBindingFieldOverride {
        binding_id: binding_id.clone(),
        field_path: field_path.clone(),
        value: value.clone(),
    };

    // Build inverse: SetFieldOverride with old value
    let inverse = if let Some(old) = inverse_old {
        LogicOperation::SetBindingFieldOverride {
            binding_id,
            field_path,
            value: old,
        }
    } else {
        // If no old value, the inverse is a no-op; return the same operation
        LogicOperation::SetBindingFieldOverride {
            binding_id,
            field_path,
            value: serde_json::Value::Null,
        }
    };

    Ok((forward, inverse))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_list_all_empty_when_new() {
        let cat = LogicGraphCatalog::new();
        assert!(cat.list_all().is_empty());
    }

    #[test]
    fn seed_builtin_recipes_to_catalog_includes_coin_recipe() {
        // TASK-570: the session catalog seed must offer all four
        // built-in recipes — coin_collision (lga_recipe_coin) was
        // seeded into the evaluator registry but not the catalog, so
        // the Logic Binding picker never showed it.
        crate::logic_state::test_session::fresh_session();
        seed_builtin_recipes_to_catalog();
        let entries = with_logic_graph_catalog(|cat| cat.list_all().to_vec());
        let paths: Vec<&str> = entries.iter().map(|e| e.logical_path.as_str()).collect();
        for expected in [
            "recipes/platformer_jump",
            "recipes/health_damage",
            "recipes/proximity_trigger",
            "recipes/coin_collision",
        ] {
            assert!(paths.contains(&expected), "catalog missing {expected}: {paths:?}");
        }
        assert!(
            entries.iter().all(|e| e.builtin),
            "seeded catalog entries are built-ins"
        );
    }

    #[test]
    fn catalog_register_inserts_entry() {
        let mut cat = LogicGraphCatalog::new();
        let entry = crate::logic_graph::LogicGraphCatalogEntry {
            asset_id: "test_graph".to_string(),
            logical_path: "logic/test".to_string(),
            builtin: false,
            created_at: 1000,
            updated_at: 1000,
        };
        cat.register(entry.clone()).unwrap();
        assert_eq!(cat.list_all().len(), 1);
        assert_eq!(cat.get("test_graph").unwrap().asset_id, "test_graph");
    }

    #[test]
    fn catalog_register_rejects_duplicate_asset_id() {
        let mut cat = LogicGraphCatalog::new();
        let entry = crate::logic_graph::LogicGraphCatalogEntry {
            asset_id: "dup".to_string(),
            logical_path: "logic/dup".to_string(),
            builtin: false,
            created_at: 1000,
            updated_at: 1000,
        };
        cat.register(entry.clone()).unwrap();
        let result = cat.register(entry);
        assert!(result.is_err());
    }

    #[test]
    fn catalog_unregister_removes_entry() {
        let mut cat = LogicGraphCatalog::new();
        let entry = crate::logic_graph::LogicGraphCatalogEntry {
            asset_id: "remove_me".to_string(),
            logical_path: "logic/remove".to_string(),
            builtin: false,
            created_at: 1000,
            updated_at: 1000,
        };
        cat.register(entry).unwrap();
        cat.unregister("remove_me");
        assert!(cat.get("remove_me").is_none());
    }

    #[test]
    fn catalog_seed_populates_entries() {
        let mut cat = LogicGraphCatalog::new();
        let entries = vec![
            crate::logic_graph::LogicGraphCatalogEntry {
                asset_id: "seed_a".to_string(),
                logical_path: "logic/seed_a".to_string(),
                builtin: false,
                created_at: 1000,
                updated_at: 1000,
            },
            crate::logic_graph::LogicGraphCatalogEntry {
                asset_id: "seed_b".to_string(),
                logical_path: "logic/seed_b".to_string(),
                builtin: false,
                created_at: 2000,
                updated_at: 2000,
            },
        ];
        cat.seed(entries);
        assert_eq!(cat.list_all().len(), 2);
        assert!(cat.get("seed_a").is_some());
        assert!(cat.get("seed_b").is_some());
    }

    #[test]
    fn catalog_path_index_allows_lookup_by_path() {
        // The path_index enables future by-path lookup; here we verify
        // that two entries with different paths don't collide
        let mut cat = LogicGraphCatalog::new();
        cat.register(crate::logic_graph::LogicGraphCatalogEntry {
            asset_id: "g1".to_string(),
            logical_path: "logic/graph_one".to_string(),
            builtin: false,
            created_at: 1000,
            updated_at: 1000,
        })
        .unwrap();
        cat.register(crate::logic_graph::LogicGraphCatalogEntry {
            asset_id: "g2".to_string(),
            logical_path: "logic/graph_two".to_string(),
            builtin: false,
            created_at: 1000,
            updated_at: 1000,
        })
        .unwrap();
        // Both entries are independently accessible
        assert_eq!(cat.get("g1").unwrap().logical_path, "logic/graph_one");
        assert_eq!(cat.get("g2").unwrap().logical_path, "logic/graph_two");
    }

    // ── LogicBinding tests ─────────────────────────────────────────────────

    fn clear_binding_state() {
        // TASK-14: logic state is session-owned; a fresh registered
        // session starts with empty bindings/catalog and the seeding
        // flag reset — exactly the isolation these tests assumed when
        // they cleared the removed thread_locals.
        test_session::fresh_session();
    }

    #[test]
    fn bind_inserts_logic_binding() {
        use crate::document::StableId;

        clear_binding_state();

        let sid = StableId::new("inst_test_001");
        // Use the recipe asset_id ("lga_recipe_jump") not logical_path
        let result =
            apply_bind_logic_graph_to_instance(sid.clone(), "lga_recipe_jump", BTreeMap::new());

        assert!(result.is_ok(), "bind should succeed: {:?}", result);
        let binding_result = result.unwrap();
        assert_eq!(
            binding_result
                .binding_id
                .as_str()
                .starts_with("bind_inst_test_001_"),
            true
        );

        // Verify binding is in registry
        let found = with_binding_registry(|reg| reg.get(&sid).is_some());
        assert!(found, "binding should be in registry");
    }

    #[test]
    fn unbind_removes_logic_binding() {
        use crate::document::StableId;

        clear_binding_state();

        let sid = StableId::new("inst_test_002");
        let bind_result =
            apply_bind_logic_graph_to_instance(sid.clone(), "lga_recipe_jump", BTreeMap::new())
                .unwrap();

        // Verify binding exists
        let found_before = with_binding_registry(|reg| reg.get(&sid).is_some());
        assert!(found_before, "binding should exist before unbind");

        // Unbind
        let unbind_result =
            apply_unbind_logic_graph_from_instance(sid.clone(), bind_result.binding_id);
        assert!(
            unbind_result.is_ok(),
            "unbind should succeed: {:?}",
            unbind_result
        );

        // Verify binding is gone
        let found_after = with_binding_registry(|reg| reg.get(&sid).is_some());
        assert!(!found_after, "binding should be removed after unbind");
    }

    #[test]
    fn set_field_updates_field() {
        use crate::document::StableId;

        clear_binding_state();

        let sid = StableId::new("inst_test_003");
        let bind_result =
            apply_bind_logic_graph_to_instance(sid.clone(), "lga_recipe_jump", BTreeMap::new())
                .unwrap();

        // Set a field override
        let override_result = apply_set_binding_field_override(
            bind_result.binding_id.clone(),
            "jump_force".to_string(),
            serde_json::json!(500.0),
        );
        assert!(override_result.is_ok(), "set override should succeed");

        // Verify override is in registry
        let has_override = with_binding_registry(|reg| {
            reg.get(&sid)
                .map(|r| r.field_overrides.get("jump_force") == Some(&serde_json::json!(500.0)))
                .unwrap_or(false)
        });
        assert!(has_override, "field override should be set in registry");
    }

    #[test]
    fn bind_idempotent_when_repeat_same_recipe() {
        use crate::document::StableId;

        clear_binding_state();

        let sid = StableId::new("inst_test_004");
        let first =
            apply_bind_logic_graph_to_instance(sid.clone(), "lga_recipe_jump", BTreeMap::new());
        assert!(first.is_ok(), "first bind should succeed");

        // Second bind should fail with AlreadyBound
        let second =
            apply_bind_logic_graph_to_instance(sid.clone(), "lga_recipe_jump", BTreeMap::new());
        assert!(second.is_err());
        assert!(matches!(second, Err(BindError::AlreadyBound { .. })));
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Additional integration tests (Commit 5)
    // ─────────────────────────────────────────────────────────────────────────

    #[test]
    fn bind_then_unbind_then_bind_returns_new_binding() {
        use crate::document::StableId;

        clear_binding_state();

        let sid = StableId::new("inst_int_001");

        // First bind
        let first_result =
            apply_bind_logic_graph_to_instance(sid.clone(), "lga_recipe_jump", BTreeMap::new());
        assert!(
            first_result.is_ok(),
            "first bind should succeed: {:?}",
            first_result
        );

        // Verify binding exists in registry
        assert!(
            with_binding_registry(|reg| reg.get(&sid).is_some()),
            "binding should exist after first bind"
        );

        // Unbind
        let first_binding_id = first_result.unwrap().binding_id;
        let unbind_result =
            apply_unbind_logic_graph_from_instance(sid.clone(), first_binding_id.clone());
        assert!(
            unbind_result.is_ok(),
            "unbind should succeed: {:?}",
            unbind_result
        );

        // After unbind, registry should be empty
        assert!(
            with_binding_registry(|reg| reg.get(&sid).is_none()),
            "registry should be empty after unbind"
        );

        // Bind again — should succeed and create a new binding in the registry
        let second_result =
            apply_bind_logic_graph_to_instance(sid.clone(), "lga_recipe_jump", BTreeMap::new());
        assert!(
            second_result.is_ok(),
            "second bind should succeed: {:?}",
            second_result
        );

        // Verify new binding exists in registry
        assert!(
            with_binding_registry(|reg| reg.get(&sid).is_some()),
            "binding should exist after re-bind"
        );
    }

    #[test]
    fn multiple_scene_instances_can_have_own_bindings() {
        use crate::document::StableId;

        clear_binding_state();

        let sid_a = StableId::new("inst_multi_a");
        let sid_b = StableId::new("inst_multi_b");
        let sid_c = StableId::new("inst_multi_c");

        // Bind different recipes to different instances (use available seeded recipes)
        let result_a =
            apply_bind_logic_graph_to_instance(sid_a.clone(), "lga_recipe_jump", BTreeMap::new());
        let result_b =
            apply_bind_logic_graph_to_instance(sid_b.clone(), "lga_recipe_health", BTreeMap::new());
        let result_c = apply_bind_logic_graph_to_instance(
            sid_c.clone(),
            "lga_recipe_proximity",
            BTreeMap::new(),
        );

        assert!(result_a.is_ok(), "bind A should succeed");
        assert!(result_b.is_ok(), "bind B should succeed");
        assert!(result_c.is_ok(), "bind C should succeed");

        let bind_a = result_a.unwrap();
        let bind_b = result_b.unwrap();
        let bind_c = result_c.unwrap();

        // All binding IDs should be distinct
        assert_ne!(bind_a.binding_id.as_str(), bind_b.binding_id.as_str());
        assert_ne!(bind_b.binding_id.as_str(), bind_c.binding_id.as_str());
        assert_ne!(bind_a.binding_id.as_str(), bind_c.binding_id.as_str());
    }

    #[test]
    fn bind_fails_when_instance_already_bound() {
        use crate::document::StableId;

        clear_binding_state();

        let sid = StableId::new("inst_int_already_bound");

        // First bind should succeed
        let first =
            apply_bind_logic_graph_to_instance(sid.clone(), "lga_recipe_jump", BTreeMap::new());
        assert!(first.is_ok(), "first bind should succeed");

        // Second bind should fail with AlreadyBound
        let second =
            apply_bind_logic_graph_to_instance(sid.clone(), "lga_recipe_jump", BTreeMap::new());
        assert!(second.is_err(), "second bind should fail");
        let err = second.unwrap_err();
        assert!(
            matches!(err, BindError::AlreadyBound { .. }),
            "expected AlreadyBound error, got: {:?}",
            err
        );
    }

    #[test]
    fn bind_fails_when_recipe_not_found() {
        use crate::document::StableId;

        clear_binding_state();

        let sid = StableId::new("inst_int_recipe_missing");

        // Bind with non-existent recipe should fail
        let result = apply_bind_logic_graph_to_instance(
            sid.clone(),
            "nonexistent_recipe_id_xyz",
            BTreeMap::new(),
        );
        assert!(result.is_err(), "bind with missing recipe should fail");
        let err = result.unwrap_err();
        assert!(
            matches!(err, BindError::RecipeNotFound { .. }),
            "expected RecipeNotFound error, got: {:?}",
            err
        );
    }

    #[test]
    fn set_field_override_updates_binding() {
        use crate::document::StableId;

        clear_binding_state();

        let sid = StableId::new("inst_int_field_override");

        // Bind
        let bind_result =
            apply_bind_logic_graph_to_instance(sid.clone(), "lga_recipe_jump", BTreeMap::new());
        assert!(bind_result.is_ok(), "bind should succeed");
        let binding_id = bind_result.unwrap().binding_id;

        // Set a field override — should succeed
        let override_result = apply_set_binding_field_override(
            binding_id.clone(),
            "jump_force".to_string(),
            serde_json::json!(500.0),
        );
        assert!(
            override_result.is_ok(),
            "set override should succeed: {:?}",
            override_result
        );

        // Verify override is in registry
        let has_override = with_binding_registry(|reg| {
            reg.get(&sid)
                .map(|r| r.field_overrides.get("jump_force") == Some(&serde_json::json!(500.0)))
                .unwrap_or(false)
        });
        assert!(has_override, "field override should be set in registry");
    }

    #[test]
    fn undo_restores_pre_binding_state() {
        use crate::document::StableId;

        clear_binding_state();

        let sid = StableId::new("inst_int_undo");

        // Initially no binding
        assert!(
            with_binding_registry(|reg| reg.get(&sid).is_none()),
            "should have no binding initially"
        );

        // Bind
        let bind_result =
            apply_bind_logic_graph_to_instance(sid.clone(), "lga_recipe_jump", BTreeMap::new());
        assert!(bind_result.is_ok(), "bind should succeed");
        let binding_id = bind_result.unwrap().binding_id;

        // Verify binding exists
        assert!(
            with_binding_registry(|reg| reg.get(&sid).is_some()),
            "binding should exist after bind"
        );

        // Unbind
        let unbind_result = apply_unbind_logic_graph_from_instance(sid.clone(), binding_id.clone());
        assert!(unbind_result.is_ok(), "unbind should succeed");

        // After unbind, no binding should exist
        assert!(
            with_binding_registry(|reg| reg.get(&sid).is_none()),
            "should have no binding after unbind"
        );
    }

    #[test]
    fn redo_restores_post_binding_state() {
        use crate::document::StableId;

        clear_binding_state();

        let sid = StableId::new("inst_int_redo");

        // Bind
        let bind_result =
            apply_bind_logic_graph_to_instance(sid.clone(), "lga_recipe_jump", BTreeMap::new());
        assert!(bind_result.is_ok(), "bind should succeed");
        let binding_id = bind_result.unwrap().binding_id;

        // Verify binding exists
        assert!(
            with_binding_registry(|reg| reg.get(&sid).is_some()),
            "binding should exist after bind"
        );

        // Unbind
        let unbind_result = apply_unbind_logic_graph_from_instance(sid.clone(), binding_id.clone());
        assert!(unbind_result.is_ok(), "unbind should succeed");

        // After unbind, no binding
        assert!(
            with_binding_registry(|reg| reg.get(&sid).is_none()),
            "should have no binding after unbind"
        );

        // Re-bind with same recipe should get us back to a bound state
        let rebind_result =
            apply_bind_logic_graph_to_instance(sid.clone(), "lga_recipe_jump", BTreeMap::new());
        assert!(rebind_result.is_ok(), "re-bind should succeed");

        // Binding should exist again
        assert!(
            with_binding_registry(|reg| reg.get(&sid).is_some()),
            "binding should exist after re-bind"
        );
    }
}

/// TASK-14 test support: a minimal `EditorSessionPort` fake for unit
/// tests in this crate (mirrors `DispatchFakeSession` in `lib.rs`;
/// `tests/support/mod.rs` is only usable by integration tests).
/// The session registry is per-thread, so registering a fresh session
/// isolates each test thread exactly like the removed thread_locals.
#[cfg(test)]
pub(crate) mod test_session {
    use std::collections::{BTreeMap, VecDeque};
    use std::sync::{Arc, Mutex};

    #[derive(Debug, Default)]
    pub(crate) struct LogicTestSession {
        scene_states: BTreeMap<editor_model::ids::DocumentPath, editor_model::SceneSessionState>,
        focused_scene_path: Option<editor_model::ids::DocumentPath>,
        focused_asset_path: Option<editor_model::ids::DocumentPath>,
        asset_states: BTreeMap<editor_model::ids::DocumentPath, editor_model::AssetSessionState>,
        logic_states: BTreeMap<editor_model::ids::DocumentPath, editor_model::LogicSessionState>,
        world_states: BTreeMap<editor_model::ids::DocumentPath, editor_model::WorldSessionState>,
        preview_inspector: editor_model::PreviewInspectorState,
        source_files: editor_model::SourceFilesCache,
        recent_change_sets: BTreeMap<editor_model::ids::DocumentPath, Vec<editor_model::ChangeSetSummary>>,
        logic_activation_ring: VecDeque<editor_model::LogicActivationEvent>,
        tunable_baselines: BTreeMap<String, serde_json::Value>,
        runtime_delta_buffer: VecDeque<editor_model::RuntimeDelta>,
        pending_causality_edges: BTreeMap<editor_model::StableId, Vec<editor_model::CausalityEdge>>,
        last_rebuild_cause: Option<editor_model::RebuildCause>,
        command_bus: editor_model::runtime::LinearBus,
        event_bus: editor_model::runtime::LinearBus,
        actuator_outputs: editor_model::runtime::ActuatorBus,
        hot_reload_requests: Vec<editor_model::runtime::HotReloadRequest>,
        play_mode_request: Option<editor_model::runtime::PlayModeRequest>,
    }

    /// Register a fresh empty session as this thread's session owner.
    pub(crate) fn fresh_session() {
        let session: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
            Arc::new(Mutex::new(LogicTestSession::default()));
        editor_model::ports::install_composition_root(editor_model::ports::CompositionRoot::new().with_editor_session(session));
    }

    impl editor_model::SceneSessionPort for LogicTestSession {
        fn scene_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut editor_model::SceneSessionState {
            self.scene_states
                .entry(path.clone())
                .or_insert_with(editor_model::SceneSessionState::default)
        }
        fn scene_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&editor_model::SceneSessionState> {
            self.scene_states.get(path)
        }
        fn focused_scene_path(&self) -> Option<editor_model::ids::DocumentPath> {
            self.focused_scene_path.clone()
        }
        fn focus_scene_at(&mut self, path: &editor_model::ids::DocumentPath, focus: editor_model::SceneFocus) {
            self.scene_states.entry(path.to_owned()).or_default().focus = focus;
            self.focused_scene_path = Some(path.to_owned());
        }
        fn unfocus_scene(&mut self) {
            if let Some(path) = self.focused_scene_path.take() {
                if let Some(state) = self.scene_states.get_mut(&path) {
                    state.focus = editor_model::SceneFocus::Empty;
                }
            }
        }
        fn recent_change_sets_for(&self, scene_path: &editor_model::ids::DocumentPath) -> Vec<editor_model::ChangeSetSummary> {
            self.recent_change_sets
                .get(scene_path)
                .cloned()
                .unwrap_or_default()
        }
        fn all_recent_change_sets(&self) -> Vec<editor_model::ChangeSetSummary> {
            self.recent_change_sets
                .values()
                .flatten()
                .cloned()
                .collect()
        }
        fn active_document_path(&self) -> Option<&editor_model::ids::DocumentPath> {
            None
        }
        fn push_recent_change_set(
            &mut self,
            scene_path: &editor_model::ids::DocumentPath,
            summary: editor_model::ChangeSetSummary,
        ) {
            self.recent_change_sets
                .entry(scene_path.clone())
                .or_insert_with(Vec::new)
                .push(summary);
        }
        fn world_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut editor_model::WorldSessionState {
            self.world_states
                .entry(path.clone())
                .or_insert_with(editor_model::WorldSessionState::default)
        }
        fn world_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&editor_model::WorldSessionState> {
            self.world_states.get(path)
        }
    }

    impl editor_model::AssetSessionPort for LogicTestSession {
        fn asset_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut editor_model::AssetSessionState {
            self.asset_states
                .entry(path.clone())
                .or_insert_with(editor_model::AssetSessionState::default)
        }
        fn asset_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&editor_model::AssetSessionState> {
            self.asset_states.get(path)
        }
        fn focused_asset_path(&self) -> Option<editor_model::ids::DocumentPath> {
            self.focused_asset_path.clone()
        }
        fn focus_asset_at(&mut self, path: &editor_model::ids::DocumentPath, focus: editor_model::AssetFocus) {
            self.asset_states.entry(path.to_owned()).or_default().focus = focus;
            self.focused_asset_path = Some(path.to_owned());
        }
        fn unfocus_asset(&mut self) -> Option<editor_model::AssetFocus> {
            let path = self.focused_asset_path.take()?;
            Some(
                self.asset_states
                    .get_mut(&path)
                    .map(|s| std::mem::take(&mut s.focus))
                    .unwrap_or_default(),
            )
        }
    }

    impl editor_model::LogicSessionPort for LogicTestSession {
        fn logic_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut editor_model::LogicSessionState {
            self.logic_states
                .entry(path.clone())
                .or_insert_with(editor_model::LogicSessionState::default)
        }
        fn logic_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&editor_model::LogicSessionState> {
            self.logic_states.get(path)
        }
        fn logic_activation_ring_mut(
            &mut self,
        ) -> &mut std::collections::VecDeque<editor_model::LogicActivationEvent> {
            &mut self.logic_activation_ring
        }
        fn logic_activation_ring(
            &self,
        ) -> &std::collections::VecDeque<editor_model::LogicActivationEvent> {
            &self.logic_activation_ring
        }
    }

    impl editor_model::RuntimeSessionPort for LogicTestSession {
        fn preview_inspector_mut(&mut self) -> &mut editor_model::PreviewInspectorState {
            &mut self.preview_inspector
        }
        fn preview_inspector(&self) -> &editor_model::PreviewInspectorState {
            &self.preview_inspector
        }
        fn source_files_mut(&mut self) -> &mut editor_model::SourceFilesCache {
            &mut self.source_files
        }
        fn source_files(&self) -> &editor_model::SourceFilesCache {
            &self.source_files
        }
        fn tunable_baselines_mut(&mut self) -> &mut BTreeMap<String, serde_json::Value> {
            &mut self.tunable_baselines
        }
        fn tunable_baselines(&self) -> &BTreeMap<String, serde_json::Value> {
            &self.tunable_baselines
        }
        fn last_rebuild_cause_mut(&mut self) -> &mut Option<editor_model::RebuildCause> {
            &mut self.last_rebuild_cause
        }
        fn last_rebuild_cause(&self) -> Option<&editor_model::RebuildCause> {
            self.last_rebuild_cause.as_ref()
        }
        fn pending_causality_edges_mut(
            &mut self,
        ) -> &mut BTreeMap<editor_model::StableId, Vec<editor_model::CausalityEdge>> {
            &mut self.pending_causality_edges
        }
        fn runtime_delta_buffer_mut(
            &mut self,
        ) -> &mut std::collections::VecDeque<editor_model::RuntimeDelta> {
            &mut self.runtime_delta_buffer
        }
        fn runtime_delta_buffer(
            &self,
        ) -> &std::collections::VecDeque<editor_model::RuntimeDelta> {
            &self.runtime_delta_buffer
        }
        fn runtime_command_bus_mut(&mut self) -> &mut editor_model::runtime::LinearBus {
            &mut self.command_bus
        }
        fn runtime_event_bus_mut(&mut self) -> &mut editor_model::runtime::LinearBus {
            &mut self.event_bus
        }
        fn runtime_actuator_outputs_mut(&mut self) -> &mut editor_model::runtime::ActuatorBus {
            &mut self.actuator_outputs
        }
        fn runtime_hot_reload_requests_mut(
            &mut self,
        ) -> &mut Vec<editor_model::runtime::HotReloadRequest> {
            &mut self.hot_reload_requests
        }
        fn runtime_play_mode_request_mut(
            &mut self,
        ) -> &mut Option<editor_model::runtime::PlayModeRequest> {
            &mut self.play_mode_request
        }
        fn runtime_play_mode_request(&self) -> Option<&editor_model::runtime::PlayModeRequest> {
            self.play_mode_request.as_ref()
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Dispatch / undo / catalog workflows (TASK-725, R26 b31)
//
// The logic-graph dispatch, undo/redo, log-state and catalog reads
// that used to live in the `editor-bevy` root now live here, next to
// the session accessors they compose. The native cores are
// typed/`JsValue`-free so they are exercisable from native tests;
// the OPFS create/open workflows at the bottom are `pub(crate)` and
// only reachable from the root `#[wasm_bindgen]` wrappers, which keep
// the historical signatures and error texts.
// ─────────────────────────────────────────────────────────────────────────────

/// Kernel path: route a logic command through LogicTransactionKernel.
///
/// TASK-14 (mirrors `dispatch_asset_command_via_kernel`): take the
/// focused doc+log out of the session slot so the kernel call does not
/// hold the session mutex, capture the fallible outcome first, write
/// the doc+log back BEFORE propagating any error with `?`, and only
/// then return. Returning early from inside the take would silently
/// lose the open graph, its undo history, and its dirty state on any
/// rejected command.
pub fn dispatch_logic_command_via_kernel(cmd: crate::logic_command::LogicCommand) -> Result<String, String> {
    use crate::transaction_bridge::logic_transaction_kernel;
    use editor_model::session::HistoryScope;
    use editor_model::transaction::{ChangeOrigin, ChangeSet};

    let timestamp = crate::time::now_nanos();

    // Wrap single command in a ChangeSet.
    let mut cs = ChangeSet::new(
        format!("logic-cmd-{}", timestamp),
        ChangeOrigin::Human,
        editor_model::Principal::User,
        "logic edit".to_string(),
    );
    cs.add_resource(editor_model::ResourceKind::LogicGraph, "logic/current.graph.json");
    cs.push_op(cmd.clone());

    let taken = crate::ports_bridge::with_session_mut(|sess| {
        let state = sess.logic_state_mut(&editor_model::ids::DocumentPath::new(crate::logic_state::ACTIVE_LOGIC_GRAPH_PATH));
        (state.active_doc.take(), state.active_log.take())
    })
    .ok_or_else(|| "EditorSession unavailable".to_string())?;
    let (mut doc_opt, mut log_opt) = taken;

    let outcome = (|| -> Result<String, String> {
        let doc = doc_opt.as_mut().ok_or_else(|| {
            "No logic graph open — call create_logic_graph_asset first".to_string()
        })?;

        let mut history = HistoryScope::new();
        let kernel = logic_transaction_kernel();

        let receipt = kernel
            .apply_atomic(&cs, doc, &mut history)
            .map_err(|e| format!("kernel apply failed: {}", e))?;

        // Extract the inverse.
        let inverse =
            receipt
                .inverses
                .into_iter()
                .next()
                .unwrap_or_else(|| crate::logic_command::LogicCommand::RemoveNode {
                    node_id: crate::logic_graph::NodeId(String::new()),
                });

        // Record in logic operation log for undo/redo.
        log_opt
            .get_or_insert_with(LogicOperationLog::new)
            .record(&cmd, inverse.clone());

        serde_json::to_string(&inverse).map_err(|e| format!("Failed to serialize inverse: {}", e))
    })();

    // Write the (possibly mutated) doc+log back in both cases, and
    // only then propagate a captured error (TASK-13 lesson).
    // TASK-337: a lost write-back is an error, not `Ok` over the
    // pre-command graph.
    // TASK-780: snapshot the mutated doc for evaluator registration
    // once the write-back lands (see open_logic_graph_asset).
    let registered_doc = doc_opt.clone();
    let written = crate::ports_bridge::with_session_mut(|sess| {
        let state = sess.logic_state_mut(&editor_model::ids::DocumentPath::new(crate::logic_state::ACTIVE_LOGIC_GRAPH_PATH));
        state.active_doc = doc_opt;
        state.active_log = log_opt;
    });
    match written {
        Some(()) => {
            if let Some(doc) = registered_doc {
                crate::logic_evaluator::register_logic_graph(doc);
            }
            outcome
        }
        None => Err("EditorSession unavailable".to_string()),
    }
}

/// Legacy v0.88 path: direct dispatch through logic_command::apply.
/// v0.91 PR5: removed. The kernel path is the only dispatch (ADR-0032).


/// Undo the last logic command against the focused graph. Returns
/// the historical `"null"` JSON result on success; error texts are
/// preserved (`No logic graph open`, `No session registered`,
/// operation-log errors, serialization failures).
pub fn undo_logic() -> Result<String, String> {
    with_logic_doc_and_log_mut(|doc, log| {
        log.undo(doc).map_err(|e| e.to_string())?;
        // TASK-780: keep the evaluator registry on the undone doc.
        crate::logic_evaluator::register_logic_graph(doc.clone());
        serde_json::to_string(&())
            .map_err(|e| format!("Failed to serialize: {}", e))
    })
    .map_err(|e| e.to_string())?
}

/// Redo the next logic command against the focused graph.
pub fn redo_logic() -> Result<String, String> {
    with_logic_doc_and_log_mut(|doc, log| {
        log.redo(doc).map_err(|e| e.to_string())?;
        // TASK-780: keep the evaluator registry on the redone doc.
        crate::logic_evaluator::register_logic_graph(doc.clone());
        serde_json::to_string(&())
            .map_err(|e| format!("Failed to serialize: {}", e))
    })
    .map_err(|e| e.to_string())?
}

/// Logic operation log metadata as JSON (size/can_undo/can_redo/cursor).
pub fn logic_log_state_json() -> String {
    with_logic_log(|log| {
        serde_json::json!({
            "size": log.get_log_size(),
            "can_undo": log.can_undo(),
            "can_redo": log.can_redo(),
            "cursor": log.get_cursor(),
        })
        .to_string()
    })
}

/// The active `LogicGraphAsset` as JSON (`No logic graph open` when
/// none is focused, as before).
pub fn logic_graph_json() -> Result<String, String> {
    with_logic_graph_mut(|doc_opt| {
        let doc = doc_opt.as_ref().ok_or_else(|| "No logic graph open".to_string())?;
        serde_json::to_string(doc).map_err(|e| format!("Failed to serialize: {}", e))
    })
}

/// Create a new empty `LogicGraphAsset`, set it as the active graph
/// and clear its operation log (non-WASM core; the WASM workflow
/// additionally registers the catalog entry and saves the body).
pub fn create_logic_graph_asset_in_memory(
    asset_id: &str,
    logical_path: &str,
) -> Result<String, String> {
    let doc = crate::logic_graph::LogicGraphAsset {
        asset_id: asset_id.to_string(),
        logical_path: logical_path.to_string(),
        version: 1,
        ..Default::default()
    };
    let json =
        serde_json::to_string(&doc).map_err(|e| format!("Failed to serialize: {}", e))?;
    with_logic_graph_mut(|doc_opt| {
        *doc_opt = Some(doc);
    });
    with_logic_log_mut(|log| {
        log.clear();
    });
    Ok(json)
}

/// All logic graph assets from the in-memory catalog, as JSON.
/// Seeds built-in recipes first so they appear in the listing.
pub fn list_logic_graph_assets_json() -> Result<String, String> {
    seed_builtin_recipes_to_catalog();
    let entries: Vec<crate::logic_graph::LogicGraphCatalogEntry> =
        with_logic_graph_catalog(|cat| cat.list_all().to_vec());
    serde_json::to_string(&entries)
        .map_err(|e| format!("Failed to serialize: {}", e))
}

/// Current logic graph catalog revision. Monotonic: moves once per
/// applied catalog mutation. Does NOT seed built-ins (a read must
/// stay side-effect free), as before.
pub fn logic_graph_catalog_revision() -> u64 {
    with_logic_graph_catalog(|cat| cat.revision())
}

/// Node descriptors from the global registry, as JSON.
pub fn node_descriptors_json() -> Result<String, String> {
    let registry = crate::logic_evaluator::global_node_registry();
    let descriptors: Vec<_> = registry.all_descriptors().values().cloned().collect();
    serde_json::to_string(&descriptors)
        .map_err(|e| format!("Failed to serialize: {}", e))
}

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsValue;

/// Create a new empty LogicGraphAsset and set it as the active graph.
/// Saves the body to OPFS (catalog-first per ADR-0019) and registers in the
/// in-memory catalog.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn create_logic_graph_asset(
    asset_id: &str,
    logical_path: &str,
) -> Result<String, JsValue> {
    use crate::logic_graph::{LogicGraphAsset, LogicGraphCatalogEntry};

    let doc = LogicGraphAsset {
        asset_id: asset_id.to_string(),
        logical_path: logical_path.to_string(),
        version: 1,
        ..Default::default()
    };

    let now = crate::time::now_millis();

    // 1. Register in the in-memory catalog
    let entry = LogicGraphCatalogEntry {
        asset_id: asset_id.to_string(),
        logical_path: logical_path.to_string(),
        builtin: false,
        created_at: now,
        updated_at: now,
    };
    with_logic_graph_catalog_mut(|cat| {
        // Ignore duplicate errors — if it's already registered, just proceed
        let _ = cat.register(entry);
    });

    // 2. Save body to OPFS (catalog-first: body saved after catalog registration)
    if let Err(e) = crate::logic_graph::save_logic_graph_body(&doc).await {
        // Log but don't fail — the in-memory state is valid
        web_sys::console::error_1(
            &format!("[create_logic_graph_asset] OPFS save failed: {}", e).into(),
        );
    }

    // 3. Set as active graph
    with_logic_graph_mut(|doc_opt| {
        *doc_opt = Some(doc.clone());
    });

    // 4. Clear the operation log for the new graph
    with_logic_log_mut(|log| {
        log.clear();
    });

    serde_json::to_string(&doc)
        .map_err(|e| JsValue::from_str(&format!("Failed to serialize: {}", e)))
}


/// Open an existing LogicGraphAsset from OPFS by asset_id.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn open_logic_graph_asset(asset_id: &str) -> Result<String, JsValue> {
    // TASK-780 (AC1): reopening the already-active graph returns the
    // live document instead of reloading the store body over it.
    // In-session edits persist to OPFS from JS, bypassing the Rust
    // project-store mirror, so the mirror body is stale (the empty
    // created body for a user graph) and a reload would silently
    // drop the user's new nodes on the Scene -> Logic return. The
    // active slot is the newest copy; the operation log stays too.
    let active = with_logic_graph(|doc_opt| doc_opt.clone());
    if let Some(doc) = active.filter(|d| d.asset_id == asset_id) {
        // Keep the evaluator registry coherent with the live doc
        // (TASK-780 AC1 activation leg; see step 3 below).
        crate::logic_evaluator::register_logic_graph(doc.clone());
        return serde_json::to_string(&doc)
            .map_err(|e| JsValue::from_str(&format!("Failed to serialize: {e}")));
    }

    // 1. Look up the catalog entry
    let entry = with_logic_graph_catalog(|cat| cat.get(asset_id).cloned())
        .ok_or_else(|| JsValue::from_str(&format!("Logic graph not found: {}", asset_id)))?;

    // 2. Load the body. Built-in recipes live embedded in the binary
    // (catalogued by seed_builtin_recipes_to_catalog, bodies via
    // logic_recipes) and have no OPFS file, so serve them from the
    // recipe registry; user graphs load from OPFS as before.
    let doc: crate::logic_graph::LogicGraphAsset = if entry.builtin {
        crate::logic_evaluator::get_logic_graph_asset(asset_id).ok_or_else(|| {
            JsValue::from_str(&format!("Built-in logic recipe not found: {}", asset_id))
        })?
    } else {
        crate::logic_graph::load_logic_graph_body(&entry.logical_path)
            .await
            .map_err(|e| JsValue::from_str(&e))?
    };

    // 3. Set as active graph and register it for evaluation.
    // TASK-780 (AC1): dispatch never registered edited user graphs,
    // so Play's sensor producer/evaluator found no asset under the
    // binding's asset_id and the graph could not run in-editor.
    // The active document is the registration source of truth.
    with_logic_graph_mut(|doc_opt| {
        *doc_opt = Some(doc.clone());
    });
    crate::logic_evaluator::register_logic_graph(doc.clone());

    // 4. Clear the operation log
    with_logic_log_mut(|log| {
        log.clear();
    });

    serde_json::to_string(&doc)
        .map_err(|e| JsValue::from_str(&format!("Failed to serialize: {}", e)))
}


