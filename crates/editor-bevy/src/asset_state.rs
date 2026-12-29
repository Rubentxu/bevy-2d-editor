//! HIGH-1 phase 2 / H2.4: scene-asset state sub-module.
//!
//! Owns the SceneAssetCatalog, the active SceneAssetDocument, the catalog
//! warnings buffer, the AssetOperationLog (per-asset undo/redo), and the
//! ASSET_BODY_CACHE (BTreeMap<asset_ref, SceneAssetDocument> for O(1)
//! lookups during instance placement projection). Also owns the
//! RESYNC_REPORTS and VALIDATION_ISSUES accumulators.
//!
//! ## H2.4 (Asset Family collapse)
//!
//! All five asset-related thread_locals (`SCENE_ASSET_DOC`,
//! `ASSET_OPERATION_LOG`, `ASSET_BODY_CACHE`, `RESYNC_REPORTS`,
//! `VALIDATION_ISSUES`) have been removed. State now lives in two slots:
//!
//! - `EditorSession.active_asset: AssetFocus` (singleton ADT, parallels
//!   `SceneFocus` from H2.3) — carries `doc + log` of the focused asset.
//! - `EditorSession.asset_states["<path>"]: AssetSessionState` — carries
//!   per-path `catalog`, `catalog_warnings`, `body_cache`,
//!   `resync_reports`, `validation_issues`.
//!
//! The `with_*` helpers below are thin wrappers around the
//! `EditorSessionPort` so legacy call-sites continue to work.

use std::collections::BTreeMap;

use crate::asset_command::AssetOperationLog;
use crate::scene_asset::SceneAssetDocument;
use editor_model::AssetSessionPort;
use editor_model::scene_asset_catalog::{CatalogWarning, SceneAssetCatalog};

/// v0.91 PR2: Reserved key for the "active asset" slot on
/// `EditorSession::asset_states`.
pub const ACTIVE_ASSET_PATH: &str = "_active";

/// Get an immutable borrowed reference to the SceneAssetCatalog.
pub fn with_asset_catalog<F, R>(f: F) -> R
where
    F: FnOnce(&SceneAssetCatalog) -> R,
{
    let mut catalog = crate::ports_bridge::with_asset_mut(|sess| {
        let state = sess.asset_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_ASSET_PATH));
        if state.catalog.is_none() {
            state.catalog = Some(SceneAssetCatalog::new());
        }
        state.catalog.clone()
    })
    .flatten()
    .unwrap_or_else(|| SceneAssetCatalog::new());
    f(&catalog)
}

/// Get a mutable borrowed reference to the SceneAssetCatalog, initializing
/// if needed. Writes back to the session.
///
/// Returns `None` when the session is unreachable or the mutated
/// catalog could not be written back (TASK-337): commit paths
/// must propagate that as an error instead of reporting success
/// over a catalog that never changed.
pub fn try_with_asset_catalog_mut<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut SceneAssetCatalog) -> R,
{
    let mut catalog = crate::ports_bridge::with_asset_mut(|sess| {
        let state = sess.asset_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_ASSET_PATH));
        if state.catalog.is_none() {
            state.catalog = Some(SceneAssetCatalog::new());
        }
        state.catalog.clone()
    })??;
    let result = f(&mut catalog);
    crate::ports_bridge::with_asset_mut(|sess| {
        sess.asset_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_ASSET_PATH)).catalog = Some(catalog);
    })?;
    Some(result)
}

/// Best-effort counterpart of [`try_with_asset_catalog_mut`]:
/// without a session the closure runs against a throwaway
/// catalog. Retained for rollback/compensation writes whose
/// primary error is already being returned; commit paths must
/// use the `try_` variant so a lost write surfaces (TASK-337).
pub fn with_asset_catalog_mut<F, R>(f: F) -> R
where
    F: FnOnce(&mut SceneAssetCatalog) -> R,
{
    let mut catalog = crate::ports_bridge::with_asset_mut(|sess| {
        let state = sess.asset_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_ASSET_PATH));
        if state.catalog.is_none() {
            state.catalog = Some(SceneAssetCatalog::new());
        }
        state.catalog.clone()
    })
    .flatten()
    .unwrap_or_else(|| SceneAssetCatalog::new());
    let result = f(&mut catalog);
    let _ = crate::ports_bridge::with_asset_mut(|sess| {
        sess.asset_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_ASSET_PATH)).catalog = Some(catalog);
    });
    result
}

/// Collect all catalog warnings accumulated during load_project.
pub fn get_asset_catalog_warnings() -> Vec<CatalogWarning> {
    crate::ports_bridge::with_asset_mut(|sess| {
        sess.asset_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_ASSET_PATH))
            .catalog_warnings
            .clone()
    })
    .unwrap_or_default()
}

/// Clear all accumulated catalog warnings.
pub fn clear_asset_catalog_warnings() {
    let _ = crate::ports_bridge::with_asset_mut(|sess| {
        sess.asset_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_ASSET_PATH))
            .catalog_warnings
            .clear();
    });
}

// ─────────────────────────────────────────────────────────────────────────
// H2.4 — AssetFocus ADT accessors (replaces SCENE_ASSET_DOC +
// ASSET_OPERATION_LOG thread_locals)
// ─────────────────────────────────────────────────────────────────────────

/// Get an immutable borrowed reference to the focused asset's document.
pub fn with_asset_doc<F, R>(f: F) -> R
where
    F: FnOnce(Option<&SceneAssetDocument>) -> R,
{
    // Use a trampoline: wrap `f` in an `Option` so the session closure
    // can take it once (returning Some(R)) and we can fall back to it
    // outside (when no session is registered).
    let mut slot: Option<F> = Some(f);
    let result: Option<Option<R>> = crate::ports_bridge::with_asset_mut(|sess| -> Option<R> {
        let f = slot.take().expect("f is taken exactly once");
        let doc_ptr = match sess.focused_asset_mut() {
            Some(editor_model::AssetFocus::Focused { doc, .. }) => Some(doc as *const _),
            _ => None,
        };
        match doc_ptr {
            None => Some(f(None)),
            Some(ptr) => {
                // SAFETY: focus is borrowed mutably for the lifetime of
                // the closure, so the underlying `doc` is alive and
                // exclusively accessible for the entire `f` call.
                let doc_ref: &SceneAssetDocument = unsafe { &*ptr };
                Some(f(Some(doc_ref)))
            }
        }
    });
    // result is `Option<Option<R>>`:
    //   Outer None       → no session registered.
    //   Outer Some(None) → session registered, closure returned None (impossible
    //                      in practice because the closure always wraps in Some).
    //   Outer Some(Some(r)) → the answer.
    match result {
        Some(Some(r)) => r,
        _ => {
            let f = slot.expect("f is only here if not consumed above");
            f(None)
        }
    }
}

/// Get a mutable borrowed reference to the focused asset's document.
pub fn with_asset_doc_mut<F, R>(f: F) -> R
where
    F: FnOnce(Option<&mut SceneAssetDocument>) -> R,
{
    let mut slot: Option<F> = Some(f);
    let result: Option<Option<R>> = crate::ports_bridge::with_asset_mut(|sess| -> Option<R> {
        let f = slot.take().expect("f is taken exactly once");
        match sess.focused_asset_mut() {
            Some(editor_model::AssetFocus::Focused { doc, .. }) => Some(f(Some(doc))),
            _ => Some(f(None)),
        }
    });
    match result {
        Some(Some(r)) => r,
        _ => {
            let f = slot.expect("f is only here if not consumed above");
            f(None)
        }
    }
}

/// Get an immutable borrowed reference to the focused asset's undo log.
pub fn with_asset_log<F, R>(f: F) -> R
where
    F: FnOnce(&AssetOperationLog) -> R,
{
    let mut slot: Option<F> = Some(f);
    let empty = AssetOperationLog::new();
    let result: Option<Option<R>> = crate::ports_bridge::with_asset_mut(|sess| -> Option<R> {
        let f = slot.take().expect("f is taken exactly once");
        match sess.focused_asset_mut() {
            Some(editor_model::AssetFocus::Focused { log, .. }) => Some(f(log)),
            _ => Some(f(&empty)),
        }
    });
    match result {
        Some(Some(r)) => r,
        _ => {
            let f = slot.expect("f is only here if not consumed above");
            f(&empty)
        }
    }
}

/// Get a mutable borrowed reference to the focused asset's undo log.
pub fn with_asset_log_mut<F, R>(f: F) -> R
where
    F: FnOnce(&mut AssetOperationLog) -> R,
{
    let mut slot: Option<F> = Some(f);
    let mut empty = AssetOperationLog::new();
    let result: Option<Option<R>> = crate::ports_bridge::with_asset_mut(|sess| -> Option<R> {
        let f = slot.take().expect("f is taken exactly once");
        match sess.focused_asset_mut() {
            Some(editor_model::AssetFocus::Focused { log, .. }) => Some(f(log)),
            _ => Some(f(&mut empty)),
        }
    });
    match result {
        Some(Some(r)) => r,
        _ => {
            let f = slot.expect("f is only here if not consumed above");
            f(&mut empty)
        }
    }
}

/// Borrow both the focused asset's document and its log mutably at the same
/// time, calling `f` with `(doc, log)`. Returns `Err("No asset open")` if
/// the focus is empty.
///
/// The session mutex is held for the entire call. Re-entrant paths that
/// need to release the mutex should use the kernel dispatch helpers instead
/// (see `dispatch_asset_command_via_kernel` in `lib.rs`).
pub fn with_asset_doc_and_log_mut<F, R>(f: F) -> Result<R, &'static str>
where
    F: FnOnce(&mut SceneAssetDocument, &mut AssetOperationLog) -> R,
{
    crate::ports_bridge::with_asset_mut(|sess| {
        match sess.focused_asset_mut() {
            Some(editor_model::AssetFocus::Focused { doc, log }) => Ok(f(doc, log)),
            _ => Err("No asset open"),
        }
    })
    .unwrap_or(Err("No session registered"))
}

// ─────────────────────────────────────────────────────────────────────────
// H2.4 — Per-path asset caches (AssetSessionState)
// ─────────────────────────────────────────────────────────────────────────

/// Get an immutable borrowed reference to the ASSET_BODY_CACHE for the
/// active asset path.
pub fn with_asset_body_cache<F, R>(f: F) -> R
where
    F: FnOnce(&BTreeMap<String, SceneAssetDocument>) -> R,
{
    let mut slot: Option<F> = Some(f);
    let empty = BTreeMap::new();
    let result: Option<R> = crate::ports_bridge::with_asset_mut(|sess| {
        let f = slot.take().expect("f is taken exactly once");
        let state = sess.asset_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_ASSET_PATH));
        match state.body_cache.as_ref() {
            Some(cache) => f(cache),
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

/// Get a mutable borrowed reference to the ASSET_BODY_CACHE for the active
/// asset path, lazily initializing an empty cache.
pub fn with_asset_body_cache_mut<F, R>(f: F) -> R
where
    F: FnOnce(&mut BTreeMap<String, SceneAssetDocument>) -> R,
{
    let mut slot: Option<F> = Some(f);
    let mut empty = BTreeMap::new();
    let result: Option<R> = crate::ports_bridge::with_asset_mut(|sess| {
        let f = slot.take().expect("f is taken exactly once");
        let state = sess.asset_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_ASSET_PATH));
        if state.body_cache.is_none() {
            state.body_cache = Some(BTreeMap::new());
        }
        f(state.body_cache.as_mut().unwrap())
    });
    match result {
        Some(r) => r,
        None => {
            let f = slot.expect("f is only here if not consumed above");
            f(&mut empty)
        }
    }
}

/// H2.4: Drain the resync reports from the active asset path. The previous
/// behaviour (clear after read) is preserved.
pub fn take_resync_reports() -> Vec<(crate::document::StableId, crate::ResyncReport)> {
    crate::ports_bridge::with_asset_mut(|sess| {
        let state = sess.asset_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_ASSET_PATH));
        std::mem::take(&mut state.resync_reports)
    })
    .unwrap_or_default()
}

/// H2.4: Replace the resync reports on the active asset path.
pub fn set_resync_reports(reports: Vec<(crate::document::StableId, crate::ResyncReport)>) {
    let _ = crate::ports_bridge::with_asset_mut(|sess| {
        let state = sess.asset_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_ASSET_PATH));
        state.resync_reports = reports;
    });
}

/// H2.4: Drain the validation issues from the active asset path.
pub fn take_validation_issues() -> Vec<crate::ValidationIssue> {
    crate::ports_bridge::with_asset_mut(|sess| {
        let state = sess.asset_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_ASSET_PATH));
        std::mem::take(&mut state.validation_issues)
    })
    .unwrap_or_default()
}

/// H2.4: Replace the validation issues on the active asset path.
pub fn set_validation_issues(issues: Vec<crate::ValidationIssue>) {
    let _ = crate::ports_bridge::with_asset_mut(|sess| {
        let state = sess.asset_state_mut(&editor_model::ids::DocumentPath::new(ACTIVE_ASSET_PATH));
        state.validation_issues = issues;
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// Catalog / dispatch / undo workflows (TASK-725, R26 b31)
//
// The scene-asset dispatch, undo/redo, catalog reads and import
// materialization that used to live in the `editor-bevy` root now live
// here, next to the session accessors they compose. The native cores
// are typed/`JsValue`-free so they are exercisable from native tests;
// the OPFS workflows at the bottom are `pub(crate)` and only reachable
// from the root `#[wasm_bindgen]` wrappers, which keep the historical
// signatures and error texts. OPFS access still goes through the
// existing `crate::js_*` helpers — no parallel store is introduced.
// ─────────────────────────────────────────────────────────────────────────────

/// Kernel path: route an asset command through AssetTransactionKernel.
///
/// Returns `String` errors (not `JsValue`) so the kernel path is
/// exercisable from native tests — `JsValue` construction panics off
/// wasm32. Mirrors `dispatch_command_via_kernel` for scenes.
pub fn dispatch_asset_command_via_kernel(cmd: crate::asset_command::AssetCommand) -> Result<String, String> {
    use crate::asset_command::AssetCommand;
    use crate::transaction_bridge::asset_transaction_kernel;
    use editor_model::session::HistoryScope;
    use editor_model::transaction::{ChangeOrigin, ChangeSet};

    let timestamp = crate::time::now_nanos();

    // Wrap single command in a ChangeSet.
    let mut cs = ChangeSet::new(
        format!("asset-cmd-{}", timestamp),
        ChangeOrigin::Human,
        editor_model::Principal::User,
        "asset edit".to_string(),
    );
    cs.add_resource(editor_model::ResourceKind::SceneAsset, "assets/current.asset.json");
    cs.push_op(cmd.clone());

    // H2.4: take the focus out so the kernel call doesn't hold the session
    // mutex. The take/write-back pattern matches `dispatch_command` for
    // scenes (H2.3): release the lock for the duration of apply, then put
    // the focus back. Without this, any nested call that re-enters the
    // session (preview rebuild, validation, etc.) would deadlock.
    let result_json = {
        let mut focus = crate::ports_bridge::with_asset_mut(|s| {
            s.take_focused_asset().unwrap_or_default()
        })
        .ok_or_else(|| "EditorSession unavailable".to_string())?;

        if focus.is_empty() {
            return Err("No asset open — call open_scene_asset first".to_string());
        }

        // Capture the fallible outcome first, then write the focus back
        // BEFORE propagating any error with `?` (TASK-13). Returning
        // early from inside the take — as the previous `?` on the kernel
        // result did — dropped the focus, losing the open doc, its undo
        // history and its dirty state on any rejected command. This
        // mirrors the guard in `dispatch_command_via_kernel`.
        let outcome =
            (|| -> Result<AssetCommand, String> {
                let mut history = HistoryScope::new();
                let kernel = asset_transaction_kernel();

                let (doc, log) = match &mut focus {
                    editor_model::AssetFocus::Focused { doc, log } => (doc, log),
                    editor_model::AssetFocus::Empty => unreachable!("checked above"),
                };

                let receipt = kernel
                    .apply_atomic(&cs, doc, &mut history)
                    .map_err(|e| format!("kernel apply failed: {}", e))?;

                let inverse = receipt.inverses.into_iter().next().unwrap_or_else(|| {
                    AssetCommand::RenameEntity {
                        local_id: String::new(),
                        old_name: None,
                        new_name: String::new(),
                    }
                });

                // Record in the asset operation log.
                log.record(&cmd, inverse.clone());

                Ok(inverse)
            })();

        // Write the (possibly mutated) focus back in both cases, and only
        // then propagate a captured error. TASK-337: a lost write-back
        // is an error, not an `Ok` over the pre-command focus.
        crate::ports_bridge::with_asset_mut(|s| {
            s.set_focused_asset(focus);
        })
        .ok_or_else(|| "EditorSession unavailable".to_string())?;

        let inverse = outcome?;

        serde_json::to_string(&inverse).map_err(|e| format!("Failed to serialize inverse: {}", e))
    }?;

    Ok(result_json)
}

/// Legacy v0.88 path: direct dispatch through asset_command::apply.
/// v0.91 PR5: removed. The kernel path is the only dispatch (ADR-0032).


/// Undo the last asset command against the focused asset document.
/// Historical error texts preserved (`No asset open`,
/// `No session registered`, operation-log errors).
pub fn undo_asset() -> Result<(), String> {
    with_asset_doc_and_log_mut(|doc, log| {
        let apply = crate::asset_command::SchemasAwareApply(
            crate::ports_bridge::with_user_schema_registry(),
        );
        log.undo(doc, &apply).map_err(|e| e.to_string())
    })
    .map_err(|e| e.to_string())?
}

/// Redo the next asset command against the focused asset document.
pub fn redo_asset() -> Result<(), String> {
    with_asset_doc_and_log_mut(|doc, log| {
        let apply = crate::asset_command::SchemasAwareApply(
            crate::ports_bridge::with_user_schema_registry(),
        );
        log.redo(doc, &apply).map_err(|e| e.to_string())
    })
    .map_err(|e| e.to_string())?
}

/// Asset operation log metadata as JSON (size/can_undo/can_redo/cursor/dirty).
pub fn asset_log_state_json() -> String {
    with_asset_log(|log| {
        serde_json::json!({
            "size": log.get_log_size(),
            "can_undo": log.can_undo(),
            "can_redo": log.can_redo(),
            "cursor": log.get_cursor(),
            "dirty": log.is_dirty(),
        })
        .to_string()
    })
}

/// Catalog entries, optionally filtered by role name
/// (`actor`/`fragment`/`screen`/`level`/`ui`/`effect`). An unknown
/// role name falls back to the full catalog, as before.
pub fn list_scene_asset_entries(
    role_filter: Option<&str>,
) -> Vec<editor_model::scene_asset_catalog::SceneAssetCatalogEntry> {
    with_asset_catalog(|cat| match role_filter {
        Some(role) => {
            let r = match role {
                "actor" => crate::scene_asset::SceneAssetRole::Actor,
                "fragment" => crate::scene_asset::SceneAssetRole::Fragment,
                "screen" => crate::scene_asset::SceneAssetRole::Screen,
                "level" => crate::scene_asset::SceneAssetRole::Level,
                "ui" => crate::scene_asset::SceneAssetRole::Ui,
                "effect" => crate::scene_asset::SceneAssetRole::Effect,
                _ => return cat.list_all().into_iter().cloned().collect(),
            };
            cat.list_by_role(r).into_iter().cloned().collect()
        }
        None => cat.list_all().into_iter().cloned().collect(),
    })
}

/// All scene-asset catalog entries (unfiltered).
pub fn scene_asset_catalog_entries(
) -> Vec<editor_model::scene_asset_catalog::SceneAssetCatalogEntry> {
    with_asset_catalog(|cat| cat.list_all().into_iter().cloned().collect())
}

/// Close the currently open scene asset (no-op if none open): the
/// session drops doc+log together via the `AssetFocus` ADT.
pub fn close_asset() {
    let _ = crate::ports_bridge::with_asset_mut(|s| {
        s.unfocus_asset();
    });
}

/// The focused `SceneAssetDocument` as JSON. Errors preserve the
/// historical texts: `No asset open`, `No session`, or the
/// serialization error.
pub fn focused_asset_document_json() -> Result<String, String> {
    crate::ports_bridge::with_asset(|s| match s.focused_asset().and_then(|f| f.doc()) {
        Some(doc) => serde_json::to_string(doc).map_err(|e| e.to_string()),
        None => Err("No asset open".to_string()),
    })
    .unwrap_or_else(|| Err("No session".to_string()))
}

/// Materialize an importer-produced `SceneAssetDocument` as a project asset.
///
/// Importer ChangeSets (ADR-0041) carry `AssetCommand::AddComponent` ops with
/// `type_id = "editor.LevelDocument"` whose `values.document` is the full
/// serialized new document — there is no open asset doc for those ops to
/// apply to (the asset does not exist yet), so approval materializes the
/// document instead of dispatching it as an edit. This mirrors
/// `create_scene_asset`: body write first, then catalog registration, then
/// `project.json`, with catalog rollback when the metadata write fails.
/// Re-materializing the same logical path (a reimport approval) replaces the
/// body and bumps the catalog version. Returns the normalized logical path.
pub fn materialize_imported_scene_asset(document_json: &str) -> Result<String, String> {
    use editor_model::ports::ProjectStore as _;

    let mut doc: SceneAssetDocument = serde_json::from_str(document_json)
        .map_err(|e| format!("Imported document is not a valid SceneAssetDocument: {}", e))?;
    let normalized_path =
        editor_model::scene_asset_catalog::normalize_logical_path(&doc.logical_path);
    if normalized_path.is_empty() {
        return Err("Imported document has an empty logical_path".to_string());
    }
    doc.logical_path = normalized_path.clone();

    let store = crate::ports_bridge::with_project_store()
        .ok_or_else(|| "project store not initialized".to_string())?;

    let existing: Option<editor_model::scene_asset_catalog::SceneAssetCatalogEntry> =
        with_asset_catalog(|cat| {
            cat.resolve_path(&normalized_path)
                .and_then(|id| cat.get(id).cloned())
        });
    if let Some(ex) = &existing {
        if ex.asset_id != doc.asset_id {
            return Err(format!(
                "Duplicate logical path: {} (already registered as {})",
                normalized_path, ex.asset_id
            ));
        }
    }
    let (version, created_at) = match &existing {
        Some(ex) => (ex.current_version.saturating_add(1), ex.created_at),
        None => (1, crate::time::now_millis()),
    };
    doc.version = version;

    let doc_json = serde_json::to_string(&doc)
        .map_err(|e| format!("Failed to serialize imported document: {}", e))?;
    store
        .write(
            &crate::persistence::asset_path(&normalized_path),
            doc_json.as_bytes(),
            false,
        )
        .map_err(|e| e.to_string())?;

    let entry = editor_model::scene_asset_catalog::SceneAssetCatalogEntry {
        asset_id: doc.asset_id.clone(),
        logical_path: normalized_path.clone(),
        role: doc.role.clone(),
        current_version: version,
        tags: vec![],
        created_at,
        updated_at: crate::time::now_millis(),
        preview_resource: None,
    };
    if let Some(ex) = &existing {
        let _ = with_asset_catalog_mut(|cat| cat.unregister(&ex.asset_id));
    }
    match crate::asset_state::try_with_asset_catalog_mut(|cat| cat.register(entry.clone())) {
        Some(Ok(())) => {}
        Some(Err(e)) => {
            if let Some(ex) = &existing {
                let _ = with_asset_catalog_mut(|cat| cat.register(ex.clone()));
            }
            return Err(e.to_string());
        }
        None => return Err("editor session unavailable".to_string()),
    }
    with_asset_body_cache_mut(|cache| {
        cache.insert(normalized_path.clone(), doc.clone());
    });

    // Sync mirror of `update_project_metadata_for_asset`: replace by
    // asset_id or append, then write project.json. Approval is synchronous,
    // so this uses the same store writes (mirror read-after-write) and a
    // best-effort flush below instead of the async `js_save_file` path.
    let project_write: Result<(), String> = (|| {
        let mut project: editor_model::project_metadata::ProjectMetadata =
            match store.read(crate::persistence::PROJECT_FILE) {
                Ok(bytes) => serde_json::from_slice(&bytes)
                    .map_err(|e| format!("Parse error reading project.json: {}", e))?,
                Err(editor_model::ports::StoreError::NotFound(_)) => {
                    editor_model::project_metadata::ProjectMetadata::default()
                }
                Err(e) => return Err(e.to_string()),
            };
        if let Some(slot) = project
            .scene_assets
            .iter_mut()
            .find(|e| e.asset_id == entry.asset_id)
        {
            *slot = entry.clone();
        } else {
            project.scene_assets.push(entry.clone());
        }
        let json = serde_json::to_string(&project).map_err(|e| e.to_string())?;
        store
            .write(crate::persistence::PROJECT_FILE, json.as_bytes(), false)
            .map_err(|e| e.to_string())
    })();
    if let Err(e) = project_write {
        let _ = with_asset_catalog_mut(|cat| cat.unregister(&entry.asset_id));
        if let Some(ex) = &existing {
            let _ = with_asset_catalog_mut(|cat| cat.register(ex.clone()));
        }
        return Err(e);
    }

    #[cfg(target_arch = "wasm32")]
    {
        let flush_store = store.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let _ = flush_store.flush().await;
        });
    }
    Ok(normalized_path)
}


/// Attach an importer-emitted component to an asset materialized earlier in
/// the same approval (e.g. Aseprite's `editor.TextureRef` on the imported
/// level's root entity). The root entity is synthesized when the imported
/// document carries none — the built-in importers emit the component
/// against a root `local_id` without an `AddEntity` op.
pub fn attach_imported_component(
    logical_path: &str,
    local_id: &str,
    type_id: &str,
    values: serde_json::Value,
) -> Result<(), String> {
    use editor_model::ports::ProjectStore as _;

    let normalized_path = editor_model::scene_asset_catalog::normalize_logical_path(logical_path);
    let store = crate::ports_bridge::with_project_store()
        .ok_or_else(|| "project store not initialized".to_string())?;

    let mut doc: SceneAssetDocument =
        match with_asset_body_cache(|cache| cache.get(&normalized_path).cloned()) {
            Some(cached) => cached,
            None => {
                let bytes = store
                    .read(&crate::persistence::asset_path(&normalized_path))
                    .map_err(|e| e.to_string())?;
                serde_json::from_slice(&bytes).map_err(|e| {
                    format!(
                        "Imported asset body is not a valid SceneAssetDocument: {}",
                        e
                    )
                })?
            }
        };

    let entity = match doc
        .entities
        .iter_mut()
        .find(|e| e.local_id.as_str() == local_id)
    {
        Some(entity) => entity,
        None => {
            doc.entities.push(crate::scene_asset::SceneAssetEntity {
                local_id: editor_model::ids::SceneAssetLocalId(local_id.to_string()),
                local_path: local_id.to_string(),
                name: local_id.to_string(),
                components: vec![],
                extension_data: std::collections::BTreeMap::new(),
            });
            doc.entities.last_mut().expect("entity just pushed")
        }
    };
    entity.components.push(crate::document::ComponentInstance {
        type_id: crate::schema::ComponentTypeId::new(type_id),
        values,
    });

    let doc_json = serde_json::to_string(&doc).map_err(|e| e.to_string())?;
    store
        .write(
            &crate::persistence::asset_path(&normalized_path),
            doc_json.as_bytes(),
            false,
        )
        .map_err(|e| e.to_string())?;
    with_asset_body_cache_mut(|cache| {
        cache.insert(normalized_path.clone(), doc);
    });
    #[cfg(target_arch = "wasm32")]
    {
        let flush_store = store.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let _ = flush_store.flush().await;
        });
    }
    Ok(())
}


#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsValue;

/// Create a new Scene Asset with the given name and role.
/// Returns the new catalog entry as JSON.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn create_scene_asset(name: &str, role: &str) -> Result<String, JsValue> {
    use crate::scene_asset::SceneAssetRole;

    let role = match role {
        "actor" => SceneAssetRole::Actor,
        "fragment" => SceneAssetRole::Fragment,
        "screen" => SceneAssetRole::Screen,
        "level" => SceneAssetRole::Level,
        "ui" => SceneAssetRole::Ui,
        "effect" => SceneAssetRole::Effect,
        _ => return Err(JsValue::from_str(&format!("Unknown role: {}", role))),
    };

    let normalized_path = editor_model::scene_asset_catalog::normalize_logical_path(name);
    let asset_id = editor_model::scene_asset_catalog::mint_asset_id(
        &crate::time::JsSysClock::new(),
        &editor_model::scene_asset_catalog::random_hex_8(&crate::time::JsSysClock::new()),
    );

    // Check for duplicate path
    let duplicate = with_asset_catalog(|cat| cat.resolve_path(&normalized_path).is_some());
    if duplicate {
        return Err(JsValue::from_str(&format!(
            "Duplicate logical path: {}",
            normalized_path
        )));
    }

    let now = crate::time::now_millis();

    let entry = editor_model::scene_asset_catalog::SceneAssetCatalogEntry {
        asset_id: asset_id.clone(),
        logical_path: normalized_path.clone(),
        role,
        current_version: 1,
        tags: vec![],
        created_at: now,
        updated_at: now,
        // ADR-0026: no authoring UI for `preview_resource` yet;
        // every newly-created asset defaults to None.
        preview_resource: None,
    };

    // Create empty document
    let doc = SceneAssetDocument {
        asset_id: asset_id.clone(),
        logical_path: normalized_path.clone(),
        role,
        version: 1,
        entities: vec![],
        relationships: vec![],
        exposed_properties: vec![],
        metadata: Default::default(),
        layers: vec![],
        extension_data: Default::default(),
    };

    let doc_json = serde_json::to_string(&doc).map_err(|e| JsValue::from_str(&e.to_string()))?;

    // Write body file first
    crate::js_save_file(&crate::persistence::asset_path(&normalized_path), &doc_json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Register in catalog
    crate::asset_state::try_with_asset_catalog_mut(|cat| cat.register(entry.clone()))
        .ok_or_else(|| JsValue::from_str("editor session unavailable"))?
        .map_err(|e| JsValue::from_str(&e.to_string()))?;

    // Warm the active-path asset body cache with the new body so in-session placement works
    // without a load_project round-trip (load_project normally rebuilds the
    // cache; without this, place_scene_instance fails with "Asset not in
    // cache" for freshly created assets).
    with_asset_body_cache_mut(|cache| {
        cache.insert(normalized_path.clone(), doc.clone());
    });

    // Update project.json (awaited). On failure roll back the in-memory
    // registration so we don't publish a ghost. ADR-0019.
    if let Err(e) = update_project_metadata_for_asset(&entry, "create").await {
        with_asset_catalog_mut(|cat| {
            let _ = cat.unregister(&asset_id);
        });
        return Err(e);
    }

    serde_json::to_string(&entry).map_err(|e| JsValue::from_str(&e.to_string()))
}


/// Import a `.bsn` text file as a new Scene Asset.
///
/// This is the counterpart to `export_asset_to_bsn_wasm`: it parses the `.bsn`
/// text produced by `EditorCoreBsnExporter` and creates a new `SceneAssetDocument`
/// in the project.
///
/// The resulting document has `role = Fragment` (lossy round-trip semantics).
/// User can rename it after import.
///
/// Returns the JSON string of the new `SceneAssetCatalogEntry`.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn import_bsn_asset_wasm(name: &str, bsn_text: &str) -> Result<String, JsValue> {
    // Parse and convert the BSN text
    let ir = crate::bsn_import::parse_bsn_text(bsn_text)
        .map_err(|e| JsValue::from_str(&format!("BSN parse error: {:?}", e)))?;
    let mut doc = crate::bsn_import::scene_asset_from_bsn_ir(ir);

    // Create an empty asset to get the asset_id and logical_path
    let entry_json = create_scene_asset(name, "fragment").await?;
    let entry: editor_model::scene_asset_catalog::SceneAssetCatalogEntry =
        serde_json::from_str(&entry_json)
            .map_err(|e| JsValue::from_str(&format!("Failed to parse created entry: {}", e)))?;

    // Override the imported doc's ids to match the created asset
    doc.asset_id = entry.asset_id.clone();
    doc.logical_path = entry.logical_path.clone();
    doc.role = entry.role.clone();
    doc.version = entry.current_version;

    // Write the imported body to OPFS (overwriting the empty one created above)
    let doc_json = serde_json::to_string(&doc).map_err(|e| JsValue::from_str(&e.to_string()))?;
    crate::js_save_file(&crate::persistence::asset_path(&entry.logical_path), &doc_json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Return the entry (catalog already updated by create_scene_asset)
    serde_json::to_string(&entry).map_err(|e| JsValue::from_str(&e.to_string()))
}


/// Rename a Scene Asset (moves the file and updates catalog).
#[cfg(target_arch = "wasm32")]
pub(crate) async fn rename_scene_asset(asset_id: &str, new_path: &str) -> Result<String, JsValue> {
    let new_path_normalized = editor_model::scene_asset_catalog::normalize_logical_path(new_path);

    // Get old entry
    let old_entry = with_asset_catalog(|cat| cat.get(asset_id).cloned())
        .ok_or_else(|| JsValue::from_str(&format!("Asset not found: {}", asset_id)))?;

    let old_path = &old_entry.logical_path;

    // Check for duplicate new path
    if old_path != &new_path_normalized {
        let duplicate = with_asset_catalog(|cat| cat.resolve_path(&new_path_normalized).is_some());
        if duplicate {
            return Err(JsValue::from_str(&format!(
                "Duplicate logical path: {}",
                new_path_normalized
            )));
        }
    }

    // Read old body
    let body = crate::js_load_file(&crate::persistence::asset_path(old_path))
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Write new body file
    crate::js_save_file(&crate::persistence::asset_path(&new_path_normalized), &body)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Delete old body file
    crate::js_delete_file(&crate::persistence::asset_path(old_path))
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Update catalog: unregister old, register new
    let new_entry = crate::asset_state::try_with_asset_catalog_mut(|cat| {
        let _ = cat
            .unregister(asset_id)
            .map_err(|e| JsValue::from_str(&e.to_string()));
        let mut new_entry = old_entry.clone();
        new_entry.logical_path = new_path_normalized.clone();
        new_entry.current_version += 1;
        let now = crate::time::now_millis();
        new_entry.updated_at = now;
        cat.register(new_entry.clone())
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        Ok::<_, JsValue>(new_entry)
    })
    .ok_or_else(|| JsValue::from_str("editor session unavailable"))??;

    // Update project.json (awaited). On failure restore the OLD entry under
    // its OLD logical_path so the next read does not see a half-rename.
    // ADR-0019.
    if let Err(e) = update_project_metadata_for_asset(&new_entry, "rename").await {
        with_asset_catalog_mut(|cat| {
            let _ = cat.unregister(asset_id);
            let mut restored = old_entry.clone();
            restored.current_version = restored.current_version.saturating_sub(1);
            let _ = cat.register(restored);
        });
        return Err(e);
    }

    // Invalidate the active-path asset body cache by old_path (D4)
    with_asset_body_cache_mut(|cache| {
        cache.remove(old_path);
    });

    serde_json::to_string(&new_entry).map_err(|e| JsValue::from_str(&e.to_string()))
}


/// Duplicate a Scene Asset.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn duplicate_scene_asset(asset_id: &str) -> Result<String, JsValue> {
    // Get source entry
    let source_entry = with_asset_catalog(|cat| cat.get(asset_id).cloned())
        .ok_or_else(|| JsValue::from_str(&format!("Asset not found: {}", asset_id)))?;

    let source_path = &source_entry.logical_path;

    // Read source body
    let body = crate::js_load_file(&crate::persistence::asset_path(source_path))
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Mint new id
    let new_id = editor_model::scene_asset_catalog::mint_asset_id(
        &crate::time::JsSysClock::new(),
        &editor_model::scene_asset_catalog::random_hex_8(&crate::time::JsSysClock::new()),
    );
    let new_path = derive_duplicate_path(&source_entry.logical_path);

    let now = crate::time::now_millis();

    let new_entry = editor_model::scene_asset_catalog::SceneAssetCatalogEntry {
        asset_id: new_id.clone(),
        logical_path: new_path.clone(),
        role: source_entry.role,
        current_version: 1,
        tags: vec![],
        created_at: now,
        updated_at: now,
        // ADR-0026: duplicating an asset never inherits the source's
        // preview_resource — a duplicated asset has no preview until
        // an authoring flow (future cycle) sets one explicitly.
        preview_resource: None,
    };

    // Write new body file
    crate::js_save_file(&crate::persistence::asset_path(&new_path), &body)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Register in catalog
    crate::asset_state::try_with_asset_catalog_mut(|cat| cat.register(new_entry.clone()))
        .ok_or_else(|| JsValue::from_str("editor session unavailable"))?
        .map_err(|e| JsValue::from_str(&e.to_string()))?;

    // Update project.json (awaited). On failure roll back the duplicate's
    // in-memory registration; the source body file is untouched. ADR-0019.
    if let Err(e) = update_project_metadata_for_asset(&new_entry, "duplicate").await {
        with_asset_catalog_mut(|cat| {
            let _ = cat.unregister(&new_id);
        });
        return Err(e);
    }

    serde_json::to_string(&new_entry).map_err(|e| JsValue::from_str(&e.to_string()))
}


/// Delete a Scene Asset.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn delete_scene_asset(asset_id: &str) -> Result<(), JsValue> {
    // Get entry
    let entry = with_asset_catalog(|cat| cat.get(asset_id).cloned())
        .ok_or_else(|| JsValue::from_str(&format!("Asset not found: {}", asset_id)))?;

    let path = entry.logical_path.clone();

    // Delete body file
    crate::js_delete_file(&crate::persistence::asset_path(&path))
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Unregister from catalog
    crate::asset_state::try_with_asset_catalog_mut(|cat| cat.unregister(asset_id))
        .ok_or_else(|| JsValue::from_str("editor session unavailable"))?
        .map_err(|e| JsValue::from_str(&e.to_string()))?;

    // Update project.json — awaited so subsequent reads observe the removal.
    // Delete has no catalog rollback: the entry is intentionally gone. If the
    // metadata write fails, we propagate the error to the caller; the in-memory
    // catalog state matches the OPFS body state (both removed) which is the
    // correct partial state. See opfs-catalog-flake-fix ADR-0019.
    update_project_metadata_for_asset(&entry, "delete").await?;

    // Invalidate the active-path asset body cache by logical_path (D4)
    with_asset_body_cache_mut(|cache| {
        cache.remove(&path);
    });

    Ok(())
}


/// Open a Scene Asset by asset_id into `EditorSession.active_asset` (H2.4; formerly `SCENE_ASSET_DOC` thread_local).
#[cfg(target_arch = "wasm32")]
pub(crate) async fn open_scene_asset(asset_id: &str) -> Result<String, JsValue> {
    // Get entry
    let entry = with_asset_catalog(|cat| cat.get(asset_id).cloned())
        .ok_or_else(|| JsValue::from_str(&format!("Asset not found: {}", asset_id)))?;

    let path = &entry.logical_path;

    // Load body
    let body_json = crate::js_load_file(&crate::persistence::asset_path(path))
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    let doc: SceneAssetDocument = serde_json::from_str(&body_json)
        .map_err(|e| JsValue::from_str(&format!("Parse error: {}", e)))?;

    // Store in session via the AssetFocus ADT (H2.4). The previous
    // thread_local stored both the doc and the log; the ADT keeps them
    // co-present, so resetting the focus resets both.
    crate::ports_bridge::with_asset_mut(|s| {
        s.focus_asset(editor_model::AssetFocus::Focused {
            doc: doc.clone(),
            log: editor_model::AssetOperationLog::new(),
        });
    })
    .ok_or_else(|| JsValue::from_str("editor session unavailable"))?;

    serde_json::to_string(&doc).map_err(|e| JsValue::from_str(&e.to_string()))
}


/// Save the active Scene Asset: body-first, then catalog update.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn save_scene_asset() -> Result<String, JsValue> {
    let (asset_id, path, doc_json) = crate::ports_bridge::with_asset(|s| {
        let doc = s
            .focused_asset()
            .and_then(|f| f.doc())
            .ok_or_else(|| JsValue::from_str("No asset open"))?;
        let asset_id = doc.asset_id.clone();
        let path = doc.logical_path.clone();
        let doc_json = serde_json::to_string(doc).map_err(|e| JsValue::from_str(&e.to_string()))?;
        Ok::<_, JsValue>((asset_id, path, doc_json))
    })
    .ok_or_else(|| JsValue::from_str("No session"))??;

    // Step 1: Write body file first
    crate::js_save_file(&crate::persistence::asset_path(&path), &doc_json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Step 2: Bump version in catalog
    let new_version = crate::asset_state::try_with_asset_catalog_mut(|cat| {
        let current = cat
            .get(&asset_id)
            .ok_or_else(|| JsValue::from_str(&format!("Asset not found: {}", asset_id)))?
            .current_version;
        let new_ver = current + 1;
        cat.update_version(&asset_id, new_ver, &crate::time::JsSysClock::new())
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        Ok::<_, JsValue>(new_ver)
    })
    .ok_or_else(|| JsValue::from_str("editor session unavailable"))??;

    // Step 3: Write project.json
    let entries = with_asset_catalog(|cat| cat.list_all().into_iter().cloned().collect::<Vec<_>>());
    let mut project = load_project_metadata().await?;
    project.scene_assets = entries;
    let project_json =
        serde_json::to_string(&project).map_err(|e| JsValue::from_str(&e.to_string()))?;
    crate::js_save_file(crate::persistence::PROJECT_FILE, &project_json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Step 4: Clear dirty flag
    with_asset_log_mut(|log| {
        log.clear();
    });

    // Step 5: Keep the active-path asset body cache in sync with the persisted body.
    // Previously this INVALIDATED the entry (D4), but nothing re-warms it
    // until load_project — so an in-session edit → save → place_scene_instance
    // failed with "Asset not in cache". The freshly saved doc IS the current
    // state; cache it.
    {
        let doc: SceneAssetDocument = serde_json::from_str(&doc_json)
            .map_err(|e| JsValue::from_str(&format!("Parse error: {}", e)))?;
        with_asset_body_cache_mut(|cache| {
            cache.insert(path.clone(), doc);
        });
    }

    Ok(format!("Saved {} v{}", path, new_version))
}

// ─────────────────────────────────────────────────────────────────────────────

/// Derive a unique path for duplication (appends `_2`, `_3`, etc. if collision).
pub(crate) fn derive_duplicate_path(original: &str) -> String {
    let base = format!("{}_2", original);
    // Check if collision
    let exists = with_asset_catalog(|cat| cat.resolve_path(&base).is_some());
    if exists {
        // Try _3, _4, etc.
        let mut counter = 3;
        loop {
            let candidate = format!("{}_{}", original, counter);
            if !with_asset_catalog(|cat| cat.resolve_path(&candidate).is_some()) {
                return candidate;
            }
            counter += 1;
            if counter > 100 {
                return base; // Fallback
            }
        }
    } else {
        base
    }
}


/// Update project.json with a modified scene_assets list.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn update_project_metadata_for_asset(
    entry: &editor_model::scene_asset_catalog::SceneAssetCatalogEntry,
    operation: &str,
) -> Result<(), JsValue> {
    let mut project = load_project_metadata().await?;

    // TASK-770 AC3: a delete must remove the persisted entry —
    // honoring the operation here keeps a destination deleted in
    // another revision deleted after reload (previously the delete
    // branch re-upserted the entry, resurrecting it in project.json).
    // Create/rename/duplicate keep the upsert below.
    if operation == "delete" {
        project
            .scene_assets
            .retain(|e| e.asset_id != entry.asset_id);
    } else if let Some(existing) = project
        .scene_assets
        .iter_mut()
        .find(|e| e.asset_id == entry.asset_id)
    {
        // Find and replace or add entry
        *existing = entry.clone();
    } else {
        project.scene_assets.push(entry.clone());
    }

    let json = serde_json::to_string(&project).map_err(|e| JsValue::from_str(&e.to_string()))?;
    crate::js_save_file(crate::persistence::PROJECT_FILE, &json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;
    Ok(())
}


/// Load project metadata from OPFS.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn load_project_metadata() -> Result<crate::ProjectMetadata, JsValue> {
    if crate::js_exists(crate::persistence::PROJECT_FILE).await {
        let json_str = crate::js_load_file(crate::persistence::PROJECT_FILE)
            .await
            .map_err(|e| JsValue::from_str(&e))?;
        serde_json::from_str(&json_str)
            .map_err(|e| JsValue::from_str(&format!("Parse error: {}", e)))
    } else {
        Ok(crate::ProjectMetadata::default())
    }
}

// ─────────────────────────────────────────────────────────────────────────────

