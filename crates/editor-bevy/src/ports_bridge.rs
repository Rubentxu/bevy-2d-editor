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

use editor_model::EditorSessionPort;
use editor_model::ports::{
    ChangeSetServicePort, CompositionRoot, ExtensionRegistryPort, ImporterRegistryPort,
    ProjectStore, RigServicePort, SelectionServicePort, UserSchemaRegistryPort,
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

/// Run a closure with mutable access to the installed root's session.
pub fn with_session_mut<R, F: FnOnce(&mut dyn EditorSessionPort) -> R>(f: F) -> Option<R> {
    editor_model::ports::with_composition_root(|root| root.with_session_mut(f)).flatten()
}

/// Read-only counterpart to [`with_session_mut`].
pub fn with_session<R, F: FnOnce(&dyn EditorSessionPort) -> R>(f: F) -> Option<R> {
    editor_model::ports::with_composition_root(|root| root.with_session(f)).flatten()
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
