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
    // A fresh production root delivers through its own session
    // (TASK-681): drop any host-installed narrow delivery port so
    // actuator delivery cannot keep flowing to a stale adapter.
    clear_actuator_delivery_port();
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

// ─── TASK-681: narrow actuator-delivery port for the evaluator ───
//
// The logic evaluator needs exactly two things from a session:
// delivery of actuator outputs (submit/drain) and recording of
// logic activations. [`ActuatorDeliveryPort`] is exactly that
// contract — three methods, no fictive surface. Two adapters
// implement it:
//
// - [`SessionActuatorDelivery`] adapts the current
//   [`EditorSessionPort`] session (production preview/WASM): the
//   session's own actuator bus and activation ring, with the same
//   single-`try_lock`, drop-on-unavailable semantics the historic
//   `with_session_mut` delivery had.
// - A host without a full editor session (the play-window Player)
//   installs its own minimal adapter performing only these three
//   operations, instead of implementing the whole session port
//   with `unimplemented!` stubs.
//
// An installed host adapter takes precedence; without one,
// delivery resolves to the installed session's adapter. Both
// adapters therefore see the same outputs and activation events.

/// The evaluator's narrow session dependency (TASK-681): actuator
/// delivery plus activation recording, nothing else.
pub trait ActuatorDeliveryPort: Send {
    /// Queue one actuator output for its consumer.
    fn submit_actuator_output(&mut self, output: editor_model::runtime::ActuatorOutput);

    /// Drain every queued actuator output, leaving the queue empty.
    fn drain_actuator_outputs(&mut self) -> Vec<editor_model::runtime::ActuatorOutput>;

    /// Record one logic activation event on the activation ring.
    fn record_logic_activation(
        &mut self,
        event: editor_model::logic_activation::LogicActivationEvent,
    );
}

/// Adapter over the current editor session (TASK-681): forwards
/// delivery to the session-owned actuator bus and activation
/// ring. Locking mirrors [`with_session_mut`] (one `try_lock`):
/// delivery silently drops while the session is absent, contended
/// or poisoned, and a drain then reads as empty.
pub struct SessionActuatorDelivery {
    session: Arc<Mutex<dyn EditorSessionPort>>,
}

impl SessionActuatorDelivery {
    /// Adapt the given session behind the narrow port.
    pub fn new(session: Arc<Mutex<dyn EditorSessionPort>>) -> Self {
        Self { session }
    }

    /// Adapt the session installed in the border root, if any.
    pub fn from_installed_session() -> Option<Self> {
        root().and_then(|r| r.editor_session()).map(Self::new)
    }

    fn with_session<R, F: FnOnce(&mut dyn EditorSessionPort) -> R>(&self, f: F) -> Option<R> {
        self.session.try_lock().ok().map(|mut guard| f(&mut *guard))
    }
}

impl ActuatorDeliveryPort for SessionActuatorDelivery {
    fn submit_actuator_output(&mut self, output: editor_model::runtime::ActuatorOutput) {
        let _ = self.with_session(|s| s.runtime_actuator_outputs_mut().submit(output));
    }

    fn drain_actuator_outputs(&mut self) -> Vec<editor_model::runtime::ActuatorOutput> {
        self.with_session(|s| s.runtime_actuator_outputs_mut().drain())
            .unwrap_or_default()
    }

    fn record_logic_activation(
        &mut self,
        event: editor_model::logic_activation::LogicActivationEvent,
    ) {
        let _ = self.with_session(|s| {
            editor_model::logic_activation::ring_push(s.logic_activation_ring_mut(), event);
        });
    }
}

thread_local! {
    /// Host-installed narrow delivery port (TASK-681), mirroring
    /// the border container's ambient-seam pattern: hosts that own
    /// no editor session (the Player) install their adapter here.
    static ACTUATOR_DELIVERY_PORT: std::cell::RefCell<
        Option<Arc<Mutex<dyn ActuatorDeliveryPort>>>,
    > = const { std::cell::RefCell::new(None) };
}

/// Install the host's narrow delivery adapter, replacing any
/// previous one. While installed it receives every delivery the
/// bridge makes, ahead of the session-backed adapter.
pub fn install_actuator_delivery_port(port: Arc<Mutex<dyn ActuatorDeliveryPort>>) {
    ACTUATOR_DELIVERY_PORT.with(|cell| *cell.borrow_mut() = Some(port));
}

/// Drop the host-installed narrow delivery adapter; delivery
/// resolves to the installed session again.
pub fn clear_actuator_delivery_port() {
    ACTUATOR_DELIVERY_PORT.with(|cell| *cell.borrow_mut() = None);
}

/// Whether a host narrow delivery port is currently installed.
pub fn actuator_delivery_port_installed() -> bool {
    ACTUATOR_DELIVERY_PORT
        .try_with(|cell| cell.borrow().is_some())
        .unwrap_or(false)
}

fn installed_delivery_port() -> Option<Arc<Mutex<dyn ActuatorDeliveryPort>>> {
    ACTUATOR_DELIVERY_PORT
        .try_with(|cell| cell.borrow().clone())
        .ok()
        .flatten()
}

enum DeliveryTarget {
    Installed(Arc<Mutex<dyn ActuatorDeliveryPort>>),
    Session(SessionActuatorDelivery),
}

fn delivery_target() -> Option<DeliveryTarget> {
    if let Some(port) = installed_delivery_port() {
        return Some(DeliveryTarget::Installed(port));
    }
    SessionActuatorDelivery::from_installed_session().map(DeliveryTarget::Session)
}

/// Deliver one actuator output to the resolved adapter (TASK-681):
/// the installed host port when present, else the current
/// session's bus. Silently dropped when neither exists or the
/// target is contended — the historic no-session behavior.
pub fn deliver_actuator_output(output: editor_model::runtime::ActuatorOutput) {
    match delivery_target() {
        Some(DeliveryTarget::Installed(port)) => {
            if let Ok(mut guard) = port.try_lock() {
                guard.submit_actuator_output(output);
            }
        }
        Some(DeliveryTarget::Session(mut adapter)) => {
            adapter.submit_actuator_output(output);
        }
        None => {}
    }
}

/// Drain every actuator output queued on the resolved adapter
/// (TASK-681); empty when no adapter resolves.
pub fn drain_actuator_deliveries() -> Vec<editor_model::runtime::ActuatorOutput> {
    match delivery_target() {
        Some(DeliveryTarget::Installed(port)) => port
            .try_lock()
            .map(|mut guard| guard.drain_actuator_outputs())
            .unwrap_or_default(),
        Some(DeliveryTarget::Session(mut adapter)) => adapter.drain_actuator_outputs(),
        None => Vec::new(),
    }
}

/// Record one logic activation on the resolved adapter (TASK-681).
pub fn record_logic_activation(event: editor_model::logic_activation::LogicActivationEvent) {
    match delivery_target() {
        Some(DeliveryTarget::Installed(port)) => {
            if let Ok(mut guard) = port.try_lock() {
                guard.record_logic_activation(event);
            }
        }
        Some(DeliveryTarget::Session(mut adapter)) => {
            adapter.record_logic_activation(event);
        }
        None => {}
    }
}

/// Minimal in-memory [`ActuatorDeliveryPort`] (TASK-702): a plain
/// FIFO bus plus the activation ring, with no session behind it.
/// Backs headless runs and tests, and carries the same impulse
/// outputs and activation events as [`SessionActuatorDelivery`].
#[derive(Debug, Default)]
pub struct InMemoryActuatorDelivery {
    bus: editor_model::runtime::ActuatorBus,
    activations: editor_model::logic_activation::LogicActivationRing,
}

impl InMemoryActuatorDelivery {
    /// An empty delivery queue and activation ring.
    pub fn new() -> Self {
        Self::default()
    }

    /// Recorded activation events, oldest first.
    pub fn activations(&self) -> &editor_model::logic_activation::LogicActivationRing {
        &self.activations
    }
}

impl ActuatorDeliveryPort for InMemoryActuatorDelivery {
    fn submit_actuator_output(&mut self, output: editor_model::runtime::ActuatorOutput) {
        self.bus.submit(output);
    }

    fn drain_actuator_outputs(&mut self) -> Vec<editor_model::runtime::ActuatorOutput> {
        self.bus.drain()
    }

    fn record_logic_activation(
        &mut self,
        event: editor_model::logic_activation::LogicActivationEvent,
    ) {
        editor_model::logic_activation::ring_push(&mut self.activations, event);
    }
}

/// The narrow delivery port as an explicit Bevy `World` resource
/// (TASK-702): each world receives its port by insertion, so
/// actuation needs no universal `EditorSession` and two worlds
/// never share delivery state unless the host clones the same
/// adapter into both on purpose. Locking keeps the historic
/// single-`try_lock` semantics: while contended (or poisoned),
/// submit/record drop silently and drain reads as empty.
#[derive(bevy::prelude::Resource)]
pub struct ActuatorDelivery(pub Arc<Mutex<dyn ActuatorDeliveryPort>>);

impl ActuatorDelivery {
    /// Wrap an existing narrow port as a world resource.
    pub fn new(port: Arc<Mutex<dyn ActuatorDeliveryPort>>) -> Self {
        Self(port)
    }

    /// A fresh in-memory port (headless/tests): its own queue and
    /// activation ring, owned by this world alone.
    pub fn in_memory() -> Self {
        Self(Arc::new(Mutex::new(InMemoryActuatorDelivery::new())))
    }

    /// Handle to the wrapped port, for hosts that must pre-seed or
    /// inspect the adapter behind the resource.
    pub fn port(&self) -> Arc<Mutex<dyn ActuatorDeliveryPort>> {
        self.0.clone()
    }

    /// Queue one actuator output; silently dropped while contended.
    pub fn submit(&self, output: editor_model::runtime::ActuatorOutput) {
        if let Ok(mut guard) = self.0.try_lock() {
            guard.submit_actuator_output(output);
        }
    }

    /// Drain queued outputs; empty while contended.
    pub fn drain(&self) -> Vec<editor_model::runtime::ActuatorOutput> {
        self.0
            .try_lock()
            .map(|mut guard| guard.drain_actuator_outputs())
            .unwrap_or_default()
    }

    /// Record one logic activation; silently dropped while contended.
    pub fn record(&self, event: editor_model::logic_activation::LogicActivationEvent) {
        if let Ok(mut guard) = self.0.try_lock() {
            guard.record_logic_activation(event);
        }
    }
}

/// Install `port` on `world` as its explicit delivery resource,
/// replacing any previous one on that world only.
pub fn install_actuator_delivery_on_world(
    world: &mut bevy::prelude::World,
    port: Arc<Mutex<dyn ActuatorDeliveryPort>>,
) {
    world.insert_resource(ActuatorDelivery::new(port));
}

/// Deliver one output to `world`'s explicit delivery resource
/// (TASK-702); a no-op when the world carries none. Never resolves
/// through an ambient session or another world's port.
pub fn deliver_actuator_output_to_world(
    world: &bevy::prelude::World,
    output: editor_model::runtime::ActuatorOutput,
) {
    if let Some(delivery) = world.get_resource::<ActuatorDelivery>() {
        delivery.submit(output);
    }
}

/// Drain `world`'s explicit delivery resource (TASK-702); empty
/// when the world carries none or the port is contended.
pub fn drain_actuator_deliveries_from_world(
    world: &bevy::prelude::World,
) -> Vec<editor_model::runtime::ActuatorOutput> {
    world
        .get_resource::<ActuatorDelivery>()
        .map(|delivery| delivery.drain())
        .unwrap_or_default()
}

/// Record one activation on `world`'s explicit delivery resource
/// (TASK-702); a no-op when the world carries none.
pub fn record_logic_activation_to_world(
    world: &bevy::prelude::World,
    event: editor_model::logic_activation::LogicActivationEvent,
) {
    if let Some(delivery) = world.get_resource::<ActuatorDelivery>() {
        delivery.record(event);
    }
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
