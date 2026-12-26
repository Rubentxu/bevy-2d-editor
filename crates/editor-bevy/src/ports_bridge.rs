//! TASK-278: the single editor-bevy boundary to the port container.
//!
//! Every session/store/registry read in this crate funnels through
//! this module. It is the ONLY place in `editor-bevy` production code
//! that touches the installed [`CompositionRoot`] container
//! (`editor_model::ports::with_composition_root`): the Bevy-side
//! helpers are plain free functions scheduled/called by the wasm
//! boundary and by App systems alike, and neither surface can receive
//! the root by constructor today (see the TASK-278 report for the
//! deferred SystemParam migration of the preview systems).
//!
//! The signatures mirror the legacy `editor_model::ports::with_*`
//! shims one-to-one, but resolve through the explicitly installed
//! root instead of the eight retired per-service cells. New code
//! should prefer taking a `&CompositionRoot` (or `Res<PortsRoot>` in
//! systems) directly; this module exists so the remaining un-threaded
//! call sites have exactly one ambient seam to migrate from.

use std::sync::{Arc, Mutex};

use editor_model::ports::{
    ChangeSetServicePort, CompositionRoot, ExtensionRegistryPort, ImporterRegistryPort,
    ProjectStore, RigServicePort, SelectionServicePort, SessionAccess, UserSchemaRegistryPort,
};
use editor_model::{
    AssetSessionPort, EditorSessionPort, LogicSessionPort, RuntimeSessionPort, SceneSessionPort,
};

/// The composition root as a Bevy `Resource` (blanket `Resource` impl:
/// `CompositionRoot` is `Send + Sync + 'static`). Installed on the
/// production App beside the border container so systems can migrate
/// to `Res<PortsRoot>` without a second source of truth.
#[derive(bevy::prelude::Resource)]
pub struct PortsRoot(pub CompositionRoot);

/// The installed border root, cloned out of the single container.
pub fn root() -> Option<CompositionRoot> {
    editor_model::ports::composition_root()
}

/// Install `root` both as the [`PortsRoot`] resource on `app` and in
/// the border container the bridge reads — one root, two views.
pub fn install_on_app(app: &mut bevy::prelude::App, root: CompositionRoot) {
    app.insert_resource(PortsRoot(root.clone()));
    editor_model::ports::install_composition_root(root);
}

/// Run a closure with mutable access to the installed root's session,
/// naming the outcome (TASK-439): Present / Absent / Contended /
/// Poisoned, single `try_lock` attempt — never spins, never blocks.
/// Prefer this over [`with_session_mut`] when the caller must tell
/// "retry" (Contended) from "treat as absent" from "fail" (Poisoned).
pub fn try_with_session_mut<R, F: FnOnce(&mut dyn EditorSessionPort) -> R>(
    f: F,
) -> SessionAccess<R> {
    editor_model::ports::with_composition_root(|root| root.try_with_session_mut(f))
        .unwrap_or(SessionAccess::Absent)
}

/// Read-only counterpart to [`try_with_session_mut`].
pub fn try_with_session<R, F: FnOnce(&dyn EditorSessionPort) -> R>(f: F) -> SessionAccess<R> {
    editor_model::ports::with_composition_root(|root| root.try_with_session(f))
        .unwrap_or(SessionAccess::Absent)
}

/// Run a closure with mutable access to the installed root's session.
///
/// Legacy `Option` form: `None` conflates absent, contended and
/// poisoned (TASK-439). Since TASK-439 this never waits — one
/// `try_lock` attempt, `None` at once under contention.
pub fn with_session_mut<R, F: FnOnce(&mut dyn EditorSessionPort) -> R>(f: F) -> Option<R> {
    editor_model::ports::with_composition_root(|root| root.with_session_mut(f)).flatten()
}

/// Read-only counterpart to [`with_session_mut`].
///
/// Since TASK-439 also a single non-blocking attempt: the historic
/// blocking read could wait indefinitely or deadlock reentrantly.
pub fn with_session<R, F: FnOnce(&dyn EditorSessionPort) -> R>(f: F) -> Option<R> {
    editor_model::ports::with_composition_root(|root| root.with_session(f)).flatten()
}

// ─── Per-sub-state access (TASK-282) ─────────────────────────────────────────
//
// Domain-scoped counterparts: the closure receives only the one sub-port
// it needs, never the whole composite session. Prefer these in new code;
// `with_session_mut` remains for seams that genuinely need several
// domains under one lock.

/// Mutable access to only the scene sub-state, naming the outcome (TASK-439).
pub fn try_with_scene_mut<R, F: FnOnce(&mut dyn SceneSessionPort) -> R>(f: F) -> SessionAccess<R> {
    editor_model::ports::with_composition_root(|root| root.try_with_scene_mut(f))
        .unwrap_or(SessionAccess::Absent)
}

/// Read-only access to only the scene sub-state, naming the outcome.
/// The scene-observation path (`scene_session::observe_active_scene`,
/// TASK-462) reads through this form so a contended/poisoned/absent
/// session is reported as such instead of collapsing into the empty
/// `(None, "0:")` pair the legacy `Option` form returns.
pub fn try_with_scene<R, F: FnOnce(&dyn SceneSessionPort) -> R>(f: F) -> SessionAccess<R> {
    editor_model::ports::with_composition_root(|root| root.try_with_scene(f))
        .unwrap_or(SessionAccess::Absent)
}

/// Mutable access to only the scene sub-state of the installed session.
pub fn with_scene_mut<R, F: FnOnce(&mut dyn SceneSessionPort) -> R>(f: F) -> Option<R> {
    editor_model::ports::with_composition_root(|root| root.with_scene_mut(f)).flatten()
}

/// Read-only access to only the scene sub-state.
pub fn with_scene<R, F: FnOnce(&dyn SceneSessionPort) -> R>(f: F) -> Option<R> {
    editor_model::ports::with_composition_root(|root| root.with_scene(f)).flatten()
}

/// Mutable access to only the asset sub-state, naming the outcome (TASK-439).
pub fn try_with_asset_mut<R, F: FnOnce(&mut dyn AssetSessionPort) -> R>(f: F) -> SessionAccess<R> {
    editor_model::ports::with_composition_root(|root| root.try_with_asset_mut(f))
        .unwrap_or(SessionAccess::Absent)
}

/// Read-only access to only the asset sub-state, naming the outcome.
pub fn try_with_asset<R, F: FnOnce(&dyn AssetSessionPort) -> R>(f: F) -> SessionAccess<R> {
    editor_model::ports::with_composition_root(|root| root.try_with_asset(f))
        .unwrap_or(SessionAccess::Absent)
}

/// Mutable access to only the asset sub-state of the installed session.
pub fn with_asset_mut<R, F: FnOnce(&mut dyn AssetSessionPort) -> R>(f: F) -> Option<R> {
    editor_model::ports::with_composition_root(|root| root.with_asset_mut(f)).flatten()
}

/// Read-only access to only the asset sub-state.
pub fn with_asset<R, F: FnOnce(&dyn AssetSessionPort) -> R>(f: F) -> Option<R> {
    editor_model::ports::with_composition_root(|root| root.with_asset(f)).flatten()
}

/// Mutable access to only the logic sub-state, naming the outcome (TASK-439).
pub fn try_with_logic_mut<R, F: FnOnce(&mut dyn LogicSessionPort) -> R>(f: F) -> SessionAccess<R> {
    editor_model::ports::with_composition_root(|root| root.try_with_logic_mut(f))
        .unwrap_or(SessionAccess::Absent)
}

/// Read-only access to only the logic sub-state, naming the outcome.
pub fn try_with_logic<R, F: FnOnce(&dyn LogicSessionPort) -> R>(f: F) -> SessionAccess<R> {
    editor_model::ports::with_composition_root(|root| root.try_with_logic(f))
        .unwrap_or(SessionAccess::Absent)
}

/// Mutable access to only the logic sub-state of the installed session.
pub fn with_logic_mut<R, F: FnOnce(&mut dyn LogicSessionPort) -> R>(f: F) -> Option<R> {
    editor_model::ports::with_composition_root(|root| root.with_logic_mut(f)).flatten()
}

/// Read-only access to only the logic sub-state.
pub fn with_logic<R, F: FnOnce(&dyn LogicSessionPort) -> R>(f: F) -> Option<R> {
    editor_model::ports::with_composition_root(|root| root.with_logic(f)).flatten()
}

/// Mutable access to only the runtime sub-state, naming the outcome (TASK-439).
pub fn try_with_runtime_mut<R, F: FnOnce(&mut dyn RuntimeSessionPort) -> R>(
    f: F,
) -> SessionAccess<R> {
    editor_model::ports::with_composition_root(|root| root.try_with_runtime_mut(f))
        .unwrap_or(SessionAccess::Absent)
}

/// Read-only access to only the runtime sub-state, naming the outcome.
pub fn try_with_runtime<R, F: FnOnce(&dyn RuntimeSessionPort) -> R>(f: F) -> SessionAccess<R> {
    editor_model::ports::with_composition_root(|root| root.try_with_runtime(f))
        .unwrap_or(SessionAccess::Absent)
}

/// Mutable access to only the runtime sub-state of the installed session.
pub fn with_runtime_mut<R, F: FnOnce(&mut dyn RuntimeSessionPort) -> R>(f: F) -> Option<R> {
    editor_model::ports::with_composition_root(|root| root.with_runtime_mut(f)).flatten()
}

/// Read-only access to only the runtime sub-state.
pub fn with_runtime<R, F: FnOnce(&dyn RuntimeSessionPort) -> R>(f: F) -> Option<R> {
    editor_model::ports::with_composition_root(|root| root.with_runtime(f)).flatten()
}

/// The installed root's project store, if wired.
pub fn with_project_store() -> Option<Arc<dyn ProjectStore>> {
    editor_model::ports::with_composition_root(|root| root.project_store()).flatten()
}

/// The installed root's extension registry, if wired.
pub fn with_extension_registry() -> Option<Arc<Mutex<dyn ExtensionRegistryPort>>> {
    editor_model::ports::with_composition_root(|root| root.extension_registry()).flatten()
}

/// The installed root's importer registry, if wired.
pub fn with_importer_registry() -> Option<Arc<Mutex<dyn ImporterRegistryPort>>> {
    editor_model::ports::with_composition_root(|root| root.importer_registry()).flatten()
}

/// The installed root's user-schema registry, if wired.
pub fn with_user_schema_registry() -> Option<Arc<Mutex<dyn UserSchemaRegistryPort>>> {
    editor_model::ports::with_composition_root(|root| root.user_schema_registry()).flatten()
}

/// The installed root's rig service, if wired.
pub fn with_rig_service() -> Option<Arc<dyn RigServicePort>> {
    editor_model::ports::with_composition_root(|root| root.rig_service()).flatten()
}

/// The installed root's selection service, if wired.
pub fn with_selection_service() -> Option<Arc<dyn SelectionServicePort>> {
    editor_model::ports::with_composition_root(|root| root.selection_service()).flatten()
}

/// The installed root's ChangeSet service, if wired.
pub fn with_change_set_service() -> Option<Arc<dyn ChangeSetServicePort>> {
    editor_model::ports::with_composition_root(|root| root.change_set_service()).flatten()
}
