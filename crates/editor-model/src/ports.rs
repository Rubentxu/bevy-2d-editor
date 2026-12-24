//! ProjectStore + EditorSession ports — the cross-crate abstractions for the editor.
//!
//! `editor_application` provides the concrete implementations
//! (`OpfsProjectStore` + `EditorSession` for WASM, `InMemoryProjectStore` for tests).
//!
//! ## Architecture
//!
//! `PROJECT_STORE` and `EDITOR_SESSION` live here (not in `editor_core`) to break
//! the circular dependency: both `editor_application` and `editor_core` can access
//! them via `editor_model::ports` without depending on each other.

use crate::importer::{
    ImporterDescriptor, ImporterError, ImporterHandle, ImporterInput, ParseOutput,
};
use crate::session_port::EditorSessionPort;
use serde::{Deserialize, Serialize};
use std::pin::Pin;
use std::sync::{Arc, Mutex};

/// A single entry in the project store (file + metadata).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreEntry {
    /// The file path.
    pub path: String,
    /// File size in bytes.
    pub size: u64,
    /// Last modified timestamp in milliseconds since epoch.
    pub modified_ms: u64,
}

/// Errors that can occur when operating on the project store.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Entry not found.
    #[error("entry not found: {0}")]
    NotFound(String),
    /// IO error.
    #[error("io error: {0}")]
    Io(String),
    /// Atomic write failed and was rolled back.
    ///
    /// Returned when an `atomic: true` write cannot complete the
    /// shadow→commit sequence. The original file contents are preserved;
    /// any `<path>.tmp` shadow file has been (or will be) cleaned up on
    /// the next hydrate. The inner `String` carries the bridge-level
    /// reason (e.g. quota exceeded, permission denied).
    #[error("atomic write failed and was rolled back: {0}")]
    AtomicRollback(String),
    /// A lock was poisoned by a panicked thread.
    #[error("lock poisoned")]
    LockPoisoned,
}

/// ProjectStore — the file-system abstraction for the editor application.
///
/// In v1 this is SYNCHRONOUS per ADR-0048. Async migration deferred to v0.88.
pub trait ProjectStore: Send + Sync {
    /// List all entries under the given prefix.
    fn list(&self, prefix: &str) -> Result<Vec<StoreEntry>, StoreError>;

    /// Read the full contents of a file.
    fn read(&self, path: &str) -> Result<Vec<u8>, StoreError>;

    /// Write contents to a file.
    ///
    /// # Atomic semantics
    ///
    /// If `atomic` is true, the write MUST be all-or-nothing at the file
    /// level: the target file ends up with either the previous contents
    /// (rolled back) or the new contents (committed), never a partial mix.
    ///
    /// ## Implementation pattern (v1)
    ///
    /// OPFS main-thread exposes neither `rename` nor `fsync`, so atomicity
    /// is realised via a **shadow-file + commit-on-close** dance:
    ///
    /// 1. Write `bytes` to `<path>.tmp` via `createWritable() + close()`.
    /// 2. Write `bytes` to `<path>` via `createWritable() + close()` —
    ///    the OPFS `close()` is the commit point and is atomic per the
    ///    W3C File System spec.
    /// 3. Delete `<path>.tmp`.
    ///
    /// On failure between steps 1 and 2, the bridge returns
    /// [`StoreError::AtomicRollback`] and cleans up `<path>.tmp`; the
    /// original `<path>` contents are untouched (rollback natural to OPFS,
    /// since the final close never happened).
    ///
    /// On hydrate (startup), any orphan `<path>.tmp` files left by a crash
    /// mid-step-1 are deleted before the in-memory mirror is populated.
    ///
    /// ## Scope of atomicity
    ///
    /// Atomicity is **per file**, not multi-file. A flush that contains
    /// multiple atomic writes can still leave the project in a mixed state
    /// if the process crashes between bridge calls. This is a documented
    /// v1 limitation; multi-file atomicity requires a write-ahead log and
    /// is tracked as a post-v1 hardening item.
    ///
    /// # Non-atomic writes (`atomic = false`)
    ///
    /// Best-effort overwrite, no rollback. Used for transient caches,
    /// derived state, or any case where partial corruption is acceptable.
    fn write(&self, path: &str, bytes: &[u8], atomic: bool) -> Result<(), StoreError>;

    /// Delete a file.
    fn delete(&self, path: &str) -> Result<(), StoreError>;

    /// Check if a file exists.
    fn exists(&self, path: &str) -> Result<bool, StoreError>;

    /// Flush all pending operations (e.g., durable writes to OPFS).
    fn flush(&self) -> Pin<Box<dyn Future<Output = Result<(), StoreError>> + '_>>;
}

// ─────────────────────────────────────────────────────────────────────────────
// Project store registry
// ─────────────────────────────────────────────────────────────────────────────

thread_local! {
    /// The global project store — set once at WASM startup via [`register_project_store`].
    static PROJECT_STORE: std::cell::RefCell<Option<Arc<dyn ProjectStore>>> =
        const { std::cell::RefCell::new(None) };
}

/// Register the project store (call once at WASM startup).
///
/// Takes ownership of the Arc — the store stays alive as long as either
/// the caller keeps its Arc clone alive OR this registration is held.
/// The canonical use: caller passes its Arc clone, keeps that clone alive
/// for the session, and this registration holds the shared ownership.
pub fn register_project_store(store: Arc<dyn ProjectStore>) {
    PROJECT_STORE.with(|cell| {
        *cell.borrow_mut() = Some(store);
    });
}

/// Get a clone of the registered project store, or `None` if not yet registered.
pub fn with_project_store() -> Option<Arc<dyn ProjectStore>> {
    PROJECT_STORE
        .try_with(|cell| cell.borrow().clone())
        .ok()
        .flatten()
}

// ─────────────────────────────────────────────────────────────────────────────
// EditorSession registry (v0.90 PR1)
// ─────────────────────────────────────────────────────────────────────────────
//
// Same pattern as `PROJECT_STORE` above. `editor_application::wasm::init_project_store`
// registers the session once at WASM startup; `editor-core` (Bevy systems) can
// then read/write the session through the `EditorSessionPort` trait without
// importing `editor-application`. The registry holds `Arc<Mutex<dyn
// EditorSessionPort>>` (trait object) so the concrete session type stays in
// `editor-application`.

thread_local! {
    /// The global `EditorSession` — set once at WASM startup via
    /// [`register_editor_session`]. Same ownership semantics as `PROJECT_STORE`.
    static EDITOR_SESSION: std::cell::RefCell<Option<Arc<Mutex<dyn EditorSessionPort>>>> =
        const { std::cell::RefCell::new(None) };
}

/// Register the editor session (call once at WASM startup).
///
/// Takes ownership of the `Arc<Mutex<dyn EditorSessionPort>>`. The session stays
/// alive as long as either the caller keeps its `Arc` clone alive OR this
/// registration is held.
pub fn register_editor_session(session: Arc<Mutex<dyn EditorSessionPort>>) {
    EDITOR_SESSION.with(|cell| {
        *cell.borrow_mut() = Some(session);
    });
}

/// Run a closure with mutable access to the global `EditorSession`.
///
/// Returns `None` if the session is not yet initialized (callers should treat
/// this as a no-op and continue). The closure's return value is passed through.
///
/// Locks are released as soon as the closure returns. Callers MUST drop any
/// reference returned by the closure before calling another function that takes
/// the session lock.
pub fn with_session_mut<R, F: FnOnce(&mut dyn EditorSessionPort) -> R>(f: F) -> Option<R> {
    EDITOR_SESSION
        .try_with(|cell| {
            cell.borrow().as_ref().and_then(|arc| {
                // Use try_lock to avoid recursive-mutex panic when Bevy
                // systems hold the session lock during a JS-driven
                // async call (load_project etc.). On contention we
                // yield (spin) briefly to give Bevy a chance to release
                // before bailing. Spinning is safe because wasm is
                // single-threaded — no other thread can grab the lock
                // between our try_lock attempts.
                for _ in 0..10000 {
                    if let Some(mut g) = arc.try_lock().ok() {
                        return Some(f(&mut *g));
                    }
                    // hint the scheduler; in wasm this is essentially
                    // a no-op but keeps semantics correct on hosts.
                    std::hint::spin_loop();
                }
                None
            })
        })
        .ok()
        .flatten()
}

/// Read-only counterpart to [`with_session_mut`].
pub fn with_session<R, F: FnOnce(&dyn EditorSessionPort) -> R>(f: F) -> Option<R> {
    EDITOR_SESSION
        .try_with(|cell| {
            cell.borrow()
                .as_ref()
                .and_then(|arc| arc.lock().ok().map(|g| f(&*g)))
        })
        .ok()
        .flatten()
}

// ─────────────────────────────────────────────────────────────────────────────
// Rig service (TASK-236 — R03)
// ─────────────────────────────────────────────────────────────────────────────
//
// Same pattern as the registries above: the concrete service
// (`editor_application::RigService`) is registered once at WASM
// startup by the composition root; the `editor-bevy` rig bridge
// then drives the identical native/WASM implementation through
// this port without importing `editor-application` (H1.4).

use crate::document::SceneDocument;
use crate::rig_service::{RigOp, RigOutcome, RigServiceError};

/// Port trait for the shared semantic rigging service. The
/// concrete implementation lives in `editor-application`; this
/// trait is the seam the WASM bridge calls. Object-safe: the
/// registry holds `Arc<dyn RigServicePort>`.
pub trait RigServicePort: Send + Sync {
    /// Compute one rig mutation against `doc` without mutating
    /// it: revision guard first ([`RigServiceError::RevisionConflict`]
    /// leaves everything untouched), then the pure model edit on
    /// a clone, validated, returned as an undoable outcome.
    ///
    /// `expected_revision`: `None` = unguarded; `Some("")` =
    /// expect no rig state; `Some(rev)` = expect exactly `rev`
    /// (see `rig_service::current_rig_revision`). Callers thread
    /// the revision *they observed* (TASK-260) — transports must
    /// not re-derive it from `doc` at apply time.
    fn apply_rig_op(
        &self,
        doc: &SceneDocument,
        authorship: &str,
        expected_revision: Option<&str>,
        op: &RigOp,
    ) -> Result<RigOutcome, RigServiceError>;
}

thread_local! {
    /// The global rig service — set once at WASM startup via
    /// [`register_rig_service`]. Same ownership semantics as
    /// `PROJECT_STORE`.
    static RIG_SERVICE: std::cell::RefCell<Option<Arc<dyn RigServicePort>>> =
        const { std::cell::RefCell::new(None) };
}

/// Register the rig service (call once at WASM startup, beside
/// [`register_editor_session`]).
pub fn register_rig_service(service: Arc<dyn RigServicePort>) {
    RIG_SERVICE.with(|cell| {
        *cell.borrow_mut() = Some(service);
    });
}

/// Get a clone of the registered rig service, or `None` if not
/// yet registered.
pub fn with_rig_service() -> Option<Arc<dyn RigServicePort>> {
    RIG_SERVICE
        .try_with(|cell| cell.borrow().clone())
        .ok()
        .flatten()
}

// ─────────────────────────────────────────────────────────────────────────────
// Selection service (TASK-247 — semantic intent/selection)
// ─────────────────────────────────────────────────────────────────────────────
//
// Same seam as the rig service above: the concrete service
// (`editor_application::SelectionService`) is registered once at
// startup; the WASM/GUI bridge then resolves selections through
// this port — the identical pure resolution the native SDK/CLI
// service runs — without importing `editor-application` (H1.4).
// Annotations created through the port live in the service's own
// ephemeral book; the port has no method that writes a document.

use crate::scene_asset_catalog::SceneAssetCatalog;
use crate::semantic_selection::{
    Annotation, NewAnnotation, ResolutionContext, ResolvedRef, Selection, SelectionError,
    SemanticIntent,
};

/// Port trait for semantic intent/selection resolution. The
/// concrete implementation lives in `editor-application`; this
/// trait is the seam the GUI bridge calls. Object-safe: the
/// registry holds `Arc<dyn SelectionServicePort>`.
pub trait SelectionServicePort: Send + Sync {
    /// Resolve a selection against `doc` (all-or-nothing).
    /// A ref whose observed revision no longer matches fails
    /// with [`SelectionError::RevisionConflict`]; nothing is
    /// mutated either way.
    fn resolve_selection(
        &self,
        doc: &SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        selection: &Selection,
    ) -> Result<Vec<ResolvedRef>, SelectionError>;

    /// Resolve an intention's selection (goal validated first).
    fn resolve_intent(
        &self,
        doc: &SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        intent: &SemanticIntent,
    ) -> Result<Vec<ResolvedRef>, SelectionError>;

    /// Create an annotation over an existing selection: the
    /// snapshot must resolve at creation time (a stale snapshot
    /// stores nothing), then the annotation is kept in the
    /// service's ephemeral book. Never writes the document or
    /// the project store.
    fn annotate(
        &self,
        doc: &SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        new_annotation: &NewAnnotation,
    ) -> Result<Annotation, SelectionError>;
}

thread_local! {
    /// The global selection service — set once at startup via
    /// [`register_selection_service`]. Same ownership semantics
    /// as `RIG_SERVICE`.
    static SELECTION_SERVICE: std::cell::RefCell<Option<Arc<dyn SelectionServicePort>>> =
        const { std::cell::RefCell::new(None) };
}

/// Register the selection service (call once at startup, beside
/// [`register_rig_service`]).
pub fn register_selection_service(service: Arc<dyn SelectionServicePort>) {
    SELECTION_SERVICE.with(|cell| {
        *cell.borrow_mut() = Some(service);
    });
}

/// Get a clone of the registered selection service, or `None`
/// if not yet registered.
pub fn with_selection_service() -> Option<Arc<dyn SelectionServicePort>> {
    SELECTION_SERVICE
        .try_with(|cell| cell.borrow().clone())
        .ok()
        .flatten()
}

/// Convenience constructor for a [`ResolutionContext`] from an
/// optional catalog (keeps port implementations one-liners).
pub fn resolution_context(catalog: Option<&SceneAssetCatalog>) -> ResolutionContext<'_> {
    ResolutionContext { catalog }
}

// ─────────────────────────────────────────────────────────────────────────────
// Transactional ChangeSet service (TASK-248 — proposals & preview)
// ─────────────────────────────────────────────────────────────────────────────
//
// Same seam as the selection service above: the concrete implementation
// (`editor_application::ChangeSetService`) owns the permission gates
// (plugin/importer registry checks live in the application layer) and
// delegates the pure proposal contract to
// [`crate::pending_change_set`]. The GUI/WASM bridge previews and
// validates through this port with the Bevy processor as the
// `ApplyCommandFn`, so GUI and SDK run the identical CAS + atomic-apply
// code — no second apply path. The port is stateless over the explicit
// proposal passed in: the GUI's pending book stays the session's
// `pending_change_sets` map (ADR-0039), the native service's own book is
// an embedder convenience layered on the same core functions.

use crate::operation_log::ApplyCommandFn;
use crate::pending_change_set::{
    AppliedChangeSet, ChangeSetHistoryReceipt, ChangeSetPreview, PendingChangeSet,
    PendingChangeSetSummary, ProposalError,
};

/// Port trait for transactional ChangeSet proposals (TASK-248). The
/// concrete implementation lives in `editor-application`; this trait is
/// the seam the GUI bridge calls. Object-safe.
pub trait ChangeSetServicePort: Send + Sync {
    /// Validate a proposal against `doc` (shape, stored base-revision
    /// CAS, selection resolution, typed ops) and return its summary.
    /// Pure: nothing is mutated or stored by the port itself.
    fn propose(
        &self,
        doc: &SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        cs: &PendingChangeSet,
    ) -> Result<PendingChangeSetSummary, ProposalError>;

    /// Preview a proposal on a clone of `doc` (discardable; the original
    /// is never touched), returning the diff and preview revision.
    fn preview_change_set(
        &self,
        doc: &SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        cs: &PendingChangeSet,
        apply: &dyn ApplyCommandFn,
    ) -> Result<ChangeSetPreview, ProposalError>;

    /// Apply a proposal atomically to `doc` (permission gates included):
    /// on any failure — conflict, permission, malformed or failing op —
    /// `doc` is left untouched and nothing is recorded; on success the
    /// applied ops/inverses and diff ride the receipt and the proposal
    /// is recorded in the service's `OperationLog` (TASK-263: the same
    /// recording core the session service and the store-backed apply
    /// use, so no surface loses an applied proposal's history).
    fn apply_change_set(
        &self,
        doc: &mut SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        cs: &PendingChangeSet,
        apply: &dyn ApplyCommandFn,
    ) -> Result<AppliedChangeSet, ProposalError>;

    /// Undo the last applied proposal as one semantic unit (TASK-264):
    /// every op recorded under the topmost `change_id` reverts in a
    /// single call (entries without a proposal id undo singly). The
    /// group is trialled on clones first — on any failure (a diverging
    /// document, a failing inverse) the error is typed and neither
    /// `doc` nor the recorded history is touched, so foreign edits
    /// and later history survive a refused undo. The receipt exposes
    /// the unit (`change_id`, `op_count`).
    fn undo_change_set(
        &self,
        doc: &mut SceneDocument,
        apply: &dyn ApplyCommandFn,
    ) -> Result<ChangeSetHistoryReceipt, ProposalError>;

    /// Redo the last undone proposal as one semantic unit (TASK-264),
    /// with the same trial-first, all-or-nothing guarantees as
    /// [`Self::undo_change_set`].
    fn redo_change_set(
        &self,
        doc: &mut SceneDocument,
        apply: &dyn ApplyCommandFn,
    ) -> Result<ChangeSetHistoryReceipt, ProposalError>;
}

thread_local! {
    /// The global transactional ChangeSet service — set once at startup
    /// via [`register_change_set_service`]. Same ownership semantics as
    /// `SELECTION_SERVICE`.
    static CHANGE_SET_SERVICE: std::cell::RefCell<Option<Arc<dyn ChangeSetServicePort>>> =
        const { std::cell::RefCell::new(None) };
}

/// Register the transactional ChangeSet service (call once at startup,
/// beside [`register_selection_service`]).
pub fn register_change_set_service(service: Arc<dyn ChangeSetServicePort>) {
    CHANGE_SET_SERVICE.with(|cell| {
        *cell.borrow_mut() = Some(service);
    });
}

/// Get a clone of the registered ChangeSet service, or `None` if not yet
/// registered.
pub fn with_change_set_service() -> Option<Arc<dyn ChangeSetServicePort>> {
    CHANGE_SET_SERVICE
        .try_with(|cell| cell.borrow().clone())
        .ok()
        .flatten()
}

// ─────────────────────────────────────────────────────────────────────────────
// Extension registry (v0.92 — ADR-0040)
// ─────────────────────────────────────────────────────────────────────────────
//
// Mirrors the `PROJECT_STORE` / `EDITOR_SESSION` pattern exactly. The concrete
// `ExtensionRegistry` lives in `editor_application::extension`; this port trait
// and thread_local allow `editor_core` (Bevy systems) to check extension
// permissions without importing `editor_application`.

use crate::extension::{ExtensionError, ExtensionHandle, ExtensionManifest, ExtensionSummary};

/// Port trait for the extension registry.
///
/// Object-safe (`dyn ExtensionRegistryPort` is valid) so it can be held behind
/// an `Arc<Mutex<dyn ExtensionRegistryPort>>` on `EditorSession`.
pub trait ExtensionRegistryPort: Send + Sync {
    /// Register an extension manifest.
    ///
    /// Returns `Ok(handle)` on success. Returns `Err(ExtensionError::DuplicateId)`
    /// if the ID is already registered.
    fn register(&mut self, manifest: ExtensionManifest) -> Result<ExtensionHandle, ExtensionError>;

    /// Unregister an extension by ID.
    ///
    /// Returns `Ok(())` on success. Returns `Err(ExtensionError::NotFound)` if
    /// the ID is not registered.
    fn unregister(&mut self, id: &str) -> Result<(), ExtensionError>;

    /// List all registered extensions as lightweight summaries.
    fn list(&self) -> Vec<ExtensionSummary>;

    /// Get a registered extension's full manifest by ID.
    fn get(&self, id: &str) -> Option<ExtensionManifest>;
}

thread_local! {
    /// The global extension registry — set at WASM startup via
    /// [`register_extension_registry`]. Same ownership semantics as `PROJECT_STORE`.
    static EXTENSION_REGISTRY: std::cell::RefCell<Option<Arc<Mutex<dyn ExtensionRegistryPort>>>> =
        const { std::cell::RefCell::new(None) };
}

/// Register the extension registry (call once at WASM startup).
///
/// Takes ownership of the `Arc<Mutex<dyn ExtensionRegistryPort>>`. The registry
/// stays alive as long as either the caller keeps its `Arc` clone alive OR this
/// registration is held.
pub fn register_extension_registry(registry: Arc<Mutex<dyn ExtensionRegistryPort>>) {
    EXTENSION_REGISTRY.with(|cell| {
        *cell.borrow_mut() = Some(registry);
    });
}

/// Get a clone of the registered extension registry, or `None` if not yet registered.
pub fn with_extension_registry() -> Option<Arc<Mutex<dyn ExtensionRegistryPort>>> {
    EXTENSION_REGISTRY
        .try_with(|cell| cell.borrow().clone())
        .ok()
        .flatten()
}

// ─────────────────────────────────────────────────────────────────────────────
// Importer registry (v0.93 — ADR-0040 step 3 + ADR-0041)
// ─────────────────────────────────────────────────────────────────────────────
//
// Same pattern as `EXTENSION_REGISTRY`. The concrete `ImporterRegistry` lives in
// `editor_application::importer_registry`; this port trait and thread_local allow
// `editor_core` (Bevy systems doing import) and `editor-application` WASM exports
// to interact with the registry without a circular dependency.

use crate::external_source::ExternalSourceKind;

/// Port trait for the importer registry.
///
/// Object-safe (`dyn ImporterRegistryPort` is valid) so it can be held behind
/// an `Arc<Mutex<dyn ImporterRegistryPort>>` on `EditorSession`.
pub trait ImporterRegistryPort: Send + Sync {
    /// Register an importer with its descriptor and concrete implementation.
    ///
    /// Returns `Ok(handle)` on success. Returns `Err(ImporterError::DuplicateId)`
    /// if the ID is already registered.
    fn register(
        &mut self,
        descriptor: ImporterDescriptor,
        importer: std::sync::Arc<dyn crate::importer::Importer>,
    ) -> Result<ImporterHandle, ImporterError>;

    /// Unregister an importer by ID.
    ///
    /// Returns `Ok(())` on success. Returns `Err(ImporterError::NotFound)` if
    /// the ID is not registered.
    fn unregister(&mut self, id: &str) -> Result<(), ImporterError>;

    /// List all registered importers whose kind matches `kind`.
    fn list_by_kind(&self, kind: &ExternalSourceKind) -> Vec<ImporterDescriptor>;

    /// Dispatch parsing to the first registered importer matching `kind`.
    ///
    /// Returns `Err(ImporterError::NoImporterForKind)` if no importer is registered
    /// for the given kind.
    fn dispatch(
        &self,
        kind: &ExternalSourceKind,
        source: ImporterInput<'_>,
    ) -> Result<ParseOutput, ImporterError>;

    /// Get a registered importer by its ID.
    fn get(&self, id: &str) -> Option<std::sync::Arc<dyn crate::importer::Importer>>;

    /// Check whether a given importer ID is registered (any version).
    ///
    /// Used by the transaction kernel's permission gate — it only needs to
    /// verify the importer is known, not that it has an active implementation.
    fn is_registered(&self, id: &str) -> bool;

    /// Attach an importer implementation to an already-registered descriptor.
    ///
    /// Used by the WASM composition root (`editor_wasm::compose_builtin_importers`)
    /// to thread Bevy-backed `Importer` impls into a registry that has
    /// already been seeded with descriptors only (by
    /// `ImporterRegistry::with_builtins` via `EditorSession::with_builtins`).
    /// Idempotent: overwrites any previous implementation under the same id.
    ///
    /// Returns `Err(ImporterError::NotFound)` if no descriptor is registered
    /// for `id`.
    fn attach_importer_for_id(
        &mut self,
        id: &str,
        importer: std::sync::Arc<dyn crate::importer::Importer>,
    ) -> Result<(), ImporterError>;
}

thread_local! {
    /// The global importer registry — set at WASM startup via
    /// [`register_importer_registry`]. Same ownership semantics as `PROJECT_STORE`.
    static IMPORTER_REGISTRY: std::cell::RefCell<Option<Arc<Mutex<dyn ImporterRegistryPort>>>> =
        const { std::cell::RefCell::new(None) };
}

/// Register the importer registry (call once at WASM startup).
///
/// Takes ownership of the `Arc<Mutex<dyn ImporterRegistryPort>>`. The registry
/// stays alive as long as either the caller keeps its `Arc` clone alive OR this
/// registration is held.
pub fn register_importer_registry(registry: Arc<Mutex<dyn ImporterRegistryPort>>) {
    IMPORTER_REGISTRY.with(|cell| {
        *cell.borrow_mut() = Some(registry);
    });
}

/// Get a clone of the registered importer registry, or `None` if not yet registered.
pub fn with_importer_registry() -> Option<Arc<Mutex<dyn ImporterRegistryPort>>> {
    IMPORTER_REGISTRY
        .try_with(|cell| cell.borrow().clone())
        .ok()
        .flatten()
}

// ─────────────────────────────────────────────────────────────────────────────
// Source files cache (H2.2 — collapsed via `EditorSessionPort`)
// ─────────────────────────────────────────────────────────────────────────────
//
// The source-file cache (`SourceFilesCache` in `editor_model::session`)
// already lives on `EditorSession.preview_state.source_files` and is
// exposed to Bevy systems through the `EditorSessionPort` trait's
// `source_files_mut()` method (defined in `editor_model::session_port`).
//
// Bevy systems read/write it via:
//
// ```ignore
// editor_model::ports::with_session_mut(|sess| sess.source_files_mut().cache(...))
// ```
//
// No additional port cell is needed for source files — the
// `EditorSessionPort` already provides the canonical seam. The legacy
// `thread_local! SOURCE_FILE_REGISTRY` in the editor-bevy source_files module
// duplicated the cache and is removed by this H2.2 slice. See
// `docs/architecture/state-ownership-matrix.md` (H2.2 entry for
// `SOURCE_FILE_REGISTRY`).
//
// ─────────────────────────────────────────────────────────────────────────────
// UserSchemaRegistry (H2.2 — collapsed via port cell)
// ─────────────────────────────────────────────────────────────────────────────
//
// The H2.2 plan in `docs/architecture/state-ownership-matrix.md` calls for
// collapsing the `USER_SCHEMAS` `thread_local!` in the editor-bevy schema module
// into a port cell + `EditorSession.user_schemas` field, mirroring the
// `EXTENSION_REGISTRY` / `IMPORTER_REGISTRY` pattern.
//
// The value-type pre-requisite landed in this PR: `ComponentSchema`,
// `FieldType`, `Constraint`, `FieldDef`, `SourceLocation`, `SchemaError`,
// `SchemaKind` and `ApplyBackPolicy` now live canonically in
// `editor_model::schema`, with the production-proven shapes. The legacy
// `editor_model::schema` divergent set (Option-based `SourceLocation`,
// tag-based `FieldType`, `Range`/`Step`/`Pattern`/`Required` constraints,
// `location`/`description` fields on `FieldDef` and `ComponentSchema`)
// has been removed.
//
// The port trait definition follows.

use crate::schema::{ComponentSchema, SchemaError};

/// User-defined component schema registry — H2.2.
///
/// Concrete implementations live in `editor_application::registry::user_schemas`
/// (`UserSchemaRegistry`). The trait lives here so the editor-bevy adapter can
/// call into the registry through the port cell without importing
/// `editor_application` (per H1.4 dependency direction).
///
/// All mutation methods take `&mut self` (matching the
/// `ExtensionRegistryPort` / `ImporterRegistryPort` pattern) so the
/// concrete impl can use a plain `HashMap` and rely on the outer
/// `Arc<Mutex<dyn UserSchemaRegistryPort>>` wrapper for thread safety.
pub trait UserSchemaRegistryPort: Send + Sync {
    /// Register a user-defined schema. Built-in `editor.*` schemas are rejected.
    ///
    /// SceneComponent schemas require a `bound_scene_asset_ref` (Hito 4
    /// Order 7); missing bindings yield `SchemaError::MissingBoundSceneAsset`.
    fn register(&mut self, schema: ComponentSchema) -> Result<(), SchemaError>;

    /// Unregister a user-defined schema. Built-in `editor.*` schemas are rejected.
    ///
    /// Missing schemas are a no-op success.
    fn unregister(&mut self, type_id: &str) -> Result<(), SchemaError>;

    /// Returns true if the type_id is a built-in (starts with `editor.`).
    fn is_builtin(&self, type_id: &str) -> bool;

    /// Snapshot of all schemas (built-ins + user-defined) as owned values.
    ///
    /// Returned as `Vec<ComponentSchema>` (clones) so the caller is free
    /// of lifetime coupling to the registry and Bevy facades can use it
    /// without holding the registry mutex across the call.
    fn combined_view(&self) -> Vec<ComponentSchema>;

    /// Lookup by type_id.
    fn get(&self, type_id: &str) -> Option<ComponentSchema>;
}

thread_local! {
    /// The global user-schema registry — set at WASM startup via
    /// [`register_user_schema_registry`]. Same ownership semantics as
    /// `IMPORTER_REGISTRY` and `EXTENSION_REGISTRY`.
    static USER_SCHEMA_REGISTRY: std::cell::RefCell<
        Option<Arc<Mutex<dyn UserSchemaRegistryPort>>>,
    > = const { std::cell::RefCell::new(None) };
}

/// Register the user-schema registry (call once at WASM startup).
///
/// Takes ownership of the `Arc<Mutex<dyn UserSchemaRegistryPort>>`. The
/// registry stays alive as long as either the caller keeps its `Arc`
/// clone alive OR this registration is held.
pub fn register_user_schema_registry(registry: Arc<Mutex<dyn UserSchemaRegistryPort>>) {
    USER_SCHEMA_REGISTRY.with(|cell| {
        *cell.borrow_mut() = Some(registry);
    });
}

/// Get a clone of the registered user-schema registry, or `None` if not yet registered.
pub fn with_user_schema_registry() -> Option<Arc<Mutex<dyn UserSchemaRegistryPort>>> {
    USER_SCHEMA_REGISTRY
        .try_with(|cell| cell.borrow().clone())
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::causality::CausalityEdge;
    use crate::ids::StableId;
    use crate::logic_activation::LogicActivationEvent;
    use crate::rebuild_cause::RebuildCause;
    use crate::runtime::{ActuatorBus, HotReloadRequest, LinearBus, PlayModeRequest};
    use crate::runtime_delta::RuntimeDelta;
    use crate::session::{
        AssetSessionState, ChangeSetSummary, LogicSessionState, PreviewInspectorState,
        SceneSessionState, SourceFilesCache, WorldSessionState,
    };
    use std::collections::{BTreeMap, VecDeque};

    /// Minimal `ProjectStore` fake distinguished by a marker path.
    struct FakeProjectStore {
        marker: &'static str,
    }

    impl ProjectStore for FakeProjectStore {
        fn list(&self, _prefix: &str) -> Result<Vec<StoreEntry>, StoreError> {
            Ok(vec![StoreEntry {
                path: self.marker.to_owned(),
                size: 0,
                modified_ms: 0,
            }])
        }

        fn read(&self, path: &str) -> Result<Vec<u8>, StoreError> {
            if path == self.marker {
                Ok(self.marker.as_bytes().to_vec())
            } else {
                Err(StoreError::NotFound(path.to_owned()))
            }
        }

        fn write(&self, _path: &str, _bytes: &[u8], _atomic: bool) -> Result<(), StoreError> {
            Ok(())
        }

        fn delete(&self, _path: &str) -> Result<(), StoreError> {
            Ok(())
        }

        fn exists(&self, path: &str) -> Result<bool, StoreError> {
            Ok(path == self.marker)
        }

        fn flush(&self) -> Pin<Box<dyn Future<Output = Result<(), StoreError>> + '_>> {
            Box::pin(async { Ok(()) })
        }
    }

    /// Minimal `EditorSessionPort` fake distinguished by
    /// `active_document_path()` returning its marker.
    #[derive(Default)]
    struct FakeSession {
        marker: String,
        scene_states: BTreeMap<String, SceneSessionState>,
        active_scene: crate::scene_focus::SceneFocus,
        active_asset: crate::asset_focus::AssetFocus,
        asset_states: BTreeMap<String, AssetSessionState>,
        logic_states: BTreeMap<String, LogicSessionState>,
        world_states: BTreeMap<String, WorldSessionState>,
        preview_inspector: PreviewInspectorState,
        source_files: SourceFilesCache,
        recent_change_sets: BTreeMap<String, Vec<ChangeSetSummary>>,
        logic_activation_ring: VecDeque<LogicActivationEvent>,
        tunable_baselines: BTreeMap<String, serde_json::Value>,
        last_rebuild_cause: Option<RebuildCause>,
        pending_causality_edges: BTreeMap<StableId, Vec<CausalityEdge>>,
        runtime_delta_buffer: VecDeque<RuntimeDelta>,
        runtime_command_bus: LinearBus,
        runtime_event_bus: LinearBus,
        runtime_actuator_outputs: ActuatorBus,
        runtime_hot_reload_requests: Vec<HotReloadRequest>,
        runtime_play_mode_request: Option<PlayModeRequest>,
    }

    impl FakeSession {
        fn new(marker: &str) -> Self {
            Self {
                marker: marker.to_owned(),
                ..Self::default()
            }
        }
    }

    impl EditorSessionPort for FakeSession {
        fn scene_state_mut(&mut self, path: &str) -> &mut SceneSessionState {
            self.scene_states.entry(path.to_owned()).or_default()
        }

        fn active_scene_mut(&mut self) -> &mut crate::scene_focus::SceneFocus {
            &mut self.active_scene
        }

        fn active_asset_mut(&mut self) -> &mut crate::asset_focus::AssetFocus {
            &mut self.active_asset
        }

        fn asset_state_mut(&mut self, path: &str) -> &mut AssetSessionState {
            self.asset_states.entry(path.to_owned()).or_default()
        }

        fn logic_state_mut(&mut self, path: &str) -> &mut LogicSessionState {
            self.logic_states.entry(path.to_owned()).or_default()
        }

        fn world_state_mut(&mut self, path: &str) -> &mut WorldSessionState {
            self.world_states.entry(path.to_owned()).or_default()
        }

        fn preview_inspector_mut(&mut self) -> &mut PreviewInspectorState {
            &mut self.preview_inspector
        }

        fn source_files_mut(&mut self) -> &mut SourceFilesCache {
            &mut self.source_files
        }

        fn recent_change_sets_for(&self, scene_path: &str) -> Vec<ChangeSetSummary> {
            self.recent_change_sets
                .get(scene_path)
                .cloned()
                .unwrap_or_default()
        }

        fn all_recent_change_sets(&self) -> Vec<ChangeSetSummary> {
            self.recent_change_sets
                .values()
                .flatten()
                .cloned()
                .collect()
        }

        fn active_document_path(&self) -> Option<&str> {
            Some(&self.marker)
        }

        fn push_recent_change_set(&mut self, scene_path: &str, summary: ChangeSetSummary) {
            self.recent_change_sets
                .entry(scene_path.to_owned())
                .or_default()
                .push(summary);
        }

        fn logic_activation_ring_mut(&mut self) -> &mut VecDeque<LogicActivationEvent> {
            &mut self.logic_activation_ring
        }

        fn tunable_baselines_mut(&mut self) -> &mut BTreeMap<String, serde_json::Value> {
            &mut self.tunable_baselines
        }

        fn last_rebuild_cause_mut(&mut self) -> &mut Option<RebuildCause> {
            &mut self.last_rebuild_cause
        }

        fn pending_causality_edges_mut(&mut self) -> &mut BTreeMap<StableId, Vec<CausalityEdge>> {
            &mut self.pending_causality_edges
        }

        fn runtime_delta_buffer_mut(&mut self) -> &mut VecDeque<RuntimeDelta> {
            &mut self.runtime_delta_buffer
        }

        fn runtime_command_bus_mut(&mut self) -> &mut LinearBus {
            &mut self.runtime_command_bus
        }

        fn runtime_event_bus_mut(&mut self) -> &mut LinearBus {
            &mut self.runtime_event_bus
        }

        fn runtime_actuator_outputs_mut(&mut self) -> &mut ActuatorBus {
            &mut self.runtime_actuator_outputs
        }

        fn runtime_hot_reload_requests_mut(&mut self) -> &mut Vec<HotReloadRequest> {
            &mut self.runtime_hot_reload_requests
        }

        fn runtime_play_mode_request_mut(&mut self) -> &mut Option<PlayModeRequest> {
            &mut self.runtime_play_mode_request
        }
    }

    /// Minimal `ImporterRegistryPort` fake: only `is_registered(marker)`
    /// answers true; every other operation is inert.
    struct FakeImporterRegistry {
        marker: &'static str,
    }

    impl ImporterRegistryPort for FakeImporterRegistry {
        fn register(
            &mut self,
            _descriptor: ImporterDescriptor,
            _importer: Arc<dyn crate::importer::Importer>,
        ) -> Result<ImporterHandle, ImporterError> {
            Err(ImporterError::DuplicateId(self.marker.to_owned()))
        }

        fn unregister(&mut self, id: &str) -> Result<(), ImporterError> {
            Err(ImporterError::NotFound(id.to_owned()))
        }

        fn list_by_kind(&self, _kind: &ExternalSourceKind) -> Vec<ImporterDescriptor> {
            Vec::new()
        }

        fn dispatch(
            &self,
            kind: &ExternalSourceKind,
            _source: ImporterInput<'_>,
        ) -> Result<ParseOutput, ImporterError> {
            Err(ImporterError::NoImporterForKind(format!("{kind:?}")))
        }

        fn get(&self, _id: &str) -> Option<Arc<dyn crate::importer::Importer>> {
            None
        }

        fn is_registered(&self, id: &str) -> bool {
            id == self.marker
        }

        fn attach_importer_for_id(
            &mut self,
            id: &str,
            _importer: Arc<dyn crate::importer::Importer>,
        ) -> Result<(), ImporterError> {
            Err(ImporterError::NotFound(id.to_owned()))
        }
    }

    fn active_document_marker() -> Option<String> {
        with_session(|session| session.active_document_path().map(str::to_owned)).flatten()
    }

    /// Characterization (TASK-11): the `thread_local` port cells in this
    /// module are last-write-wins. Re-registering a session, project
    /// store, or importer registry replaces the previous registration,
    /// so the port readers afterwards observe only the new value.
    #[test]
    fn reregistering_ports_overwrite_previous_registrations() {
        // --- Project store ---
        let store_a: Arc<dyn ProjectStore> = Arc::new(FakeProjectStore { marker: "store-a" });
        register_project_store(Arc::clone(&store_a));
        let seen_a = with_project_store().expect("store A must be registered");
        assert!(Arc::ptr_eq(&seen_a, &store_a));
        assert_eq!(seen_a.list("").expect("list A")[0].path, "store-a");

        let store_b: Arc<dyn ProjectStore> = Arc::new(FakeProjectStore { marker: "store-b" });
        register_project_store(Arc::clone(&store_b));
        let seen_b = with_project_store().expect("store B must be registered");
        assert!(Arc::ptr_eq(&seen_b, &store_b));
        assert!(!Arc::ptr_eq(&seen_b, &store_a));
        assert_eq!(seen_b.list("").expect("list B")[0].path, "store-b");

        // --- Editor session ---
        let session_a: Arc<Mutex<dyn EditorSessionPort>> =
            Arc::new(Mutex::new(FakeSession::new("session-a")));
        register_editor_session(Arc::clone(&session_a));
        assert_eq!(active_document_marker().as_deref(), Some("session-a"));

        let session_b: Arc<Mutex<dyn EditorSessionPort>> =
            Arc::new(Mutex::new(FakeSession::new("session-b")));
        register_editor_session(Arc::clone(&session_b));
        assert_eq!(active_document_marker().as_deref(), Some("session-b"));

        // --- Importer registry ---
        let registry_a: Arc<Mutex<dyn ImporterRegistryPort>> =
            Arc::new(Mutex::new(FakeImporterRegistry {
                marker: "importer-a",
            }));
        register_importer_registry(Arc::clone(&registry_a));
        let seen_registry_a = with_importer_registry().expect("registry A must be registered");
        assert!(
            seen_registry_a
                .lock()
                .expect("lock A")
                .is_registered("importer-a")
        );
        assert!(
            !seen_registry_a
                .lock()
                .expect("lock A")
                .is_registered("importer-b")
        );

        let registry_b: Arc<Mutex<dyn ImporterRegistryPort>> =
            Arc::new(Mutex::new(FakeImporterRegistry {
                marker: "importer-b",
            }));
        register_importer_registry(Arc::clone(&registry_b));
        let seen_registry_b = with_importer_registry().expect("registry B must be registered");
        assert!(Arc::ptr_eq(&seen_registry_b, &registry_b));
        assert!(!Arc::ptr_eq(&seen_registry_b, &registry_a));
        assert!(
            seen_registry_b
                .lock()
                .expect("lock B")
                .is_registered("importer-b")
        );
        assert!(
            !seen_registry_b
                .lock()
                .expect("lock B")
                .is_registered("importer-a")
        );
    }
}
