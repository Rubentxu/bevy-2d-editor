//! WASM glue — editor_application as the WASM cdylib.

#![cfg(target_arch = "wasm32")]

mod clock;
mod extension_auth;
mod gallery_bridge;
mod playground_bridge;
mod scene_facade;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

use wasm_bindgen::JsValue;
use wasm_bindgen::prelude::wasm_bindgen;

use editor_bevy::hot_reload_state::{PLAY_MODE_REQUEST_FALLBACK, PlayModeRequest};
use editor_model::PendingChangeSet;
use editor_model::PendingChangeSetSummary;
use editor_model::PendingChangeSetsSessionPort;
use editor_model::error_code::ErrorCode;
use editor_model::time::{Clock, Timestamp};

use editor_bevy::Command;
use editor_bevy::CommandEnvelope;
use editor_bevy::CommandMetadata;
use editor_bevy::dispatch_command_via_kernel;

use editor_application::EditorSession;
use editor_storage_web::OpfsProjectStore;

use crate::clock::SysClock;

// ─────────────────────────────────────────────────────────────────────────────
// TASK-278 border shims: wasm_bindgen exports cannot receive the
// composition root by parameter, so they resolve it from the single
// installed container through these crate-local accessors (the ONLY
// `ports::with_composition_root` readers in this crate). Signatures
// mirror the retired `editor_model::ports::with_*` legacy shims.
// ─────────────────────────────────────────────────────────────────────────────

/// Mutable session access via the installed composition root.
pub(crate) fn with_session_mut<R, F: FnOnce(&mut dyn editor_model::EditorSessionPort) -> R>(
    f: F,
) -> Option<R> {
    editor_model::ports::with_composition_root(|root| root.with_session_mut(f)).flatten()
}

/// Read-only session access via the installed composition root.
pub(crate) fn with_session<R, F: FnOnce(&dyn editor_model::EditorSessionPort) -> R>(
    f: F,
) -> Option<R> {
    editor_model::ports::with_composition_root(|root| root.with_session(f)).flatten()
}

/// The installed root's project store, if wired.
pub(crate) fn with_project_store() -> Option<std::sync::Arc<dyn editor_model::ports::ProjectStore>> {
    editor_model::ports::with_composition_root(|root| root.project_store()).flatten()
}

/// The installed root's extension registry, if wired.
pub(crate) fn with_extension_registry(
) -> Option<std::sync::Arc<std::sync::Mutex<dyn editor_model::ports::ExtensionRegistryPort>>> {
    editor_model::ports::with_composition_root(|root| root.extension_registry()).flatten()
}

/// The installed root's importer registry, if wired.
pub(crate) fn with_importer_registry(
) -> Option<std::sync::Arc<std::sync::Mutex<dyn editor_model::ports::ImporterRegistryPort>>> {
    editor_model::ports::with_composition_root(|root| root.importer_registry()).flatten()
}

/// The installed root's ChangeSet service, if wired.
pub(crate) fn with_change_set_service(
) -> Option<std::sync::Arc<dyn editor_model::ports::ChangeSetServicePort>> {
    editor_model::ports::with_composition_root(|root| root.change_set_service()).flatten()
}

// ─────────────────────────────────────────────────────────────────────────────
// Global session registration (ADR-0031 compliant)
// ─────────────────────────────────────────────────────────────────────────────
//
// The pending ChangeSets map lives inside `EditorSession`. WASM exports below
// access it through the single `APP_CONTAINER` published by
// `init_project_store()`. This is the canonical application-level owner of
// mutable project/editing state — no thread_local, no unsafe pointer bridge,
// no ambient mutable store.
//
// `AppContainer` unifies the store and session registration: both the
// concrete `OpfsProjectStore` (needed by the test-only rehydrate bridge,
// since the `ProjectStore` trait does not expose `hydrate()`) and the
// `EditorSession` derive from one published container. The editor-model
// thread_local port mirrors (`PROJECT_STORE`, `EDITOR_SESSION`, registries)
// are registered exactly once, from this container, at publication time —
// Bevy reads them through the ports because it cannot import editor-wasm.

/// The single published application container for the WASM target.
struct AppContainer {
    session: Arc<Mutex<EditorSession>>,
    opfs_store: Arc<OpfsProjectStore>,
    /// Reimport sidecars stashed at queue time, keyed by change-set ID.
    /// Written to the store only when the queued ops are fully approved
    /// (the real commit); discarded on reject. See TASK-49.
    pending_reimport_sidecars:
        Arc<Mutex<BTreeMap<String, editor_application::reimport::PendingReimportSidecar>>>,
    /// Graphic-session playground session (TASK-269): the
    /// shared composition books (experiments, ChangeSets,
    /// annotations) for GUI panel + WebMCP flows. Its
    /// generator registry hydrates from the OPFS store.
    playground: Arc<Mutex<editor_application::GraphicPlaygroundSession>>,
    /// Host-issued extension session tokens (TASK-303): opaque token →
    /// extension_id, minted host-side at registration and revoked on
    /// unregister. In-memory only; lives and dies with the container.
    extension_sessions: Arc<Mutex<extension_auth::ExtensionSessionStore>>,
}

static APP_CONTAINER: OnceLock<AppContainer> = OnceLock::new();

/// Access the global `EditorSession`. Returns an error if the session has not
/// been initialized (i.e. `init_project_store()` was not called yet).
/// TASK-336: typed WASM-boundary error throw — the shared
/// `{code, message}` JSON string (the same shape every service
/// `error_object()` produces). Write exports throw this so the
/// frontend branches on the stable `code`, never on message
/// text; messages stay byte-identical to the pre-TASK-336
/// strings. Read-only exports keep their existing forms unless
/// they already use this shape.
pub(crate) fn typed_error_jvalue(code: ErrorCode, message: impl Into<String>) -> JsValue {
    JsValue::from_str(
        &serde_json::json!({ "code": code, "message": message.into() }).to_string(),
    )
}

fn session() -> Result<Arc<Mutex<EditorSession>>, JsValue> {
    APP_CONTAINER
        .get()
        .map(|container| container.session.clone())
        .ok_or_else(|| JsValue::from_str("EditorSession not initialized"))
}

/// TASK-377: durable home of the pending book inside the OPFS project
/// store (same store that persists scenes since TASK-357; `hydrate()`
/// lists the whole tree, so the file re-enters the mirror on reload).
const PENDING_BOOK_PATH: &str = "pending-change-sets.json";

fn pending_book_bytes(map: &BTreeMap<String, PendingChangeSet>) -> Option<Vec<u8>> {
    serde_json::to_vec(map).ok()
}

/// Stage the serialized pending book in OPFS and flush it from a spawned
/// task (the submit/approve exports are synchronous). Failures are
/// logged to the console, never silent: a proposal whose book cannot
/// be staged/flushed stays session-only for this run.
fn persist_pending_book_bytes(bytes: Vec<u8>) {
    use editor_model::ports::ProjectStore as _;
    let Some(container) = APP_CONTAINER.get() else {
        return;
    };
    match container.opfs_store.write(PENDING_BOOK_PATH, &bytes, true) {
        Ok(()) => {
            let store = container.opfs_store.clone();
            wasm_bindgen_futures::spawn_local(async move {
                if let Err(e) = store.flush().await {
                    eprintln!(
                        "pending-change-sets: OPFS flush failed; proposals may not survive reload: {e}"
                    );
                }
            });
        }
        Err(e) => {
            eprintln!("pending-change-sets: staging book write failed; proposals stay session-only: {e}")
        }
    }
}

/// TASK-377: rehydrate the pending book from the OPFS project store
/// into a freshly built session (called pre-publication by
/// `init_project_store`). Entries re-run the submit-boundary shape
/// checks; anything malformed is skipped loudly, never silently.
fn restore_pending_book(
    store: &OpfsProjectStore,
    map: &mut BTreeMap<String, PendingChangeSet>,
) {
    use editor_model::ports::ProjectStore as _;
    let Ok(bytes) = store.read(PENDING_BOOK_PATH) else {
        return;
    };
    let parsed: BTreeMap<String, PendingChangeSet> = match serde_json::from_slice(&bytes) {
        Ok(p) => p,
        Err(e) => {
            eprintln!(
                "pending-change-sets: stored book unreadable ({e}); starting with no pending proposals"
            );
            return;
        }
    };
    for (id, cs) in parsed {
        if cs.id != id || cs.ops.is_empty() {
            eprintln!("pending-change-sets: skipping malformed stored proposal {id}");
            continue;
        }
        if let Err(e) = validate_pending_principal(&cs.origin, &cs.actor) {
            eprintln!("pending-change-sets: skipping stored proposal {id} with invalid principal: {e}");
            continue;
        }
        map.insert(id, cs);
    }
}

/// Run a closure with mutable access to the pending change-sets map.
///
/// Locks are released as soon as the closure returns. Callers must drop any
/// reference returned by the closure before calling another WASM export that
/// takes the session lock.
///
/// TASK-377: every mutation through this single choke point persists
/// the whole book to OPFS (serialized [`PendingChangeSet`] map — the
/// same typed envelope the submit lane accepts), so pending proposals
/// survive a page reload in the same browser profile.
fn with_pending_change_sets_mut<R, F: FnOnce(&mut BTreeMap<String, PendingChangeSet>) -> R>(
    f: F,
) -> Result<R, JsValue> {
    let sess = session()?;
    let (result, changed_bytes) = {
        let mut guard = sess
            .lock()
            .map_err(|e| JsValue::from_str(&format!("Session lock poisoned: {}", e)))?;
        let before = pending_book_bytes(guard.pending_change_sets());
        let result = f(guard.pending_change_sets_mut());
        let after = pending_book_bytes(guard.pending_change_sets());
        if before.is_some() && after.is_none() {
            eprintln!("pending-change-sets: book serialization failed after mutation; proposals stay session-only");
        }
        let changed = match (&before, &after) {
            (Some(b), Some(a)) if b != a => after,
            (None, Some(_)) => after,
            _ => None,
        };
        (result, changed)
    };
    if let Some(bytes) = changed_bytes {
        persist_pending_book_bytes(bytes);
    }
    Ok(result)
}

/// Access the pending reimport-sidecars stash (TASK-49). Entries are
/// created by `reimport_external_source_wasm` at queue time and consumed by
/// the approval/rejection paths; the stash lock is never held together with
/// the session lock except in the reimport route (sidecars → session order).
fn pending_reimport_sidecars() -> Result<
    Arc<Mutex<BTreeMap<String, editor_application::reimport::PendingReimportSidecar>>>,
    JsValue,
> {
    APP_CONTAINER
        .get()
        .map(|container| container.pending_reimport_sidecars.clone())
        .ok_or_else(|| JsValue::from_str("EditorSession not initialized"))
}

/// The host-side extension session store (TASK-303), when the
/// container is published.
fn extension_sessions() -> Result<Arc<Mutex<extension_auth::ExtensionSessionStore>>, JsValue> {
    APP_CONTAINER
        .get()
        .map(|container| container.extension_sessions.clone())
        .ok_or_else(|| JsValue::from_str("EditorSession not initialized"))
}

/// Mint a session token for a registered extension (TASK-303).
///
/// Fails closed unless the extension is currently registered: the token
/// is an opaque UUIDv4 generated host-side (never derived from
/// caller-supplied strings) and bound to the extension id in the
/// host-side store. Callers later present the token; the host resolves
/// the identity from the store, ignoring any declared identity.
fn mint_extension_session(extension_id: &str) -> Result<String, JsValue> {
    let registry = with_extension_registry()
        .ok_or_else(|| JsValue::from_str("Extension registry not initialized"))?;
    {
        let guard = registry
            .lock()
            .map_err(|e| JsValue::from_str(&format!("Registry lock poisoned: {}", e)))?;
        if guard.get(extension_id).is_none() {
            return Err(typed_error_jvalue(
                ErrorCode::NotFound,
                format!(
                    "Extension '{}' is not registered; no session token issued",
                    extension_id
                ),
            ));
        }
    }
    let token = uuid::Uuid::new_v4().to_string();
    let store = extension_sessions()?;
    let mut guard = store
        .lock()
        .map_err(|e| JsValue::from_str(&format!("Extension session lock poisoned: {}", e)))?;
    guard.issue(token.clone(), extension_id.to_string());
    Ok(token)
}

/// Resolve a presented session token to its registered extension id
/// (TASK-303): token binding from the host-side store, then a live
/// registry membership check (fail-closed if unregistered meanwhile).
fn resolve_registered_extension(session_token: &str) -> Result<String, JsValue> {
    let store = extension_sessions()?;
    let guard = store
        .lock()
        .map_err(|e| JsValue::from_str(&format!("Extension session lock poisoned: {}", e)))?;
    let extension_id = guard
        .resolve(session_token)
        .ok_or_else(|| {
            typed_error_jvalue(ErrorCode::PermissionDenied, "Invalid or revoked extension session token")
        })?;
    drop(guard);

    let registry = with_extension_registry()
        .ok_or_else(|| JsValue::from_str("Extension registry not initialized"))?;
    let registry_guard = registry
        .lock()
        .map_err(|e| JsValue::from_str(&format!("Registry lock poisoned: {}", e)))?;
    if registry_guard.get(&extension_id).is_none() {
        return Err(typed_error_jvalue(
            ErrorCode::PermissionDenied,
            "Extension session revoked: extension is no longer registered",
        ));
    }
    Ok(extension_id)
}

/// The graphic playground session holder (TASK-269), when
/// the container is published. Bridge-only accessor for
/// `playground_bridge`.
pub(crate) fn playground_container(
) -> Option<Arc<Mutex<editor_application::GraphicPlaygroundSession>>> {
    APP_CONTAINER
        .get()
        .map(|container| container.playground.clone())
}

/// Full summaries of the GUI pending book (ChangeWorkbench),
/// for the playground snapshot merge.
pub(crate) fn gui_pending_summaries() -> Result<Vec<PendingChangeSetSummary>, JsValue> {
    with_pending_change_sets(|map| {
        map.values()
            .map(PendingChangeSetSummary::from)
            .collect::<Vec<_>>()
    })
}

/// Full payloads of the GUI pending book, for the bridge's
/// GUI→graphic import at flow start (TASK-269): proposals
/// staged through the ChangeWorkbench book become visible to
/// playground preview/apply/reject steps on the graphic lane.
pub(crate) fn gui_pending_change_sets_full() -> Result<Vec<PendingChangeSet>, JsValue> {
    with_pending_change_sets(|map| map.values().cloned().collect())
}

/// Insert one flow-staged proposal into the GUI pending book
/// (ChangeWorkbench visibility for playground publishes).
pub(crate) fn insert_gui_pending(cs: PendingChangeSet) -> Result<(), JsValue> {
    let change_id = cs.id.clone();
    with_pending_change_sets_mut(|map| {
        map.insert(change_id, cs);
    })
}

/// Remove one consumed proposal from the GUI pending book
/// (flow-applied or flow-rejected).
pub(crate) fn remove_gui_pending(change_id: &str) -> Result<(), JsValue> {
    with_pending_change_sets_mut(|map| {
        map.remove(change_id);
    })
}

/// Run a closure with read-only access to the pending change-sets map.
fn with_pending_change_sets<R, F: FnOnce(&BTreeMap<String, PendingChangeSet>) -> R>(
    f: F,
) -> Result<R, JsValue> {
    let sess = session()?;
    let guard = sess
        .lock()
        .map_err(|e| JsValue::from_str(&format!("Session lock poisoned: {}", e)))?;
    Ok(f(guard.pending_change_sets()))
}

// ─────────────────────────────────────────────────────────────────────────────
// ChangeWorkbench WASM exports (ADR-0039)
// ─────────────────────────────────────────────────────────────────────────────

/// Validate a pending ChangeSet's `(origin, actor)` pair at the submit
/// boundary (TASK-22): typed [`editor_model::Principal`] parse plus
/// kind agreement with the declared origin.
///
/// Single legacy exception: the Rust-internal apply-back producer
/// (`create_apply_back_change_set_wasm`) stores
/// `("RuntimeApplyBack", "runtime:apply-back")` directly; that actor is
/// not a `Principal` and carries no extension/importer standing (its
/// approval dispatches as the legacy Human fallback). The pair is
/// accepted here so that producer's resubmission path keeps working.
fn validate_pending_principal(
    origin: &editor_model::transaction::ChangeOrigin,
    actor: &editor_model::Principal,
) -> Result<(), String> {
    // Single legacy exception (TASK-338 typed form): the Rust-internal
    // apply-back producer's pair, preserved verbatim as `Unknown`.
    if *origin == editor_model::transaction::ChangeOrigin::RuntimeApplyBack
        && matches!(actor, editor_model::Principal::Unknown(raw) if raw == "runtime:apply-back")
    {
        return Ok(());
    }
    // Strict shape re-validation from the wire, then typed kind
    // agreement — the TASK-22 semantics, over the typed fields.
    let parsed =
        editor_model::Principal::parse(&actor.to_wire()).map_err(|e| e.to_string())?;
    if parsed.matches_origin(origin) {
        Ok(())
    } else {
        Err(format!(
            "principal {:?} does not match origin {:?}",
            actor.to_wire(),
            origin.name()
        ))
    }
}

/// Submit a new pending ChangeSet for approval.
///
/// The ChangeSet JSON must have shape:
/// ```json
/// {
///   "id": "agent:12345",
///   "origin": "Agent",
///   "actor": "agent:code-writer",
///   "rationale": "Refactor entity naming",
///   "ops": [SceneCommand as JSON]
/// }
/// ```
///
/// Returns the change-set ID on success, or an error string.
#[wasm_bindgen]
pub fn submit_pending_change_set(json: &str) -> Result<String, JsValue> {
    let cs: PendingChangeSet = serde_json::from_str(json).map_err(|e| {
        typed_error_jvalue(
            ErrorCode::InvalidInput,
            format!("Invalid ChangeSet JSON: {}", e),
        )
    })?;

    if cs.ops.is_empty() {
        return Err(typed_error_jvalue(
            ErrorCode::InvalidInput,
            "ChangeSet must have at least one operation",
        ));
    }

    // H0.02 (goldfish review): the permission gates key on the canonical
    // origin string, so a Plugin-authored ChangeSet submitted with e.g.
    // "plugin" (lowercase) would silently skip the ADR-0040 check. Accept
    // only canonical origins at the boundary.
    const CANONICAL_ORIGINS: [&str; 7] = [
        "Human",
        "Agent",
        "Recipe",
        "Importer",
        "Migration",
        "Plugin",
        "RuntimeApplyBack",
    ];
    if !CANONICAL_ORIGINS.contains(&cs.origin.name()) {
        return Err(typed_error_jvalue(
            ErrorCode::InvalidInput,
            format!(
                "ChangeSet origin must be one of {} (got \"{}\")",
                CANONICAL_ORIGINS.join(", "),
                cs.origin.name()
            ),
        ));
    }

    // TASK-303: the generic submit never accepts a caller-declared
    // Plugin/Importer identity — page JS declaring
    // `origin: "Plugin", actor: "extension:<victim>"` (or an importer
    // actor) could impersonate a registered extension/importer at the
    // approval gates. Plugin work enters via
    // `submit_plugin_change_set_wasm` with a host-issued session token;
    // importer work via `import_external_source_wasm`, where the host
    // resolves the real importer from the registry. The remaining
    // origins are first-party editor identities, shape-checked below.
    if cs.origin == editor_model::transaction::ChangeOrigin::Plugin
        || cs.origin == editor_model::transaction::ChangeOrigin::Importer
    {
        return Err(typed_error_jvalue(
            ErrorCode::PermissionDenied,
            format!(
                "Origin \"{}\" cannot be declared by the page caller; \
             use submit_plugin_change_set_wasm with a host-issued extension \
             session token, or import_external_source_wasm for importers",
                cs.origin.name()
            ),
        ));
    }

    // TASK-22: parse the actor wire string into a typed Principal and
    // require kind agreement with the declared origin, BEFORE the
    // ChangeSet is stored. A declared-user origin carrying
    // "extension:<id>" (or a Plugin origin carrying "user", malformed
    // lookalike ids, unknown kinds) is rejected here. This validates
    // shape and kind agreement; first-party origins are not
    // authenticated beyond that (see editor_model::principal module
    // doc). Plugin/Importer identities are authenticated by host-issued
    // session tokens / registry resolution instead (TASK-303 above).
    validate_pending_principal(&cs.origin, &cs.actor).map_err(|e| {
        typed_error_jvalue(
            ErrorCode::InvalidActor,
            format!("Invalid actor for origin \"{}\": {}", cs.origin.name(), e),
        )
    })?;

    let change_id = cs.id.clone();
    with_pending_change_sets_mut(|map| {
        map.insert(change_id.clone(), cs);
    })?;

    Ok(change_id)
}

/// Get all pending ChangeSets as a JSON array of summaries.
#[wasm_bindgen]
pub fn get_pending_change_sets() -> Result<JsValue, JsValue> {
    let summaries = with_pending_change_sets(|map| {
        map.values()
            .map(PendingChangeSetSummary::from)
            .collect::<Vec<_>>()
    })?;

    serde_wasm_bindgen::to_value(&summaries)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

/// Expose the full op payload of one pending ChangeSet (read-only).
///
/// `get_pending_change_sets` returns summaries (no ops) so the polling path
/// stays cheap; callers that need to inspect the exact operations before
/// approving them — the ChangeWorkbench detail view and the H0.03
/// fault-injection evidence — read the payload here.
#[wasm_bindgen]
pub fn get_pending_change_set_ops(change_id: &str) -> Result<JsValue, JsValue> {
    let ops = with_pending_change_sets(|map| map.get(change_id).map(|cs| cs.ops.clone()))?
        .ok_or_else(|| JsValue::from_str(&format!("ChangeSet not found: {}", change_id)))?;
    // Ops are `serde_json::Value`s: the default serde-wasm-bindgen serializer
    // turns each `Value::Object` (a map) into a JS `Map`, which consumers
    // read as `{}`. Serialize maps as plain objects so the payload has the
    // same JSON shape as the ops received at submit time.
    use serde::Serialize as _;
    ops.serialize(&serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true))
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

/// Current focused document's model revision (TASK-786): the SHA-256
/// content hash [`PendingChangeSet::base_revision`] guards on —
/// distinct from the UI counter token of `get_scene_revision`.
/// Submitters stamp guarded proposals with this value so the GUI
/// approval lane's expiry check compares like with like.
#[wasm_bindgen]
pub fn get_document_revision() -> Result<String, JsValue> {
    let doc = with_session(|s| s.focused_scene().and_then(|f| f.doc().cloned()))
        .flatten()
        .ok_or_else(|| JsValue::from_str("No active scene"))?;
    Ok(editor_model::semantic_selection::document_revision(&doc))
}

/// Preview a pending ChangeSet against the active scene (TASK-248).
///
/// Runs the one transactional core shared with the native SDK/CLI
/// (`editor_model::pending_change_set::preview_change_set` through the
/// registered [`ChangeSetServicePort`](editor_model::ports::ChangeSetServicePort),
/// with the Bevy processor as the applier): the proposal's stored base
/// revision and selection are validated against the active document,
/// then every typed op is applied to a **clone**. The active document
/// is never written — discarding the preview changes nothing, and a
/// stale proposal fails with the typed `ProposalError` JSON
/// (`revision_conflict`, …) instead of previewing against moved state.
///
/// Returns `{change_id, base_revision, preview_revision, diff, scope,
/// capability}` (TASK-786: `diff` carries per-component breakdowns;
/// `scope` is the proposal's declared scope; `capability` names the
/// authorized route, `change_set.preview`).
/// Scene-command proposals only: importer asset ops keep their existing
/// approval lane and fail the typed parse here, by design.
///
/// Approval itself (`approve_change_set` / `approve_selected_ops`)
/// keeps its documented explicit-partial contract; this export adds
/// the discardable preview/inspection step on the same core, it does
/// not fork the apply path. Browser execution is NOT_RUN (TASK-248);
/// the port route is proven natively.
#[wasm_bindgen]
pub fn preview_pending_change_set(change_id: &str) -> Result<JsValue, JsValue> {
    let cs = with_pending_change_sets(|map| map.get(change_id).cloned())?
        .ok_or_else(|| JsValue::from_str(&format!("ChangeSet not found: {}", change_id)))?;
    let doc = with_session(|s| s.focused_scene().and_then(|f| f.doc().cloned()))
        .flatten()
        .ok_or_else(|| JsValue::from_str("No active scene"))?;
    let service = with_change_set_service()
        .ok_or_else(|| JsValue::from_str("ChangeSet service not initialized"))?;
    // TASK-375: preview is store-less — a gallery scene-file op
    // fails typed here instead of materializing its file during a
    // discardable preview. Real approval below uses the kernel
    // path with the project store wired.
    let apply = editor_bevy::operation_log::ProcessorPreviewApply;
    let preview = service
        .preview_change_set(&doc, None, &cs, &apply)
        .map_err(|e| JsValue::from_str(&e.error_object().to_string()))?;
    let scope = cs
        .declared_scope()
        .map(|s| serde_json::to_value(&s).unwrap_or(serde_json::Value::Null))
        .unwrap_or(serde_json::Value::Null);
    let receipt = serde_json::json!({
        "change_id": preview.change_id,
        "base_revision": preview.base_revision,
        "preview_revision": preview.preview_revision,
        "diff": serde_json::to_value(&preview.diff).unwrap_or(serde_json::Value::Null),
        // TASK-786 AC4: declared scope + authorized capability route.
        "scope": scope,
        "capability": "change_set.preview",
    });
    use serde::Serialize as _;
    receipt
        .serialize(&serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true))
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

/// Approve all operations in a pending ChangeSet and apply them.
#[wasm_bindgen]
pub fn approve_change_set(change_id: &str) -> Result<String, JsValue> {
    let change_id = change_id.to_string();
    let indices: Vec<usize> = with_pending_change_sets(|map| {
        map.get(&change_id)
            .map(|cs| (0..cs.ops.len()).collect())
            .unwrap_or_default()
    })?;
    approve_selected_ops_impl(&change_id, &indices)
}

/// Approve only the selected operation indices in a pending ChangeSet.
///
/// `indices_json` is a JSON array of zero-based op indices to apply
/// (e.g. `[0, 2, 4]`). Ops not in the list are excluded from this approval and
/// remain pending.
///
/// Explicit-partial contract (no rollback): selected ops dispatch one by
/// one (apply-and-record through the kernel per op). A mid-apply failure
/// keeps already-applied ops applied and restores the not-yet-applied tail
/// (failed op included) as the pending ChangeSet for retry. This path does
/// not use the kernel's `partial_apply`, whose atomic-slice and
/// revalidation-exclusion semantics differ.
///
/// Success returns the receipt JSON string `{applied, applied_indices,
/// failed: null, remaining}`, where `applied` is the applied-op count,
/// `applied_indices` their original indices, and `remaining` is
/// `{id, op_count, ops}` when ops stay pending (or null when none remain).
/// On error the thrown string is the same receipt JSON plus
/// `failed: {index, error}` and a top-level `error`; pre-dispatch
/// rejections report `applied: 0` with the full ChangeSet restored.
/// Dirty/save persistence is outside this approval contract.
#[wasm_bindgen]
pub fn approve_selected_ops(change_id: &str, indices_json: &str) -> Result<String, JsValue> {
    let indices: Vec<usize> = match serde_json::from_str(indices_json) {
        Ok(indices) => indices,
        Err(e) => {
            // Every approval path emits the structured receipt, including a
            // malformed indices payload. Extraction from the registry happens
            // only inside `approve_selected_ops_impl`, so the pending entry
            // is still intact here: read its ops without mutating the map
            // (same pattern as `get_pending_change_set_ops`) and report the
            // full ChangeSet as remaining. An absent id — unreachable at
            // this point — yields an empty remainder, i.e. `remaining: null`.
            let remaining_ops: Vec<serde_json::Value> = with_pending_change_sets(|map| {
                map.get(change_id)
                    .map(|cs| cs.ops.clone())
                    .unwrap_or_default()
            })
            .unwrap_or_default();
            return Err(JsValue::from_str(&approve_receipt_json(
                change_id,
                &[],
                Some((None, format!("Invalid indices JSON: {}", e), Some(ErrorCode::InvalidInput))),
                &remaining_ops,
            )));
        }
    };
    let change_id = change_id.to_string();
    approve_selected_ops_impl(&change_id, &indices)
}

/// Restore the full pending ChangeSet unchanged (used on pre-dispatch
/// rejections so the user can inspect and retry without losing ops).
///
/// Propagates lock errors instead of swallowing them: silently losing the
/// pending ChangeSet after its removal would be data loss on the approval
/// boundary (H0.02 goldfish review).
fn restore_full_pending_change_set(change_id: &str, cs: &PendingChangeSet) -> Result<(), JsValue> {
    with_pending_change_sets_mut(|map| {
        map.insert(change_id.to_string(), cs.clone());
    })
}

/// Build the structured approval receipt JSON (see `approve_selected_ops`
/// for the contract). `remaining_ops` is the tail restored as pending:
/// the full op list for pre-dispatch rejections, or empty when nothing
/// remains. `failed` carries `(original op index, cause)`; a `None` index
/// means the failure is not attributable to a single op.
fn approve_receipt_json(
    change_id: &str,
    applied_indices: &[usize],
    failed: Option<(Option<usize>, String, Option<ErrorCode>)>,
    remaining_ops: &[serde_json::Value],
) -> String {
    let remaining = if remaining_ops.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::json!({
            "id": change_id,
            "op_count": remaining_ops.len(),
            "ops": remaining_ops,
        })
    };
    let failed_value = match &failed {
        Some((index, message, code)) => serde_json::json!({
            "index": index,
            "error": message,
            // TASK-336: stable typed code beside the human message
            // (null when the failure lane carries no code). The
            // frontend branches on this, never on message text.
            "code": code.map(|c| c.as_str()),
        }),
        None => serde_json::Value::Null,
    };
    let mut receipt = serde_json::json!({
        "applied": applied_indices.len(),
        "applied_indices": applied_indices,
        "failed": failed_value,
        "remaining": remaining,
    });
    if let Some((_, message, _)) = &failed {
        receipt["error"] = serde_json::Value::String(message.clone());
    }
    if let Some((_, _, Some(code))) = &failed {
        receipt["code"] = serde_json::Value::String(code.as_str().to_string());
    }
    serde_json::to_string(&receipt).unwrap_or_else(|_| {
        "{\"applied\":0,\"applied_indices\":[],\"failed\":null,\"remaining\":null}".to_string()
    })
}

/// Commit a queued reimport's stashed sidecar after its ops were fully
/// applied (TASK-49). Only called on the full-success path (no ops remain
/// pending): partial approvals and mid-apply failures keep the stash, and
/// rejection discards it. The stash entry is consumed either way — if the
/// sidecar write fails, the already-applied ops stay applied
/// (explicit-partial contract) and the failure surfaces in the receipt.
fn commit_reimport_sidecar_if_pending(
    change_id: &str,
    applied_indices: &[usize],
    remaining_ops: &[serde_json::Value],
) -> Result<(), JsValue> {
    let stash = {
        let sidecars = pending_reimport_sidecars()?;
        let mut guard = sidecars
            .lock()
            .map_err(|e| JsValue::from_str(&format!("Reimport sidecar lock poisoned: {}", e)))?;
        guard.remove(change_id)
    };
    let Some(stash) = stash else {
        return Ok(());
    };

    let fail = |message: String, code: Option<ErrorCode>| {
        JsValue::from_str(&approve_receipt_json(
            change_id,
            applied_indices,
            Some((None, message, code)),
            remaining_ops,
        ))
    };
    let Some(store) = with_project_store() else {
        return Err(fail(
            "Sidecar commit failed: project store not initialized".to_string(),
            Some(ErrorCode::StoreError),
        ));
    };
    editor_application::reimport::commit_pending_sidecar(store.as_ref(), &stash)
        .map_err(|e| fail(format!("Sidecar commit failed: {}", e), Some(ErrorCode::StoreError)))
}

/// One approval-ready operation of an Importer-origin ChangeSet.
///
/// Importer ops are `AssetCommand`s by contract (`BuildChangeSetOutput` is a
/// serialized `ChangeSet<AssetCommand>`, see `editor_model::importer`): the
/// built-in importers emit `AddComponent { local_id, type_id:
/// "editor.LevelDocument", values: { logical_path, document } }` — a whole
/// new `SceneAssetDocument` to create, not a scene edit. LDtk multi-level
/// imports additionally emit `WorldCommand` ops after the level documents.
/// Neither shape parses as a scene `Command` (which requires `entity_id`),
/// which is why importer approvals used to fail with
/// "missing field `entity_id`" before anything was applied.
enum ImporterOp {
    Asset(editor_bevy::asset_command::AssetCommand),
    World(editor_model::world_command::WorldCommand),
}

/// Flatten an importer `AssetCommand` (expanding `Batch` recursively) into
/// `out`, preserving emission order.
fn flatten_importer_asset_op(
    cmd: &editor_bevy::asset_command::AssetCommand,
    out: &mut Vec<editor_bevy::asset_command::AssetCommand>,
) {
    use editor_bevy::asset_command::AssetCommand;
    match cmd {
        AssetCommand::Batch { commands, .. } => {
            for inner in commands {
                flatten_importer_asset_op(inner, out);
            }
        }
        other => out.push(other.clone()),
    }
}

/// Apply one flattened importer asset op.
///
/// `created` maps the `local_id` root of each materialized LevelDocument to
/// its catalog logical path, so later component ops in the same approval
/// (e.g. Aseprite's `editor.TextureRef`) attach to the asset just created.
/// Any other op shape fails closed: the built-in importers emit only
/// LevelDocument/component ops, and silently dropping one would report an
/// approval that did not apply what was reviewed.
fn apply_importer_asset_op(
    cmd: &editor_bevy::asset_command::AssetCommand,
    created: &mut std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    use editor_bevy::asset_command::AssetCommand;
    match cmd {
        AssetCommand::AddComponent {
            local_id,
            type_id,
            values,
        } if type_id == "editor.LevelDocument" => {
            let document = values
                .get("document")
                .and_then(|v| v.as_str())
                .ok_or_else(|| {
                    format!(
                        "Importer LevelDocument op for '{}' carries no document payload",
                        local_id
                    )
                })?;
            let path = editor_bevy::materialize_imported_scene_asset(document)?;
            created.insert(local_id.clone(), path);
            Ok(())
        }
        AssetCommand::AddComponent {
            local_id,
            type_id,
            values,
        } => {
            let path = created.get(local_id).ok_or_else(|| {
                format!(
                    "Importer component op '{}' on '{}' has no preceding LevelDocument in this ChangeSet",
                    type_id, local_id
                )
            })?;
            editor_bevy::attach_imported_component(path, local_id, type_id, values.clone())
        }
        other => Err(format!(
            "Unsupported importer asset op: {}",
            serde_json::to_string(other).unwrap_or_else(|_| "\"<unserializable>\"".to_string())
        )),
    }
}

/// Internal implementation of approve_selected_ops.
///
/// Locks are taken only to extract the ChangeSet and re-insert remaining ops on
/// failure; the dispatch loop itself runs without holding the session lock to
/// avoid contention with other WASM exports.
fn approve_selected_ops_impl(change_id: &str, indices: &[usize]) -> Result<String, JsValue> {
    // Extract the ChangeSet from the registry (lock released after this scope).
    let cs = match with_pending_change_sets_mut(|map| map.remove(change_id))? {
        Some(cs) => cs,
        None => {
            return Err(JsValue::from_str(&approve_receipt_json(
                change_id,
                &[],
                Some((None, format!("ChangeSet not found: {}", change_id), Some(ErrorCode::UnknownChangeSet))),
                &[],
            )));
        }
    };

    // TASK-786 AC3: a guarded proposal (stored base revision) whose
    // observed document has moved — edited, or replaced by another
    // scene/session — is expired: restore it untouched and refuse
    // typed instead of writing over the newer state. Unguarded legacy
    // proposals keep this lane's documented behaviour (nothing to
    // compare). The check runs before any parse/dispatch decision so
    // an expired approval applies nothing at all. The full-selection
    // `approve_change_set` routes through this same impl, so both
    // approval buttons inherit the guard.
    if cs.base_revision.is_some() {
        let doc =
            with_session(|s| s.focused_scene().and_then(|f| f.doc().cloned())).flatten();
        match doc {
            Some(doc) => {
                if let Err(e) = cs.check_base_revision(&doc) {
                    restore_full_pending_change_set(change_id, &cs)?;
                    return Err(JsValue::from_str(&approve_receipt_json(
                        change_id,
                        &[],
                        Some((
                            None,
                            format!("Proposal expired: {}", e.message()),
                            Some(e.code()),
                        )),
                        &cs.ops,
                    )));
                }
            }
            None => {
                restore_full_pending_change_set(change_id, &cs)?;
                return Err(JsValue::from_str(&approve_receipt_json(
                    change_id,
                    &[],
                    Some((
                        None,
                        "Proposal expired: no active scene to verify the observed revision against; nothing was applied".to_string(),
                        Some(ErrorCode::ServiceUnavailable),
                    )),
                    &cs.ops,
                )));
            }
        }
    }

    // Canonicalize the selection: kernel `partial_apply` sorts + dedups, so
    // this path must not double-apply duplicated indices; an empty approval
    // is rejected instead of silently consuming the ChangeSet (H0.02
    // goldfish review, kernel parity).
    let mut selection: Vec<usize> = indices.to_vec();
    selection.sort_unstable();
    selection.dedup();
    if selection.is_empty() {
        restore_full_pending_change_set(change_id, &cs)?;
        return Err(JsValue::from_str(&approve_receipt_json(
            change_id,
            &[],
            Some((
                None,
                "Approval requires at least one operation index".to_string(),
                Some(ErrorCode::InvalidInput),
            )),
            &cs.ops,
        )));
    }

    // Parse the selected ops up front: a malformed op must fail the approval
    // BEFORE any dispatch or permission decision, leaving the pending
    // ChangeSet intact (H0.02 AC#3).
    //
    // Importer-origin ops parse as `AssetCommand`/`WorldCommand` (see
    // `ImporterOp`): parsing them as scene `Command`s is what produced
    // "missing field `entity_id`" for every importer approval. All other
    // origins keep the scene `Command` parse unchanged.
    let is_importer = cs.origin == editor_model::transaction::ChangeOrigin::Importer;
    let mut commands: Vec<Command> = Vec::with_capacity(selection.len());
    let mut importer_ops: Vec<ImporterOp> = Vec::with_capacity(selection.len());
    for &idx in &selection {
        let op_json = match cs.ops.get(idx) {
            Some(op) => op,
            None => {
                restore_full_pending_change_set(change_id, &cs)?;
                return Err(JsValue::from_str(&approve_receipt_json(
                    change_id,
                    &[],
                    Some((
                        Some(idx),
                        format!("Op index {} out of bounds (op count {})", idx, cs.ops.len()),
                        Some(ErrorCode::InvalidInput),
                    )),
                    &cs.ops,
                )));
            }
        };

        if is_importer {
            let parsed: Result<ImporterOp, serde_json::Error> = match serde_json::from_value::<
                editor_bevy::asset_command::AssetCommand,
            >(op_json.clone())
            {
                Ok(cmd) => Ok(ImporterOp::Asset(cmd)),
                Err(asset_err) => {
                    match serde_json::from_value::<editor_model::world_command::WorldCommand>(
                        op_json.clone(),
                    ) {
                        Ok(wc) => Ok(ImporterOp::World(wc)),
                        Err(_) => Err(asset_err),
                    }
                }
            };
            match parsed {
                Ok(op) => importer_ops.push(op),
                Err(e) => {
                    restore_full_pending_change_set(change_id, &cs)?;
                    return Err(JsValue::from_str(&approve_receipt_json(
                        change_id,
                        &[],
                        Some((
                            Some(idx),
                            format!("Invalid op JSON at index {}: {}", idx, e),
                            Some(ErrorCode::InvalidFormat),
                        )),
                        &cs.ops,
                    )));
                }
            }
            continue;
        }

        let command: Command = match serde_json::from_value(op_json.clone()) {
            Ok(c) => c,
            Err(e) => {
                restore_full_pending_change_set(change_id, &cs)?;
                return Err(JsValue::from_str(&approve_receipt_json(
                    change_id,
                    &[],
                    Some((
                        Some(idx),
                        format!("Invalid op JSON at index {}: {}", idx, e),
                        Some(ErrorCode::InvalidFormat),
                    )),
                    &cs.ops,
                )));
            }
        };
        commands.push(command);
    }

    // ADR-0040 v0.92 + H0.02: check extension permissions against the
    // resources derived from the REAL approved ops. The previous temporary
    // ChangeSet carried no ops, so `resources()` was empty and every Plugin
    // ChangeSet passed the gate (bypass).
    if cs.origin == editor_model::transaction::ChangeOrigin::Plugin {
        use editor_application::transaction::{
            check_plugin_permission, derive_resources_from_commands,
        };
        let resources = match derive_resources_from_commands(&commands) {
            Ok(r) => r,
            Err(e) => {
                restore_full_pending_change_set(change_id, &cs)?;
                return Err(JsValue::from_str(&approve_receipt_json(
                    change_id,
                    &[],
                    Some((None, format!("Unsupported plugin op: {}", e), Some(ErrorCode::Unsupported))),
                    &cs.ops,
                )));
            }
        };

        // TASK-22: parse the stored actor once into a typed Principal
        // and check it directly — no temporary ChangeSet fabrication.
        // A malformed or non-extension actor is denied fail-closed.
        let principal = match editor_model::Principal::parse(&cs.actor.to_wire()) {
            Ok(p) => p,
            Err(e) => {
                restore_full_pending_change_set(change_id, &cs)?;
                return Err(JsValue::from_str(&approve_receipt_json(
                    change_id,
                    &[],
                    Some((None, format!("Permission denied: invalid principal: {}", e), Some(ErrorCode::PermissionDenied))),
                    &cs.ops,
                )));
            }
        };

        let extension_registry = match editor_model::ports::composition_root()
            .and_then(|root| root.extension_registry())
        {
            Some(registry) => registry,
            None => {
                restore_full_pending_change_set(change_id, &cs)?;
                return Err(JsValue::from_str(&approve_receipt_json(
                    change_id,
                    &[],
                    Some((
                        None,
                        "Permission denied: extension registry not initialized".to_string(),
                        Some(ErrorCode::ServiceUnavailable),
                    )),
                    &cs.ops,
                )));
            }
        };
        if let Err(e) = check_plugin_permission(&principal, &resources, &extension_registry) {
            // H0.02 AC#3: a denied approval must not consume the pending
            // ChangeSet — restore it unchanged and mutate nothing.
            restore_full_pending_change_set(change_id, &cs)?;
            return Err(JsValue::from_str(&approve_receipt_json(
                change_id,
                &[],
                Some((None, format!("Permission denied: {}", e), Some(ErrorCode::PermissionDenied))),
                &cs.ops,
            )));
        }
    }

    // ADR-0040 step 3 + ADR-0041 v0.93: Check importer permissions.
    // This only runs for Importer-origin ChangeSets (Human/Agent/Plugin are no-ops).
    if cs.origin == editor_model::transaction::ChangeOrigin::Importer {
        use editor_application::transaction::check_importer_permission;
        // TASK-22: typed principal, checked directly (no temp ChangeSet).
        let principal = match editor_model::Principal::parse(&cs.actor.to_wire()) {
            Ok(p) => p,
            Err(e) => {
                restore_full_pending_change_set(change_id, &cs)?;
                return Err(JsValue::from_str(&approve_receipt_json(
                    change_id,
                    &[],
                    Some((None, format!("Permission denied: invalid principal: {}", e), Some(ErrorCode::PermissionDenied))),
                    &cs.ops,
                )));
            }
        };
        let importer_registry = match editor_model::ports::composition_root()
            .and_then(|root| root.importer_registry())
        {
            Some(registry) => registry,
            None => {
                restore_full_pending_change_set(change_id, &cs)?;
                return Err(JsValue::from_str(&approve_receipt_json(
                    change_id,
                    &[],
                    Some((
                        None,
                        "Permission denied: importer registry not initialized".to_string(),
                        Some(ErrorCode::ServiceUnavailable),
                    )),
                    &cs.ops,
                )));
            }
        };
        if let Err(e) = check_importer_permission(&principal, &importer_registry) {
            restore_full_pending_change_set(change_id, &cs)?;
            return Err(JsValue::from_str(&approve_receipt_json(
                change_id,
                &[],
                Some((None, format!("Permission denied: {}", e), Some(ErrorCode::PermissionDenied))),
                &cs.ops,
            )));
        }
    }

    // Hoist the metadata strings: the rationale format! ran once per command
    // in the loop before the H0.02 goldfish review.
    let authorship = cs.actor.clone();
    let workbench_rationale = format!("[ChangeWorkbench] {}", cs.rationale);

    // Apply loop: scene commands dispatch through the kernel as before;
    // importer ops materialize their LevelDocument payloads (and dispatch
    // any embedded world commands through the same kernel). Both lanes
    // share the explicit-partial failure handling below: applied ops stay
    // applied, the not-yet-applied tail is restored as pending.
    let envelope_for = |command: Command| CommandEnvelope {
        command,
        metadata: CommandMetadata {
            timestamp: SysClock::new().now().into_u64(),
            authorship: authorship.clone(),
            rationale: Some(workbench_rationale.clone()),
        },
    };

    let mut applied_count = 0usize;
    let mut apply_error: Option<String> = None;
    let mut apply_error_code: Option<ErrorCode> = None;
    if is_importer {
        let mut created: std::collections::BTreeMap<String, String> =
            std::collections::BTreeMap::new();
        for op in &importer_ops {
            let outcome: Result<(), String> = match op {
                ImporterOp::Asset(cmd) => {
                    let mut flat = Vec::new();
                    flatten_importer_asset_op(cmd, &mut flat);
                    let mut result = Ok(());
                    for sub in &flat {
                        result = apply_importer_asset_op(sub, &mut created);
                        if result.is_err() {
                            break;
                        }
                    }
                    result
                }
                ImporterOp::World(wc) => {
                    dispatch_command_via_kernel(envelope_for(Command::World(wc.clone())))
                        .map(|_| ())
                        .map_err(|e| {
                            apply_error_code = Some(e.code());
                            e.to_string()
                        })
                }
            };
            match outcome {
                Ok(()) => applied_count += 1,
                Err(e) => {
                    apply_error = Some(e);
                    break;
                }
            }
        }
    } else {
        for command in commands {
            match dispatch_command_via_kernel(envelope_for(command)) {
                Ok(_) => applied_count += 1,
                Err(e) => {
                    apply_error_code = Some(e.code());
                    apply_error = Some(e.to_string());
                    break;
                }
            }
        }
    }

    if let Some(error) = apply_error {
        // Re-insert everything that was NOT applied so the user can
        // retry: both unselected ops and selected-but-not-yet-applied
        // ones (H0.02 goldfish review; previously the selected tail was
        // silently dropped).
        let applied_set: std::collections::HashSet<usize> =
            selection.iter().take(applied_count).copied().collect();
        let remaining_ops: Vec<serde_json::Value> = (0..cs.ops.len())
            .filter(|i| !applied_set.contains(i))
            .filter_map(|i| cs.ops.get(i).cloned())
            .collect();

        if !remaining_ops.is_empty() {
            let restored_cs = PendingChangeSet {
                id: change_id.to_string(),
                origin: cs.origin.clone(),
                actor: cs.actor.clone(),
                rationale: cs.rationale.clone(),
                ops: remaining_ops.clone(),
                submitted_at_ms: cs.submitted_at_ms,
                base_revision: cs.base_revision.clone(),
                selection: cs.selection.clone(),
            };
            with_pending_change_sets_mut(|map| {
                map.insert(change_id.to_string(), restored_cs);
            })?;
        }

        // Explicit-partial: applied ops stay applied (no rollback);
        // the receipt tells the caller exactly where the apply broke.
        let failed_index = selection[applied_count];
        return Err(JsValue::from_str(&approve_receipt_json(
            change_id,
            &selection[..applied_count],
            Some((Some(failed_index), error, apply_error_code)),
            &remaining_ops,
        )));
    }

    // H0.02 goldfish review: the doc contract of `approve_selected_ops`
    // states ops NOT in the selection remain pending. The success path never
    // re-inserted them, silently discarding unselected work. Restore the
    // remainder as the pending ChangeSet.
    let applied_set: std::collections::HashSet<usize> = selection.iter().copied().collect();
    let remaining_ops: Vec<serde_json::Value> = (0..cs.ops.len())
        .filter(|i| !applied_set.contains(i))
        .filter_map(|i| cs.ops.get(i).cloned())
        .collect();
    if !remaining_ops.is_empty() {
        let restored_cs = PendingChangeSet {
            id: change_id.to_string(),
            origin: cs.origin.clone(),
            actor: cs.actor.clone(),
            rationale: cs.rationale.clone(),
            ops: remaining_ops.clone(),
            submitted_at_ms: cs.submitted_at_ms,
            base_revision: cs.base_revision.clone(),
            selection: cs.selection.clone(),
        };
        with_pending_change_sets_mut(|map| {
            map.insert(change_id.to_string(), restored_cs);
        })?;
    }

    // TASK-49: the sidecar commits only when nothing remains pending — a
    // subset approval leaves the stash in place for the eventual full
    // apply, and pre-dispatch/mid-apply failures never reach this point.
    if remaining_ops.is_empty() {
        commit_reimport_sidecar_if_pending(change_id, &selection, &remaining_ops)?;
    }

    Ok(approve_receipt_json(
        change_id,
        &selection,
        None,
        &remaining_ops,
    ))
}

/// TASK-375: remove any gallery scene file a not-yet-applied
/// proposal materialized during a trial application (kernel
/// revalidation trials apply ops on clones, but a gallery op's
/// effect is the store file itself). Only the exact canonical
/// bytes of the op's carried document are deleted — a file the
/// user touched since is never removed by a reject. Best-effort:
/// rejection itself always discards the proposal.
fn cleanup_gallery_scene_files(cs: &PendingChangeSet) {
    let Some(store) = with_project_store() else {
        return;
    };
    for op in cs.typed_ops().unwrap_or_default() {
        if let Command::CreateGallerySceneFile {
            target_path,
            document,
            ..
        } = op
        {
            let expected = document.canonical_bytes();
            if let Ok(existing) = store.read(&target_path) {
                if existing == expected {
                    let _ = store.delete(&target_path);
                }
            }
        }
    }
}

/// Reject and discard a pending ChangeSet.
#[wasm_bindgen]
pub fn reject_change_set(change_id: &str) -> Result<(), JsValue> {
    let change_id = change_id.to_string();
    // TASK-375: peek before removal so a rejected gallery proposal
    // can clean up any trial-materialized scene file (see above).
    if let Ok(Some(cs)) = with_pending_change_sets(|map| map.get(&change_id).cloned()) {
        cleanup_gallery_scene_files(&cs);
    }
    let _ = with_pending_change_sets_mut(|map| map.remove(&change_id))?;
    // TASK-49: a rejected reimport never commits its sidecar — discard the
    // stash so the stored provenance keeps describing the last real import.
    if let Ok(sidecars) = pending_reimport_sidecars() {
        if let Ok(mut guard) = sidecars.lock() {
            guard.remove(&change_id);
        }
    }
    Ok(())
}

/// Get a summary of recent change-sets (history view).
///
/// TODO(v0.90): source these from `EditorSession::recent_change_sets` once the
/// OPERATION_LOG thread_local migration is complete. For v0.89 this returns an
/// empty array — the ChangeWorkbench panel only displays pending rows, not
/// historical summaries. The export exists here so the WASM-bound name is
/// stable while the legacy `OPERATION_LOG` query in editor-bevy is phased out.
///
/// v0.91 PR1: reads from `EditorSession` via the
/// `EditorSessionPort::all_recent_change_sets` trait method. The buffer
/// is populated by `SceneSessionPort::push_recent_change_set` (called by the
/// `poll_recent_change_sets` Bevy system in editor-bevy, added separately
/// in v0.91). Returns an empty array if the session is not initialized or
/// no ChangeSets have been recorded yet.
#[wasm_bindgen]
pub fn get_change_set_summaries() -> Result<JsValue, JsValue> {
    let summaries: Vec<editor_model::ChangeSetSummary> =
        with_session(|sess| sess.all_recent_change_sets()).unwrap_or_default();
    serde_wasm_bindgen::to_value(&summaries)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

// ─────────────────────────────────────────────────────────────────────────────
// §6 Runtime Causality WASM exports
// ─────────────────────────────────────────────────────────────────────────────

/// Get the last rebuild cause recorded by §6.
///
/// Returns `JsValue::NULL` if no rebuild cause has been recorded yet, or if
/// the session has not been initialized.
///
/// v0.90 PR2: reads from the canonical `EditorSession::preview_inspector`
/// field via the `EditorSessionPort` trait (no more dual-read fallback
/// from the removed editor-bevy thread_local). ADR-0052.
#[wasm_bindgen]
pub fn get_rebuild_cause_wasm() -> Result<JsValue, JsValue> {
    let cause = with_session_mut(|sess| sess.last_rebuild_cause_mut().clone())
        .flatten();
    match cause {
        Some(c) => serde_wasm_bindgen::to_value(&c)
            .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e))),
        None => Ok(JsValue::NULL),
    }
}

/// Get all logic activation events from the ring buffer.
///
/// Returns a JSON array of [`editor_model::logic_activation::LogicActivationEvent`].
#[wasm_bindgen]
pub fn get_logic_activation_events_wasm() -> Result<JsValue, JsValue> {
    let sess = session()?;
    let guard = sess.lock().map_err(|e| JsValue::from_str(&e.to_string()))?;
    let events: Vec<_> = guard.logic_activation_ring().iter().cloned().collect();
    serde_wasm_bindgen::to_value(&events)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

// ─────────────────────────────────────────────────────────────────────────────
// Project store + session initialization
// ─────────────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────────────
// Runtime Apply-Back — Play Mode Enter/Exit (ADR-0042)
// ─────────────────────────────────────────────────────────────────────────────

/// Enter play mode: snapshot tunable baselines and set PlayModeRequest.
///
/// Captures baselines synchronously from `SCENE_DOC` (before setting the
/// request) so they are stored in `EditorSession.tunable_baselines` immediately.
/// Bevy's `process_play_mode_request` will re-capture via the Bevy query path
/// into `TUNABLE_BASELINES` thread-local, but those are not used since we
/// already stored them from the scene document directly.
#[wasm_bindgen]
pub fn enter_play_mode() -> Result<(), JsValue> {
    // Capture tunable baselines from the scene document BEFORE setting the request.
    // This is the synchronous path — Bevy may not have run yet.
    let baselines_json = editor_bevy::preview_runtime::capture_baselines_from_scene_doc();

    // Store in session (the session is Arc<Mutex<EditorSession>>).
    let sess = session()?;
    let mut guard = sess
        .lock()
        .map_err(|e| JsValue::from_str(&format!("Session lock poisoned: {}", e)))?;
    let baselines: BTreeMap<String, serde_json::Value> =
        serde_json::from_str(&baselines_json).unwrap_or_default();
    guard.snapshot_tunable_baselines(baselines);
    // TASK-788 AC3: a new run starts without the previous run's
    // pending deltas or activation events (the world-side Enter
    // path clears the same state for non-WASM hosts).
    use editor_model::{LogicSessionPort, RuntimeSessionPort};
    guard.runtime_delta_buffer_mut().clear();
    guard.logic_activation_ring_mut().clear();

    // Signal Bevy to enter play mode (processed on next animation frame).
    PLAY_MODE_REQUEST_FALLBACK.with(|r| *r.borrow_mut() = Some(PlayModeRequest::Enter));

    Ok(())
}

/// Exit play mode: set PlayModeRequest to trigger transform restore.
#[wasm_bindgen]
pub fn exit_play_mode() -> Result<(), JsValue> {
    PLAY_MODE_REQUEST_FALLBACK.with(|r| *r.borrow_mut() = Some(PlayModeRequest::Exit));
    Ok(())
}

/// TASK-788: queue a pause/resume for the live play attempt. The
/// owning world folds it into its `PlaySession` next frame
/// (`apply_queued_play_controls`); the authored document is never
/// touched.
#[wasm_bindgen]
pub fn set_play_paused_wasm(paused: bool) {
    editor_bevy::preview_runtime::queue_play_paused(paused);
}

/// TASK-788: queue exactly one simulation tick while paused. The
/// request is consumed at frame end, so it can never duplicate a
/// tick or a jump edge (TASK-626 stance).
#[wasm_bindgen]
pub fn request_play_step_wasm() {
    editor_bevy::preview_runtime::queue_play_step();
}

/// TASK-788: read the per-tick Play inspection snapshot published
/// by the owning world at frame end (tick, actor, camera, held
/// input, resources + the transient/persistent split). Returns
/// `"null"` before any attempt publishes.
#[wasm_bindgen]
pub fn get_play_tick_inspection_wasm() -> Result<String, JsValue> {
    let snapshot = editor_bevy::preview_inspector::get_play_tick_inspection();
    serde_json::to_string(&snapshot)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

/// TASK-788 AC3: cancel the apply-back — drop every pending
/// runtime delta without building a ChangeSet. The authored
/// document was only read by the delta seam, so discarding the
/// buffer preserves it verbatim. Returns the dropped count.
#[wasm_bindgen]
pub fn discard_runtime_deltas_wasm() -> Result<String, JsValue> {
    let dropped = editor_bevy::preview_runtime::discard_runtime_deltas();
    Ok(dropped.to_string())
}

/// Get the current tunable baselines stored in the session.
///
/// Used by the frontend to display baseline vs. current values in the
/// Runtime Apply-Back UI before the user approves or rejects deltas.
#[wasm_bindgen]
pub fn get_tunable_baselines_wasm() -> Result<String, JsValue> {
    let sess = session()?;
    let guard = sess
        .lock()
        .map_err(|e| JsValue::from_str(&format!("Session lock poisoned: {}", e)))?;
    let baselines = guard.tunable_baselines();
    serde_json::to_string(baselines)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

/// Get runtime deltas computed on the last PlayModeExit.
#[wasm_bindgen]
pub fn get_runtime_deltas_wasm() -> Result<String, JsValue> {
    let sess = session()?;
    let guard = sess
        .lock()
        .map_err(|e| JsValue::from_str(&format!("Session lock poisoned: {}", e)))?;
    let deltas: Vec<_> = guard.runtime_delta_buffer().iter().cloned().collect();
    serde_json::to_string(&deltas)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

/// Create an apply-back ChangeSet from the current runtime deltas and store it
/// in the pending ChangeSets map (ADR-0042).
///
/// Returns the ChangeSet ID.
#[wasm_bindgen]
pub fn create_apply_back_change_set_wasm(rationale: &str) -> Result<String, JsValue> {
    use editor_model::PendingChangeSet;
    use editor_model::PendingChangeSetSummary;

    let sess = session()?;
    let deltas = {
        let guard = sess
            .lock()
            .map_err(|e| JsValue::from_str(&format!("Session lock poisoned: {}", e)))?;
        guard
            .runtime_delta_buffer()
            .iter()
            .cloned()
            .collect::<Vec<_>>()
    };

    if deltas.is_empty() {
        return Err(typed_error_jvalue(
            ErrorCode::InvalidInput,
            "No runtime deltas to apply back",
        ));
    }

    // Build SceneCommands from deltas (one per changed field).
    let ops: Vec<serde_json::Value> = deltas
        .iter()
        .map(|delta| {
            serde_json::json!({
                "UpdateComponent": {
                    "instance_id": delta.instance_id,
                    "component_type_id": delta.component_type_id,
                    "field_path": delta.field_path,
                    "value": delta.runtime_value,
                }
            })
        })
        .collect();

    let change_id = format!("apply-back:{}", SysClock::new().now().into_u64());

    let cs = PendingChangeSet {
        id: change_id.clone(),
        origin: editor_model::transaction::ChangeOrigin::RuntimeApplyBack,
        actor: editor_model::Principal::Unknown("runtime:apply-back".to_string()),
        rationale: rationale.to_string(),
        ops,
        submitted_at_ms: SysClock::new().now().into_u64(),
        base_revision: None,
        selection: None,
    };

    with_pending_change_sets_mut(|map| {
        map.insert(change_id.clone(), cs);
    })?;

    Ok(change_id)
}

// ─────────────────────────────────────────────────────────────────────────────
// Extension registry WASM exports (ADR-0040 — v0.92)
// ─────────────────────────────────────────────────────────────────────────────

/// Get mutable access to the extension registry via the global port.
fn with_ext_registry_mut<R, F: FnOnce(&mut dyn editor_model::ports::ExtensionRegistryPort) -> R>(
    f: F,
) -> Result<R, JsValue> {
    let registry = with_extension_registry()
        .ok_or_else(|| JsValue::from_str("Extension registry not initialized"))?;
    let mut guard = registry
        .lock()
        .map_err(|e| JsValue::from_str(&format!("Registry lock poisoned: {}", e)))?;
    Ok(f(&mut *guard))
}

/// Register an extension from a JSON manifest.
///
/// Accepts an `ExtensionManifest` JSON object. Returns a JSON object with
/// `handle` (registry counter, informational only), `session_token`
/// (TASK-303: the opaque host-issued token bound to this registration —
/// present it to `submit_plugin_change_set_wasm` instead of declaring an
/// extension id), and `summary` fields on success.
#[wasm_bindgen]
pub fn register_extension_wasm(json: &str) -> Result<String, JsValue> {
    use editor_model::extension::ExtensionSummary;
    use editor_model::ports::ExtensionRegistryPort;

    let manifest: editor_model::extension::ExtensionManifest = serde_json::from_str(json)
        .map_err(|e| {
            typed_error_jvalue(ErrorCode::InvalidInput, format!("Invalid manifest JSON: {}", e))
        })?;

    let handle = with_ext_registry_mut(|reg| reg.register(manifest.clone()))?
        .map_err(|e| {
            typed_error_jvalue(ErrorCode::InvalidInput, format!("ExtensionError: {}", e))
        })?;

    // TASK-303: registration is the issuance point — mint the session
    // token bound to this extension and hand it to the registrant.
    let session_token = mint_extension_session(&manifest.id.0)?;

    let summary = ExtensionSummary::from(&manifest);
    let response = serde_json::json!({
        "handle": handle.to_u64(),
        "session_token": session_token,
        "summary": summary,
    });
    serde_json::to_string(&response)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

/// List all registered extensions as a JSON array of summaries.
#[wasm_bindgen]
pub fn list_extensions_wasm() -> Result<String, JsValue> {

    let summaries = with_extension_registry()
        .ok_or_else(|| JsValue::from_str("Extension registry not initialized"))?
        .lock()
        .map_err(|e| JsValue::from_str(&format!("Registry lock poisoned: {}", e)))?
        .list();

    serde_json::to_string(&summaries)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

/// Unregister an extension by ID.
///
/// TASK-303: a successful unregister revokes every session token issued
/// for the extension, so held copies stop authorizing immediately.
#[wasm_bindgen]
pub fn unregister_extension_wasm(id: &str) -> Result<(), JsValue> {
    with_ext_registry_mut(|reg| reg.unregister(id))?
        .map_err(|e| {
            typed_error_jvalue(ErrorCode::InvalidInput, format!("ExtensionError: {}", e))
        })?;
    if let Ok(store) = extension_sessions() {
        if let Ok(mut guard) = store.lock() {
            guard.revoke_extension(id);
        }
    }
    Ok(())
}

/// Mint a session token for an already-registered extension (TASK-303).
///
/// Registration is the issuance point: extensions registered through
/// `register_extension_wasm` receive their token in that response. This
/// export covers extensions the host itself registered at startup (the
/// built-in extensions seeded by `EditorSession::with_builtins`), whose
/// registrant is the host, not a manifest submission. Fails closed
/// unless the extension is currently registered. Page scripts operate in
/// the same trust domain that performs registration today; the token's
/// value is that a holder can only ever act as the extension the token
/// was bound to — declared identities are ignored at submit time.
#[wasm_bindgen]
pub fn mint_extension_session_wasm(extension_id: &str) -> Result<String, JsValue> {
    mint_extension_session(extension_id)
}

/// Submit a plugin ChangeSet for approval.
///
/// The first argument is the opaque session token issued host-side at
/// registration (TASK-303) — NOT an extension id. The host resolves the
/// token to its registered extension and builds `origin: "Plugin"` /
/// `actor: "extension:<resolved id>"` from that binding; any identity
/// declared in the JSON (or a foreign/dead token) never authorizes as
/// another extension. Routes into the pending book visible in the
/// ChangeWorkbench per ADR-0040; the Plugin permission check at approval
/// is unchanged.
#[wasm_bindgen]
pub fn submit_plugin_change_set_wasm(
    session_token: &str,
    change_set_json: &str,
) -> Result<String, JsValue> {
    use editor_model::PendingChangeSet;

    let mut cs: PendingChangeSet = serde_json::from_str(change_set_json).map_err(|e| {
        typed_error_jvalue(
            ErrorCode::InvalidInput,
            format!("Invalid ChangeSet JSON: {}", e),
        )
    })?;

    if cs.ops.is_empty() {
        // Mirror the submit_pending_change_set guard (H0.02 goldfish review):
        // an empty-ops Plugin ChangeSet would pass the permission check over
        // an empty resource set.
        return Err(typed_error_jvalue(
            ErrorCode::InvalidInput,
            "Plugin ChangeSet must have at least one operation",
        ));
    }

    // TASK-303 (was TASK-22's declared-id validation): resolve the
    // host-issued token to its registered extension. A caller-supplied
    // extension id string is not a token and resolves to nothing; a
    // token issued for another extension resolves to THAT extension,
    // so its ChangeSet is gated by that extension's own permissions —
    // never by the declared/victim identity.
    let extension_id = resolve_registered_extension(session_token)?;
    let principal = editor_model::Principal::extension(&extension_id)
        .map_err(|e| {
            typed_error_jvalue(ErrorCode::InvalidActor, format!("Invalid extension id: {}", e))
        })?;

    // Override origin and actor to reflect plugin provenance. The
    // caller-supplied JSON origin/actor are discarded in favour of the
    // validated typed principal.
    cs.origin = editor_model::transaction::ChangeOrigin::Plugin;
    cs.actor = principal;

    let change_id = cs.id.clone();
    with_pending_change_sets_mut(|map| {
        map.insert(change_id.clone(), cs);
    })?;

    Ok(change_id)
}

// ─────────────────────────────────────────────────────────────────────────────
// Importer WASM exports (ADR-0040 step 3 + ADR-0041 — v0.93)
// ─────────────────────────────────────────────────────────────────────────────

/// Get the importer registry from the global session (mutable).
fn with_importer_registry_mut<
    R,
    F: FnOnce(&mut dyn editor_model::ports::ImporterRegistryPort) -> R,
>(
    f: F,
) -> Result<R, JsValue> {
    let registry = with_importer_registry()
        .ok_or_else(|| JsValue::from_str("Importer registry not initialized"))?;
    let mut guard = registry
        .lock()
        .map_err(|e| JsValue::from_str(&format!("Registry lock poisoned: {}", e)))?;
    Ok(f(&mut *guard))
}

/// The real `Importer` implementation for a built-in importer id.
///
/// Delegates to `editor_bevy::importer::real_importer_for_id` (the crate
/// that owns the concrete implementations). Any other id returns `None`
/// and the caller must surface a typed Unsupported error — never a stub.
fn real_importer_for_id(id: &str) -> Option<std::sync::Arc<dyn editor_model::importer::Importer>> {
    editor_bevy::importer::real_importer_for_id(id)
}

/// Register an importer from a JSON descriptor.
///
/// Only built-in ids (`builtin.aseprite`, `builtin.ldtk`, `builtin.tiled`)
/// can be registered here, and they attach the real `editor_bevy`
/// implementation. Any other id is rejected with a typed Unsupported
/// error naming the id and kind: custom JS importers cannot be registered
/// from the WASM surface, and registering a no-op stub would let a later
/// import report success while producing nothing.
#[wasm_bindgen]
pub fn register_importer_wasm(json: &str) -> Result<String, JsValue> {
    use editor_model::importer::{Importer, ImporterDescriptor, ImporterError};
    use editor_model::ports::ImporterRegistryPort;

    let descriptor: ImporterDescriptor = serde_json::from_str(json)
        .map_err(|e| {
            typed_error_jvalue(ErrorCode::InvalidInput, format!("Invalid descriptor JSON: {}", e))
        })?;

    let Some(importer) = real_importer_for_id(&descriptor.id) else {
        return Err(typed_error_jvalue(
            ErrorCode::Unsupported,
            format!(
                "Unsupported: no real importer implementation for '{}' (kind {:?}); \
             custom importers cannot be registered from the WASM surface",
                descriptor.id, descriptor.kind
            ),
        ));
    };
    let real_descriptor = importer.descriptor();
    if real_descriptor.kind != descriptor.kind {
        return Err(typed_error_jvalue(
            ErrorCode::Unsupported,
            format!(
                "Unsupported: importer '{}' handles kind {:?}, not {:?}",
                descriptor.id, real_descriptor.kind, descriptor.kind
            ),
        ));
    }

    let result = with_importer_registry_mut(|reg| {
        if reg.is_registered(&descriptor.id) {
            reg.attach_importer_for_id(&descriptor.id, importer)
        } else {
            reg.register(descriptor.clone(), importer).map(|_| ())
        }
    });
    // Flatten: result is Result<Result<(), ImporterError>, JsValue>
    match result {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => {
            return Err(typed_error_jvalue(
                if e.is_unsupported_kind() || e.is_unsupported_version() {
                    ErrorCode::Unsupported
                } else {
                    ErrorCode::InvalidInput
                },
                format!("Registration failed: {}", e),
            ));
        }
        Err(e) => {
            // e is JsValue - this is the "importer registry not initialized" case
            return Err(e);
        }
    }

    Ok(serde_json::json!({ "ok": true }).to_string())
}

/// List all registered importers as a JSON array of descriptors.
///
/// Accepts an optional `kind` filter string ("Aseprite", "Ldtk", "Tiled", or
/// "Custom" for unknown kinds). If `kind` is `None` or not provided, returns
/// all registered importers.
#[wasm_bindgen]
pub fn list_importers_wasm(kind: Option<String>) -> Result<String, JsValue> {
    use editor_model::external_source::ExternalSourceKind;

    let registry = with_importer_registry()
        .ok_or_else(|| JsValue::from_str("Importer registry not initialized"))?;
    let registry = registry
        .lock()
        .map_err(|e| JsValue::from_str(&format!("Registry lock poisoned: {}", e)))?;

    let result: Vec<_> = if let Some(kind_str) = kind {
        let filter_kind = match kind_str.to_lowercase().as_str() {
            "aseprite" => ExternalSourceKind::Aseprite,
            "ldtk" => ExternalSourceKind::Ldtk,
            "tiled" => ExternalSourceKind::Tiled,
            other => ExternalSourceKind::Custom(other.to_string()),
        };
        registry.list_by_kind(&filter_kind)
    } else {
        // No filter — return all
        let mut all: Vec<_> = Vec::new();
        all.extend(registry.list_by_kind(&ExternalSourceKind::Aseprite));
        all.extend(registry.list_by_kind(&ExternalSourceKind::Ldtk));
        all.extend(registry.list_by_kind(&ExternalSourceKind::Tiled));
        all
    };

    serde_json::to_string(&result)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

/// Import an external source file (Aseprite, LDtk, Tiled) and queue its ChangeSet.
///
/// Accepts `kind` (string), `source_uri` (string), `bytes_b64` (base64-encoded file bytes),
/// and `target_resource_ref` (destination path in the project).
///
/// The registered real importer for `kind` parses the bytes and builds the
/// operations; the queued `PendingChangeSet` carries them with actor
/// `importer:<real importer id>`, gated by the typed importer permission
/// check, and the provenance sidecar is written before queueing. A format
/// with no real importer, or an importer that produces nothing, is a typed
/// `Unsupported:`/`Import error:` rejection — an empty ChangeSet is never
/// reported as a successful import.
///
/// Returns a JSON object with `change_set_id`, `sidecar_path`, `importer_id`,
/// `op_count`, `resource_draft_count`, and `parse_output` on success.
#[wasm_bindgen]
pub fn import_external_source_wasm(
    kind: &str,
    source_uri: &str,
    bytes_b64: &str,
    target_resource_ref: &str,
) -> Result<String, JsValue> {
    use editor_application::importer_registry::build_import_change_set;
    use editor_application::transaction::check_importer_permission;
    use editor_model::external_source::ExternalSourceKind;
    use editor_model::importer::{Importer, ImporterError};
    use editor_model::ports::ImporterRegistryPort;

    // Parse the kind
    let source_kind = match kind {
        "Aseprite" | "aseprite" => ExternalSourceKind::Aseprite,
        "Ldtk" | "ldtk" => ExternalSourceKind::Ldtk,
        "Tiled" | "tiled" => ExternalSourceKind::Tiled,
        other => ExternalSourceKind::Custom(other.to_string()),
    };

    // Decode base64 bytes
    let bytes = base64_decode(bytes_b64)?;

    // Resolve the real importer for this kind (cloned out of the registry
    // lock: the permission check below re-locks the same registry).
    let (importer_id, importer, importer_registry) = {
        let registry = with_importer_registry()
            .ok_or_else(|| JsValue::from_str("Importer registry not initialized"))?;
        let (importer_id, impl_arc) = {
            let guard = registry
                .lock()
                .map_err(|e| JsValue::from_str(&format!("Registry lock poisoned: {}", e)))?;
            let Some(first) = guard.list_by_kind(&source_kind).into_iter().next() else {
                return Err(typed_error_jvalue(
                    ErrorCode::Unsupported,
                    format!(
                        "Unsupported: no importer registered for kind '{}' ({:?})",
                        kind, source_kind
                    ),
                ));
            };
            let Some(impl_arc) = guard.get(&first.id) else {
                return Err(typed_error_jvalue(
                    ErrorCode::Unsupported,
                    format!(
                        "Unsupported: importer '{}' for kind '{}' has no real implementation attached",
                        first.id, kind
                    ),
                ));
            };
            (first.id, impl_arc)
        };
        (importer_id, impl_arc, registry)
    };

    // Typed importer permission: the principal is built from the real
    // importer's own id, never from the caller-supplied kind string.
    let principal = editor_model::Principal::importer(&importer_id)
        .map_err(|e| {
            typed_error_jvalue(
                ErrorCode::InvalidActor,
                format!("Invalid importer id '{}': {}", importer_id, e),
            )
        })?;
    check_importer_permission(&principal, &importer_registry).map_err(|e| {
        typed_error_jvalue(
            ErrorCode::PermissionDenied,
            format!("Permission denied for importer '{}': {}", importer_id, e),
        )
    })?;

    let importer_version = importer.descriptor().supported_versions.min;
    let built = build_import_change_set(
        &*importer,
        source_uri,
        &bytes,
        SysClock::new().now().into_u64(),
    )
    .map_err(|e| {
        if e.is_unsupported_kind()
            || e.is_unsupported_version()
            || matches!(e, ImporterError::NoImporterForKind(_))
        {
            typed_error_jvalue(
                ErrorCode::Unsupported,
                format!("Unsupported: importer '{}' for kind '{}': {}", importer_id, kind, e),
            )
        } else {
            typed_error_jvalue(ErrorCode::InvalidInput, format!("Import error: {}", e))
        }
    })?;

    // Persist provenance before queueing, so a later reimport can diff
    // against this import. A sidecar write failure rejects the import and
    // queues nothing.
    let store = with_project_store()
        .ok_or_else(|| JsValue::from_str("Project store not initialized"))?;
    let sidecar = editor_model::external_source::ExternalSource {
        kind: source_kind.clone(),
        source_uri: source_uri.to_string(),
        fingerprint: editor_application::reimport::compute_fingerprint(&bytes),
        importer_id: importer_id.clone(),
        importer_version,
        last_import_time: SysClock::new().now(),
        mappings: built.parse_output.mappings.clone(),
        ownership_rules: built.parse_output.ownership_rules.clone(),
        schema_version: 1,
        conflict_policy: None,
    };
    editor_application::reimport::save_sidecar(store.as_ref(), target_resource_ref, &sidecar)
        .map_err(|e| {
            typed_error_jvalue(
                ErrorCode::StoreError,
                format!("Failed to write import provenance sidecar: {}", e),
            )
        })?;

    let change_id = built.change_set.id.clone();
    let op_count = built.change_set.ops.len();
    let resource_draft_count = built.parse_output.resource_drafts.len();
    with_pending_change_sets_mut(|map| {
        map.insert(change_id.clone(), built.change_set);
    })?;

    // Compute sidecar path
    let sidecar_path = format!("{}.meta.json", target_resource_ref);

    let response = serde_json::json!({
        "change_set_id": change_id,
        "sidecar_path": sidecar_path,
        "importer_id": importer_id,
        "kind": kind,
        "op_count": op_count,
        "resource_draft_count": resource_draft_count,
        "parse_output": built.parse_output,
    });

    serde_json::to_string(&response)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

/// Re-import an external source file and return the diff result.
///
/// Accepts `source_uri` (path to the source file).
///
/// A changed source is re-parsed by the importer recorded in its sidecar;
/// the importer's real ops are queued in the ChangeWorkbench (`status:
/// "queued"`, with `op_count`) and the new sidecar is stashed, to be
/// persisted only when the queued ChangeSet is fully approved (the real
/// commit). There is no "auto-applied" status: nothing is applied or
/// persisted by this call. An importer with no real implementation, or one
/// that produces no resources/ops, rejects explicitly with `Unsupported:`.
#[wasm_bindgen]
pub fn reimport_external_source_wasm(source_uri: &str) -> Result<String, JsValue> {
    use editor_application::reimport::{ReimportError, ReimportResult, reimport as do_reimport};

    let store =
        with_project_store().ok_or_else(|| JsValue::from_str("Project store not initialized"))?;

    let importer_registry = with_importer_registry()
        .ok_or_else(|| JsValue::from_str("Importer registry not initialized"))?;

    let sidecars = pending_reimport_sidecars()?;
    let mut sidecars_guard = sidecars
        .lock()
        .map_err(|e| JsValue::from_str(&format!("Reimport sidecar lock poisoned: {}", e)))?;

    let result = with_pending_change_sets_mut(|pending_change_sets| {
        do_reimport(
            source_uri,
            store.as_ref(),
            &importer_registry,
            pending_change_sets,
            &mut sidecars_guard,
            || SysClock::new().now(),
        )
    })
    .map_err(|e| e)?;
    drop(sidecars_guard);

    let response = match result {
        Ok(ReimportResult::NoOp) => serde_json::json!({
            "status": "no-op",
            "source_uri": source_uri,
        }),
        Ok(ReimportResult::QueuedForReview {
            change_set_id,
            diff,
        }) => {
            let op_count =
                with_pending_change_sets(|map| map.get(&change_set_id).map(|cs| cs.ops.len()))
                    .ok()
                    .flatten()
                    .unwrap_or(0);
            serde_json::json!({
                "status": "queued",
                "source_uri": source_uri,
                "change_set_id": change_set_id,
                "op_count": op_count,
                "diff": {
                    "added": diff.added.len(),
                    "removed": diff.removed.len(),
                    "modified_source": diff.modified_source.len(),
                    "modified_editor": diff.modified_editor.len(),
                    "ownership_conflicts": diff.ownership_conflicts.len(),
                }
            })
        }
        Err(ReimportError::Unsupported(message)) => {
            return Err(typed_error_jvalue(ErrorCode::Unsupported, format!("Unsupported: {}", message)));
        }
        Err(e) => {
            return Err(typed_error_jvalue(
                ErrorCode::InvalidInput,
                format!("Reimport failed: {}", e),
            ));
        }
    };

    serde_json::to_string(&response)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

/// Get the external source provenance record for a given resource path.
///
/// Accepts `resource_ref` (the logical path of the imported resource).
///
/// Returns the `ExternalSource` JSON from the sidecar `.meta.json` file,
/// or `null` if no sidecar exists.
#[wasm_bindgen]
pub fn get_external_source_wasm(resource_ref: &str) -> Result<String, JsValue> {
    use editor_model::ports::ProjectStore;

    let sidecar_path = format!("{}.meta.json", resource_ref);
    let store =
        with_project_store().ok_or_else(|| JsValue::from_str("Project store not initialized"))?;

    match store.read(&sidecar_path) {
        Ok(bytes) => {
            let text = String::from_utf8(bytes)
                .map_err(|e| JsValue::from_str(&format!("UTF-8 error: {}", e)))?;
            Ok(text)
        }
        Err(editor_model::ports::StoreError::NotFound(_)) => Ok("null".to_string()),
        Err(e) => Err(JsValue::from_str(&format!("Store error: {}", e))),
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Init
// ─────────────────────────────────────────────────────────────────────────────

/// Initialize the project store and the global `EditorSession`.
///
/// MUST be called before any editor operations. Creates an `OpfsProjectStore`,
/// hydrates it, then creates the `EditorSession` that owns the pending
/// ChangeSets map and other PR2a sub-state.
///
/// First-wins idempotent: if the `AppContainer` is already published, this
/// returns `Ok(())` immediately without re-hydrating or rebuilding anything,
/// so pending ChangeSets and in-flight state survive HMR/dev-server reloads
/// and accidental double init. The whole container (store + session +
/// composed importers) is built locally first and published exactly once;
/// on any construction failure nothing is published and a retry starts clean.
#[wasm_bindgen]
pub async fn init_project_store() -> Result<(), JsValue> {
    // (1) First-wins early return: a published container is never rebuilt.
    if APP_CONTAINER.get().is_some() {
        return Ok(());
    }

    // (2) Build everything locally. `hydrate().await` below is the only
    // await between the check above and publication: concurrent init calls
    // can both pass the check and interleave at that await, but each builds
    // only disposable locals — the OnceLock set at publication is what
    // guarantees a single container (the loser returns Ok without
    // registering mirrors).
    let store = OpfsProjectStore::new();
    store
        .hydrate()
        .await
        .map_err(|e| JsValue::from_str(&format!("Failed to hydrate project store: {}", e)))?;
    let store_arc: Arc<OpfsProjectStore> = Arc::new(store);

    let session = Arc::new(Mutex::new(EditorSession::with_builtins(
        store_arc.clone() as Arc<dyn editor_model::ports::ProjectStore>,
        Arc::new(SysClock::new()) as Arc<dyn Clock>,
    )));

    // TASK-377: restore pending proposals persisted in the OPFS store
    // by a previous page load (same profile) — still local, before
    // publication, so the Workbench badge is truthful from first poll.
    {
        let mut guard = session
            .lock()
            .map_err(|e| JsValue::from_str(&format!("Session lock poisoned: {}", e)))?;
        restore_pending_book(&store_arc, guard.pending_change_sets_mut());
    }

    // H1.3 + H1.4: compose the built-in importer implementations from
    // editor-bevy into the descriptor-only registry seeded by
    // `EditorSession::with_builtins` — still local, before publication.
    // This is the canonical composition step (ADR-0057) — only the WASM
    // target knows about the concrete Bevy-backed `Importer` impls.
    compose_builtin_importers(&session)?;

    // Extract the registry Arcs before publication so that no lock is taken
    // (and none can fail) after the container becomes visible.
    let (extension_registry, importer_registry, user_schemas) = {
        let guard = session
            .lock()
            .map_err(|e| JsValue::from_str(&format!("Session lock poisoned: {}", e)))?;
        (
            guard.extension_registry(),
            guard.importer_registry(),
            guard.user_schemas(),
        )
    };

    // (3) Single publication, then register the editor-model port mirrors
    // exactly once, from the published container.
    let container = AppContainer {
        session: session.clone(),
        extension_sessions: Arc::new(Mutex::new(extension_auth::ExtensionSessionStore::new())),
        opfs_store: store_arc.clone(),
        pending_reimport_sidecars: Arc::new(Mutex::new(BTreeMap::new())),
        playground: Arc::new(Mutex::new(
            editor_application::GraphicPlaygroundSession::with_store(Some(
                store_arc.clone()
                    as Arc<dyn editor_model::ports::ProjectStore>,
            )),
        )),
    };
    if APP_CONTAINER.set(container).is_err() {
        // Defensive first-wins: unreachable on the JS single thread (no
        // await between the check and here), but if a container was
        // somehow published first, keep it and publish nothing else.
        return Ok(());
    }
    let container = APP_CONTAINER
        .get()
        .expect("AppContainer was just published by this call");

    // TASK-278: the WASM composition root. Every cross-crate port is
    // wired into one explicit `CompositionRoot` and installed into the
    // single border container exactly once, beside the `AppContainer`
    // publication above. Bevy systems (free functions scheduled by the
    // app) read the installed root through the legacy port shims; this
    // crate's own gates take the `Arc`s from the root explicitly. The
    // ChangeSet service receives the session registries by constructor
    // (`new_with_registries`) so its permission gates never consult
    // ambient state either.
    let change_set_service: Arc<dyn editor_model::ports::ChangeSetServicePort> = Arc::new(
        editor_application::ChangeSetService::new_with_registries(
            Arc::clone(&extension_registry),
            Arc::clone(&importer_registry),
        ),
    );
    let root = editor_model::ports::CompositionRoot::new()
        .with_project_store(container.opfs_store.clone())
        .with_editor_session(session_port_arc(&container.session))
        .with_rig_service(std::sync::Arc::new(
            editor_application::RigService::new(editor_model::Principal::User),
        ))
        .with_selection_service(std::sync::Arc::new(
            editor_application::SelectionService::new(),
        ))
        .with_change_set_service(change_set_service)
        .with_extension_registry(extension_registry)
        .with_importer_registry(importer_registry)
        .with_user_schema_registry(user_schemas);
    editor_model::ports::install_composition_root(root);

    Ok(())
}

/// Re-hydrate the in-memory project-store mirror from current OPFS state.
///
/// Test-only bridge: when a test writes raw OPFS via `window.opfs_save_file`
/// (bypassing the engine's `js_save_file` mirror write), the engine's
/// `load_project`/`js_exists`/`js_load_file` calls — which read from the
/// mirror — see stale or empty data. Calling `rehydrate_project_store`
/// after such a write re-reads OPFS into the mirror, restoring engine
/// visibility of the freshly-written files.
///
/// Idempotent: safe to call multiple times in succession. Each call lists
/// all paths under the OPFS root, classifies orphans, and overwrites mirror
/// entries from current bytes.
///
/// Returns an error string if `init_project_store` was not called first
/// or if the underlying hydrate step fails (e.g., OPFS unavailable).
#[wasm_bindgen]
pub async fn rehydrate_project_store() -> Result<(), JsValue> {
    let store = APP_CONTAINER
        .get()
        .map(|container| container.opfs_store.clone())
        .ok_or_else(|| {
            JsValue::from_str("Project store not initialized; call init_project_store first")
        })?;
    store
        .hydrate()
        .await
        .map_err(|e| JsValue::from_str(&format!("Failed to rehydrate project store: {}", e)))?;
    Ok(())
}

/// Compose the built-in `Importer` implementations from `editor_bevy`
/// into the session's `ImporterRegistry`.
///
/// The registry is seeded with descriptors only (see
/// `ImporterRegistry::with_builtins`). This step instantiates the
/// concrete `AsepriteImporter`, `LdtkImporter` and `TiledImporter`
/// implementations from `editor_bevy::importer::*` and threads them
/// into the registry via `ImporterRegistryPort::register`.
fn compose_builtin_importers(session: &Arc<Mutex<EditorSession>>) -> Result<(), JsValue> {
    use editor_bevy::importer::{AsepriteImporter, LdtkImporter, TiledImporter};
    use editor_model::importer::Importer;
    use editor_model::ports::ImporterRegistryPort;

    let guard = session
        .lock()
        .map_err(|e| JsValue::from_str(&format!("Session lock poisoned: {}", e)))?;
    let registry_arc = guard.importer_registry();
    let mut registry = registry_arc
        .lock()
        .map_err(|e| JsValue::from_str(&format!("Registry lock poisoned: {}", e)))?;

    // The descriptors (builtin.aseprite / builtin.ldtk / builtin.tiled) are
    // already pre-registered by `EditorSession::with_builtins` →
    // `ImporterRegistry::with_builtins`. The WASM composition root's job
    // is to attach the concrete Bevy-backed `Importer` impls so the
    // registry is fully wired. Without this guard the descriptor step
    // hits `DuplicateId` and `init_project_store` fails.
    let attach_aseprite = AsepriteImporter::new();
    let attach_aseprite_arc = Arc::new(attach_aseprite) as Arc<dyn Importer>;
    if registry.is_registered("builtin.aseprite") {
        registry
            .attach_importer_for_id("builtin.aseprite", attach_aseprite_arc)
            .map_err(|e| JsValue::from_str(&format!("builtin.aseprite attach failed: {}", e)))?;
    } else {
        let desc = attach_aseprite_arc.descriptor();
        registry
            .register(desc, attach_aseprite_arc)
            .map_err(|e| JsValue::from_str(&format!("builtin.aseprite register failed: {}", e)))?;
    }

    let attach_ldtk = LdtkImporter::new();
    let attach_ldtk_arc = Arc::new(attach_ldtk) as Arc<dyn Importer>;
    if registry.is_registered("builtin.ldtk") {
        registry
            .attach_importer_for_id("builtin.ldtk", attach_ldtk_arc)
            .map_err(|e| JsValue::from_str(&format!("builtin.ldtk attach failed: {}", e)))?;
    } else {
        let desc = attach_ldtk_arc.descriptor();
        registry
            .register(desc, attach_ldtk_arc)
            .map_err(|e| JsValue::from_str(&format!("builtin.ldtk register failed: {}", e)))?;
    }

    let attach_tiled = TiledImporter::new();
    let attach_tiled_arc = Arc::new(attach_tiled) as Arc<dyn Importer>;
    if registry.is_registered("builtin.tiled") {
        registry
            .attach_importer_for_id("builtin.tiled", attach_tiled_arc)
            .map_err(|e| JsValue::from_str(&format!("builtin.tiled attach failed: {}", e)))?;
    } else {
        let desc = attach_tiled_arc.descriptor();
        registry
            .register(desc, attach_tiled_arc)
            .map_err(|e| JsValue::from_str(&format!("builtin.tiled register failed: {}", e)))?;
    }

    Ok(())
}

#[cfg(target_arch = "wasm32")]
fn session_port_arc(
    session: &Arc<Mutex<EditorSession>>,
) -> Arc<Mutex<dyn editor_model::EditorSessionPort>> {
    session.clone()
}

// ─────────────────────────────────────────────────────────────────────────────
// Helpers
// ─────────────────────────────────────────────────────────────────────────────

/// Decode a base64 string, mapping errors to JsValue.
fn base64_decode(input: &str) -> Result<Vec<u8>, JsValue> {
    // Use the `base64` crate (already a dependency of the workspace).
    base64_decode_impl(input)
        .map_err(|e| typed_error_jvalue(ErrorCode::InvalidInput, format!("Base64 decode failed: {}", e)))
}

fn base64_decode_impl(input: &str) -> Result<Vec<u8>, base64::DecodeError> {
    // The standard base64 engine accepts both standard and URL-safe alphabets.
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(input)
}
