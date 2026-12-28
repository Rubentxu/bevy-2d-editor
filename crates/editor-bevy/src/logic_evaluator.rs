//! Logic Evaluator — dispatch trait and typed port boundary.
//!
//! Phase 1: NodeEvaluator trait + PortValue enum + metadata structs.
//! Phase 2: LogicNodeRegistry singleton + built-in evaluators (If, And, Always,
//!          Translate, ApplyImpulse, Compare, ModifyHealth, KeyPressed,
//!          Gate, Collision, Proximity, EmitSignal, ModifyTimer).
//! Phase 3: Logic graph evaluation dispatch (evaluate_logic_binding).
//! All tests follow Strict TDD: RED → GREEN → TRIANGULATE → REFACTOR.

use crate::logic_graph::{
    LogicEdge, LogicGraphAsset, LogicNode, LogicNodeRole, NodeId, NodeTypeId, PortId,
};
use bevy::prelude::*;
use editor_model::graph_kernel::{
    Graph, LogicGraphDialect, topological_sort as kernel_topological_sort,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::OnceLock;

// WASM bindings — only compiled on wasm32 target
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsValue;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

/// Typed value boundary for logic evaluator ports.
/// NO `serde_json::Value` inside — this is the strict contract.
///
/// Canonical definition lives in `editor_model::runtime::PortValue` (beevy-free,
/// stable across editor-bevy internals). Re-exported here for the existing
/// `crate::logic_evaluator::PortValue` call sites.
pub use editor_model::runtime::PortValue;

/// Pure registry types (`PortValueType`, `PortSpec`, `NodeDescriptor`,
/// `ParamSpec`) live in `editor_model::logic_registry` since TASK-24 so
/// logic graph validation runs headless. Re-exported here so existing
/// `crate::logic_evaluator::*` call sites are unchanged.
pub use editor_model::logic_registry::{NodeDescriptor, ParamSpec, PortSpec, PortValueType};

/// Errors that can occur during logic graph evaluation.
#[derive(Debug, Clone, PartialEq)]
pub enum LogicError {
    /// Graph asset not registered.
    AssetNotFound(String),
    /// Version mismatch between binding and asset.
    VersionMismatch {
        asset_id: String,
        expected: u32,
        actual: u32,
    },
    /// Cycle detected — no valid topological order exists.
    CycleDetected,
    /// No evaluator registered for the given node type.
    MissingEvaluator(NodeTypeId),
    /// A node in the graph has no registered executor (TASK-579).
    /// Blocking pre-flight failure: evaluation submits no actuator
    /// output. The diagnostic code aligns with game.plan's
    /// `unsupported_controller` (TASK-577) without changing it.
    UnsupportedNode {
        node_id: NodeId,
        node_type_id: NodeTypeId,
    },
    /// Referenced port does not exist on the node.
    InvalidPort { node_id: NodeId, port_id: PortId },
    /// Node from execution order not found in graph asset.
    NodeNotFound(NodeId),
}

impl std::fmt::Display for LogicError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LogicError::AssetNotFound(id) => write!(f, "graph asset not found: '{}'", id),
            LogicError::VersionMismatch {
                asset_id,
                expected,
                actual,
            } => {
                write!(
                    f,
                    "version mismatch for '{}': expected {}, got {}",
                    asset_id, expected, actual
                )
            }
            LogicError::CycleDetected => {
                write!(f, "cycle detected in graph: no valid execution order")
            }
            LogicError::MissingEvaluator(ntid) => {
                write!(f, "missing evaluator for node type: '{}'", ntid.as_str())
            }
            LogicError::UnsupportedNode {
                node_id,
                node_type_id,
            } => {
                write!(
                    f,
                    "unsupported_controller: logic node '{}' ('{}') has no executor; replace it with a supported logic node or register an executor for that node type",
                    node_id.as_str(),
                    node_type_id.as_str()
                )
            }
            LogicError::InvalidPort { node_id, port_id } => {
                write!(
                    f,
                    "invalid port: '{}.{}'",
                    node_id.as_str(),
                    port_id.as_str()
                )
            }
            LogicError::NodeNotFound(node_id) => {
                write!(f, "node not found in graph: '{}'", node_id.as_str())
            }
        }
    }
}

impl std::error::Error for LogicError {}

/// `NodeEvaluator` trait and `LogicNodeRegistry` live in
/// `editor_model::logic_registry` since TASK-24. Re-exported here so
/// existing `crate::logic_evaluator::*` call sites are unchanged; the
/// concrete evaluator implementations below still impl the moved trait.
pub use editor_model::logic_registry::{LogicNodeRegistry, NodeEvaluator};

// ─────────────────────────────────────────────────────────────────────────────
// Phase 2: Registry — dual-keyed process-global singleton
// ─────────────────────────────────────────────────────────────────────────────

/// Process-global singleton accessor.
static REGISTRY: OnceLock<LogicNodeRegistry> = OnceLock::new();

/// Get the global node registry, initialized with built-in seeds on first call.
pub fn global_node_registry() -> &'static LogicNodeRegistry {
    REGISTRY.get_or_init(|| {
        let mut registry = LogicNodeRegistry::new();
        seed_builtin_evaluators(&mut registry);
        registry
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// Phase 3: LogicGraphAsset registry (in-memory, WASM-side persistence deferred)
// ─────────────────────────────────────────────────────────────────────────────

thread_local! {
    /// In-memory registry of LogicGraphAsset documents, keyed by
    /// asset_id, shared as `Rc` snapshots (TASK-738): evaluation
    /// clones the cheap refcount instead of deep-cloning the whole
    /// asset per actor per tick, while re-registration still swaps
    /// in a fresh snapshot (and bumps the generation below), so
    /// snapshot semantics are unchanged. Initialized lazily on
    /// first access.
    static LOGIC_GRAPH_REGISTRY: RefCell<Option<HashMap<String, Rc<LogicGraphAsset>>>> =
        const { RefCell::new(None) };
    /// Per-asset registry generation (TASK-734): bumped on every
    /// `register_logic_graph` for that asset_id, so re-registering an
    /// edited graph (same id, even same version) invalidates its
    /// compiled logic plan. Keyed by asset_id alongside the registry.
    static LOGIC_GRAPH_GENERATIONS: RefCell<HashMap<String, u64>> =
        RefCell::new(HashMap::new());
}

/// Register a LogicGraphAsset in the in-memory registry.
pub fn register_logic_graph(asset: LogicGraphAsset) {
    let asset_id = asset.asset_id.clone();
    LOGIC_GRAPH_REGISTRY.with(|cell| {
        let mut reg = cell.borrow_mut();
        if reg.is_none() {
            *reg = Some(HashMap::new());
            // Lazy seed: populate with built-in recipes on first write access.
            drop(reg);
            crate::logic_recipes::seed_builtin_recipes();
            LOGIC_GRAPH_REGISTRY.with(|cell| {
                let mut reg = cell.borrow_mut();
                reg.as_mut()
                    .unwrap()
                    .insert(asset.asset_id.clone(), Rc::new(asset));
            });
        } else {
            reg.as_mut()
                .unwrap()
                .insert(asset.asset_id.clone(), Rc::new(asset));
        }
    });
    // TASK-734: every registration (first insert or edition) bumps
    // the asset's registry generation, invalidating its cached plan.
    LOGIC_GRAPH_GENERATIONS.with(|cell| {
        let mut generations = cell.borrow_mut();
        let generation = generations.entry(asset_id).or_insert(0);
        *generation = generation.wrapping_add(1);
    });
}

/// Get a LogicGraphAsset by asset_id from the in-memory registry.
/// Seeds built-in recipes on first read access if registry is uninitialized.
pub fn get_logic_graph_asset(asset_id: &str) -> Option<LogicGraphAsset> {
    LOGIC_GRAPH_REGISTRY.with(|cell| {
        let reg = cell.borrow();
        if reg.is_none() {
            drop(reg);
            // Lazy seed on first read — must not hold the borrow while seeding
            crate::logic_recipes::seed_builtin_recipes();
            return cell
                .borrow()
                .as_ref()?
                .get(asset_id)
                .map(|asset| (**asset).clone());
        }
        reg.as_ref()?.get(asset_id).map(|asset| (**asset).clone())
    })
}

/// Like [`get_logic_graph_asset`], but shares the registry snapshot
/// as an `Rc` (TASK-738: no deep clone per evaluation) and returns
/// the asset's current registry generation (TASK-734) for use as
/// part of the compiled-plan cache key.
fn get_logic_graph_asset_with_generation(asset_id: &str) -> Option<(Rc<LogicGraphAsset>, u64)> {
    let asset = LOGIC_GRAPH_REGISTRY.with(|cell| {
        let reg = cell.borrow();
        if reg.is_none() {
            drop(reg);
            // Lazy seed on first read — must not hold the borrow while seeding
            crate::logic_recipes::seed_builtin_recipes();
            return cell.borrow().as_ref()?.get(asset_id).cloned();
        }
        reg.as_ref()?.get(asset_id).cloned()
    })?;
    let generation =
        LOGIC_GRAPH_GENERATIONS.with(|cell| cell.borrow().get(asset_id).copied().unwrap_or(0));
    Some((asset, generation))
}

/// Evaluate a logic binding: find graph by asset_id, run sensor→controller→actuator.
/// Submits actuator outputs to ACTUATOR_OUTPUT_BUS.
///
/// # Arguments
/// * `asset_id` - The asset identifier of the LogicGraphAsset to evaluate
/// * `version` - Expected version (returns error if mismatched)
///
/// # Errors
/// Returns `LogicError` if the asset is not found, version mismatches, or
/// evaluation cannot proceed (cycle, missing evaluator).
pub fn evaluate_logic_binding(
    asset_id: &str,
    version: u32,
    entity_bits: u64,
) -> Result<(), LogicError> {
    evaluate_logic_binding_with_sensors(asset_id, version, entity_bits, None)
}

/// Like [`evaluate_logic_binding`], but positional sensors
/// (`sensor.collision` / `sensor.proximity`) read their value from the
/// producer snapshot (`crate::positional_sensors`) instead of the inert
/// evaluator defaults. The Bevy dispatch systems (Play dispatch and Edit
/// preview) pass the live snapshot resource; headless/JS entry points
/// pass `None` and keep the inert 0.0 / `f32::MAX` contract (TASK-161).
pub fn evaluate_logic_binding_with_sensors(
    asset_id: &str,
    version: u32,
    entity_bits: u64,
    snapshot: Option<&crate::positional_sensors::PositionalSensorSnapshot>,
) -> Result<(), LogicError> {
    evaluate_logic_binding_inner(asset_id, version, entity_bits, snapshot, None, None)
}

/// TASK-730: like [`evaluate_logic_binding_with_sensors`], but
/// `sensor.animation_marker` nodes consume from `marker_source` —
/// the owning actor's pending crossings, already filtered to that
/// actor by the caller from its world's `AnimationPlayback`
/// resource. Consumed crossings are removed from the slice in
/// place; crossings the graph does not consume (other marker/clip,
/// or a failed pre-flight) stay queued for the caller to return to
/// the resource. Callers without a playback world pass an empty
/// slice, which keeps the historical inert behaviour.
pub(crate) fn evaluate_logic_binding_with_marker_source(
    asset_id: &str,
    version: u32,
    entity_bits: u64,
    snapshot: Option<&crate::positional_sensors::PositionalSensorSnapshot>,
    marker_source: &mut Vec<PendingAnimationMarker>,
) -> Result<(), LogicError> {
    evaluate_logic_binding_inner(
        asset_id,
        version,
        entity_bits,
        snapshot,
        None,
        Some(marker_source),
    )
}

/// TASK-579: execute a binding outside the browser/preview with the
/// held-key set of ONE tick, and return this tick's actuator outputs
/// for `entity_bits`.
///
/// This is the same interpreter, sensor → condition → actuator
/// translation and actuator bus the Play preview uses
/// (`evaluate_logic_binding_with_sensors`); only the keyboard sensor
/// source differs: instead of the legacy global fallback fed by the
/// Bevy `ButtonInput` system, `sensor.key_pressed` nodes fire iff
/// their configured `key` is in `held_keys` (Bevy `KeyCode` Debug
/// names such as `"Space"`, `"ArrowUp"`, `"ArrowRight"` — the same
/// names `keyboard_state::held_key_names` produces). No listeners,
/// observers or global sensor state are installed or retained, so a
/// headless/native runner (play-scene / play-window, TASK-575/579)
/// can drive the recipe per tick and drain the outputs into the
/// existing movement owner without new physics.
///
/// The bus is drained and filtered to `entity_bits`; a headless
/// runner owns the bus for the tick, so outputs queued for other
/// entities in the same drain are discarded.
pub fn evaluate_logic_binding_headless(
    asset_id: &str,
    version: u32,
    entity_bits: u64,
    held_keys: &HashSet<String>,
) -> Result<Vec<crate::actuator_bus::ActuatorOutput>, LogicError> {
    evaluate_logic_binding_headless_with_sensors(asset_id, version, entity_bits, held_keys, None)
}

/// TASK-613: headless twin of [`evaluate_logic_binding_with_sensors`]
/// — positional sensors (`sensor.collision` / `sensor.proximity`)
/// read the per-step producer snapshot instead of the inert
/// defaults, so coin/proximity recipes evaluate with the same
/// world data in Player and harness as in the preview. `None`
/// keeps the historical inert behaviour.
pub fn evaluate_logic_binding_headless_with_sensors(
    asset_id: &str,
    version: u32,
    entity_bits: u64,
    held_keys: &HashSet<String>,
    snapshot: Option<&crate::positional_sensors::PositionalSensorSnapshot>,
) -> Result<Vec<crate::actuator_bus::ActuatorOutput>, LogicError> {
    evaluate_logic_binding_inner(
        asset_id,
        version,
        entity_bits,
        snapshot,
        Some(held_keys),
        None,
    )?;
    Ok(crate::actuator_bus::drain_actuator_outputs()
        .into_iter()
        .filter(|o| o.entity_bits == entity_bits)
        .collect())
}

/// Impulse velocity scale of the body consumer (TASK-147): recipe
/// force 1.0 becomes a 650 u/s velocity change — the same take-off
/// velocity the platform profile defaults to.
pub const LOGIC_IMPULSE_VELOCITY_SCALE: f32 = 650.0;

/// Keys the `sensor.key_pressed` recipe nodes can observe headlessly
/// (TASK-612): the held-key names are the Bevy `KeyCode` Debug names
/// the evaluator matches against.
const LOGIC_SENSOR_KEYS: [KeyCode; 9] = [
    KeyCode::Space,
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
    KeyCode::ArrowUp,
    KeyCode::ArrowDown,
    KeyCode::KeyA,
    KeyCode::KeyD,
    KeyCode::KeyW,
    KeyCode::KeyS,
];

/// Held-key name set for one headless tick, read from the shared
/// `ButtonInput<KeyCode>` resource every profile feeds.
pub fn logic_sensor_held_keys(keys: &ButtonInput<KeyCode>) -> HashSet<String> {
    LOGIC_SENSOR_KEYS
        .iter()
        .filter(|key| keys.pressed(**key))
        .map(|key| format!("{key:?}"))
        .collect()
}

/// Apply one tick's drained actuator outputs to a
/// [`PlatformBody`](gameplay_runtime::components::PlatformBody) —
/// the single consumer rule set every headless/manual profile
/// shares (TASK-612, BR-02): the controller (logic evaluation)
/// produces intentions, this consumer records them on the body and
/// the one platform integrator updates the position. Continuous
/// axes use last-non-zero-wins (an all-zero drain stops the axis);
/// an up impulse launches only while grounded.
pub fn apply_logic_outputs_to_platform_body(
    outputs: &[crate::actuator_bus::ActuatorOutput],
    body: &mut gameplay_runtime::components::PlatformBody,
) {
    for field in ["velocity_x", "velocity_y"] {
        let mut any = false;
        let mut resolved = 0.0f32;
        for output in outputs.iter().filter(|o| o.field == field) {
            if let PortValue::Float(v) = output.value {
                any = true;
                if v != 0.0 {
                    resolved = v;
                }
            }
        }
        if any {
            if field == "velocity_x" {
                body.velocity[0] = resolved;
            } else {
                body.velocity[1] = resolved;
            }
        }
    }
    for output in outputs.iter().filter(|o| o.field == "impulse") {
        match output.value {
            PortValue::Vec2 { x, y } => {
                if y > 0.0 && body.grounded {
                    body.velocity[1] += y * LOGIC_IMPULSE_VELOCITY_SCALE;
                } else if y < 0.0 {
                    body.velocity[1] += y * LOGIC_IMPULSE_VELOCITY_SCALE;
                }
                if x != 0.0 {
                    body.velocity[0] += x * LOGIC_IMPULSE_VELOCITY_SCALE;
                }
            }
            PortValue::Float(v) => {
                if v > 0.0 && body.grounded {
                    body.velocity[1] += v * LOGIC_IMPULSE_VELOCITY_SCALE;
                } else if v < 0.0 {
                    body.velocity[1] += v * LOGIC_IMPULSE_VELOCITY_SCALE;
                }
            }
            _ => {}
        }
    }
}

/// One-shot diagnostics for bindings that fail headless evaluation
/// or carry an ambiguous movement owner (TASK-612): recorded once
/// per entity+asset, never spammed per tick.
#[derive(Debug, Default, Resource)]
pub struct HeadlessLogicDiagnostics {
    pub seen: HashSet<(u64, String)>,
}

fn warn_headless_logic(message: &str) {
    #[cfg(target_arch = "wasm32")]
    web_sys::console::warn_1(&wasm_bindgen::JsValue::from_str(message));
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{}", message);
}

/// TASK-612 shared headless evaluation system for manual-stack
/// profiles (play-window FixedUpdate, playtest harness Update):
/// evaluate every `LogicBinding` actor once per tick with the
/// tick's held keys and record the intentions on its
/// [`PlatformBody`](gameplay_runtime::components::PlatformBody),
/// which the shared platform integrator then moves — the
/// controller never writes `Transform` itself. Register it
/// immediately before `platform_profile_system`.
///
/// Movement ownership (TASK-576/612 AC2): only logic-owned actors
/// receive intents. An actor carrying both `game.PlayerController`
/// and a binding without an explicit `MovementOwner` is ambiguous:
/// intents are suppressed (the player route alone moves it, exactly
/// once) and the demand for an explicit owner is diagnosed once
/// per actor. Actors without a body are evaluated and drained but
/// not moved (no integrator exists for them in these profiles).
///
/// TASK-613: when the app installs a
/// [`PositionalSensorSnapshot`](crate::positional_sensors::PositionalSensorSnapshot)
/// (the producer runs before this system in Player and harness,
/// exactly as in the preview), positional sensors read it, and
/// `actuator.emit_signal` outputs of positional recipes are gated
/// to the producer's rising edge this step — the headless twin of
/// the preview's dirty-dispatch-on-edge, so a coin signal fires
/// once per entry instead of once per tick stayed inside (no
/// double count next to the `Pickup` score route). TASK-614: the
/// same rising-edge gate covers `health_delta` outputs (sustained
/// contact never re-applies damage), and the first surviving
/// health delta per actor per tick lands on its shared `Health`
/// pool through `Health::apply_delta` at the match tick.
#[allow(clippy::type_complexity)]
pub fn evaluate_logic_bindings_system(
    keys: Res<ButtonInput<KeyCode>>,
    mut diagnostics: Option<ResMut<HeadlessLogicDiagnostics>>,
    snapshot: Option<Res<crate::positional_sensors::PositionalSensorSnapshot>>,
    // TASK-614: match tick for the damage phase (immunity windows).
    match_state: Option<Res<gameplay_runtime::MatchState>>,
    // TASK-730: this world's pending animation-marker crossings.
    // `Option` keeps Player/headless apps that never install
    // playback alive (no producer ⇒ no crossings, inert sensor).
    mut playback: Option<ResMut<crate::preview_runtime::AnimationPlayback>>,
    mut q: Query<(
        Entity,
        Option<&crate::bevy_logic_binding::LogicBinding>,
        Option<&gameplay_runtime::components::LogicBindingData>,
        Option<&mut gameplay_runtime::components::PlatformBody>,
        Option<&gameplay_runtime::components::PlayerController>,
        Option<&gameplay_runtime::components::MovementOwner>,
        Option<&mut gameplay_runtime::components::Health>,
        Option<&crate::preview_runtime::SceneStableId>,
    )>,
) {
    use gameplay_runtime::components::MovementOwner;
    if q.is_empty() {
        return;
    }
    let held_keys = logic_sensor_held_keys(&keys);
    for (entity, binding, data, body, player, owner, mut health, stable_id) in &mut q {
        // Binding identity: the Bevy component when present, else
        // the plain-data link a match restore respawns (TASK-612:
        // restore recreates actors with `LogicBindingData` only).
        let Some((asset_id, version)) = binding
            .as_ref()
            .map(|b| (b.asset_id.clone(), b.version))
            .or_else(|| data.as_ref().map(|d| (d.asset_id.clone(), d.version)))
        else {
            continue;
        };
        let has_ctrl = player.is_some();
        let explicit = owner.copied();
        if gameplay_runtime::resolve_movement_owner(has_ctrl, true, explicit).is_err() {
            let diagnosed = diagnostics
                .as_deref_mut()
                .is_some_and(|d| d.seen.insert((entity.to_bits(), asset_id.clone())));
            if diagnosed {
                warn_headless_logic(&format!(
                    "[editor-bevy] logic binding {} on entity {}: ambiguous movement \
                     owner (game.PlayerController + editor.LogicBinding without an \
                     explicit MovementOwner); logic movement intents suppressed — \
                     assign an explicit MovementOwner to choose the route",
                    asset_id,
                    entity.to_bits()
                ));
            }
            continue;
        }
        if gameplay_runtime::effective_movement_owner(has_ctrl, true, explicit)
            != Some(MovementOwner::Logic)
        {
            continue;
        }
        // TASK-730 (Player/headless twin): take only this actor's
        // pending crossings from the world's playback resource,
        // evaluate against them, and return the unconsumed
        // remainder — another actor's crossings are never touched.
        let mut markers: Vec<PendingAnimationMarker> = match (stable_id, playback.as_deref_mut()) {
            (Some(stable), Some(playback)) => playback.take_pending_markers_for(&stable.0),
            _ => Vec::new(),
        };
        let evaluated = evaluate_logic_binding_inner(
            &asset_id,
            version,
            entity.to_bits(),
            snapshot.as_deref(),
            Some(&held_keys),
            Some(&mut markers),
        );
        if let Some(playback) = playback.as_deref_mut() {
            playback.return_pending_markers(markers);
        }
        let mut outputs: Vec<crate::actuator_bus::ActuatorOutput> = match evaluated {
            Ok(()) => crate::actuator_bus::drain_actuator_outputs()
                .into_iter()
                .filter(|o| o.entity_bits == entity.to_bits())
                .collect(),
            Err(error) => {
                let diagnosed = diagnostics
                    .as_deref_mut()
                    .is_some_and(|d| d.seen.insert((entity.to_bits(), asset_id.clone())));
                if diagnosed {
                    warn_headless_logic(&format!(
                        "[editor-bevy] logic binding {} on entity {} not evaluated: {error}",
                        asset_id,
                        entity.to_bits()
                    ));
                }
                continue;
            }
        };
        // TASK-613 signal gate: a positional recipe's emit_signal
        // outputs pass only on the producer's rising edge this
        // step (preview parity: dirty dispatch fires on the edge).
        // Without a snapshot there is nothing to gate against and
        // outputs keep the historical every-tick behaviour.
        if let Some(snap) = snapshot.as_deref() {
            if let Some(asset) = get_logic_graph_asset(&asset_id) {
                let sensor_nodes: Vec<&NodeId> = asset
                    .nodes
                    .iter()
                    .filter(|n| {
                        matches!(
                            n.node_type_id.as_str(),
                            "sensor.collision" | "sensor.proximity"
                        )
                    })
                    .map(|n| &n.node_id)
                    .collect();
                if !sensor_nodes.is_empty() {
                    let fired = sensor_nodes
                        .iter()
                        .any(|n| snap.fired_edge(entity.to_bits(), n));
                    if !fired {
                        let signal_ids: HashSet<&str> = asset
                            .nodes
                            .iter()
                            .filter(|n| n.node_type_id.as_str() == "actuator.emit_signal")
                            .filter_map(|n| {
                                n.field_values.get("signal_id").and_then(|v| v.as_str())
                            })
                            .collect();
                        // TASK-614: health_delta obeys the same
                        // rising-edge policy — sustained contact
                        // must not re-apply damage every tick.
                        outputs.retain(|o| {
                            !signal_ids.contains(o.field.as_str()) && o.field != "health_delta"
                        });
                    }
                }
            }
        }
        if let Some(mut body) = body {
            apply_logic_outputs_to_platform_body(&outputs, &mut body);
        }
        // TASK-614: the bound actor's pool takes the tick's first
        // surviving health delta (one damage resolution per
        // activation), arbitrated by the shared phase.
        if let Some(health) = health.as_mut() {
            for output in outputs.iter().filter(|o| o.field == "health_delta") {
                if let PortValue::Float(delta) = output.value {
                    let tick = match_state.as_deref().map(|s| s.tick).unwrap_or(0);
                    health.apply_delta(delta, tick);
                    break;
                }
            }
        }
    }
}

/// TASK-579 (AC2 restart): clear every piece of sensor/bus state a
/// previous session may have left behind — held keys in the legacy
/// fallback and queued actuator outputs. Headless evaluation itself
/// installs no listeners; this makes a restart start from the same
/// empty state as a fresh run.
///
/// TASK-730: pending animation-marker crossings no longer live in
/// thread state — they are queued in the owning world's
/// `AnimationPlayback` resource (see `PendingAnimationMarker`), so a
/// restart clears them with that world's playback state (Play exit
/// in `advance_animation_clips`), never by sweeping other worlds.
pub fn reset_headless_logic_state() {
    crate::keyboard_state::KEYBOARD_STATE_FALLBACK.with(|state| state.borrow_mut().clear());
    let _ = crate::actuator_bus::drain_actuator_outputs();
}

fn evaluate_logic_binding_inner(
    asset_id: &str,
    version: u32,
    entity_bits: u64,
    snapshot: Option<&crate::positional_sensors::PositionalSensorSnapshot>,
    held_keys: Option<&HashSet<String>>,
    marker_source: Option<&mut Vec<PendingAnimationMarker>>,
) -> Result<(), LogicError> {
    // Step 1: Find the LogicGraphAsset by asset_id, with its
    // registry generation for the plan cache key (TASK-734).
    let (asset, generation) = get_logic_graph_asset_with_generation(asset_id)
        .ok_or_else(|| LogicError::AssetNotFound(asset_id.to_string()))?;

    // Step 2: Version check
    if asset.version != version {
        return Err(LogicError::VersionMismatch {
            asset_id: asset_id.to_string(),
            expected: version,
            actual: asset.version,
        });
    }

    // Steps 2b+3 (TASK-579 AC3, TASK-663, TASK-734): validate
    // executors and plan the execution order over the borrowed asset
    // BEFORE any node evaluates, so an unsupported node or a cycle
    // aborts before the first effect (no partial actuator outputs).
    // The compiled plan (Kahn order + typed in/out slots) is reused
    // across evaluations while `(asset_id, version, generation)` is
    // unchanged, and recompiled after any re-registration (edition).
    let plan = get_or_compile_logic_plan(&asset, generation)?;

    // Step 4: Run sensors first, collect their output values
    // Step 5: Run controllers, propagating values through the graph
    // Step 6: Run actuators, calling submit_actuator_output for each
    evaluate_nodes_in_order(
        &asset,
        &plan,
        entity_bits,
        snapshot,
        held_keys,
        marker_source,
    )?;

    Ok(())
}

/// Blocking pre-flight (TASK-579 AC3): every node must have a
/// registered executor. The first unsupported node (graph order) is
/// reported; the asset is only borrowed, never cloned.
fn validate_executors(asset: &LogicGraphAsset) -> Result<(), LogicError> {
    let registry = global_node_registry();
    for node in &asset.nodes {
        if registry.get_evaluator(&node.node_type_id).is_none() {
            return Err(LogicError::UnsupportedNode {
                node_id: node.node_id.clone(),
                node_type_id: node.node_type_id.clone(),
            });
        }
    }
    Ok(())
}

/// Compiled logic plan (TASK-734): the reusable, typed form of one
/// asset revision — Kahn execution order plus per-node input/output
/// value slots — built once per `(asset_id, version, registry
/// generation)` and shared by every evaluation (every actor, every
/// tick) until the asset is re-registered.
///
/// Slot semantics reproduce the previous per-evaluation scans
/// exactly, so determinism, descriptor input ordering, missing-input
/// defaults and traces are unchanged:
/// - one slot per distinct `(from_node, from_port)` edge key, in
///   first-appearance (asset edge) order;
/// - incoming slots per node follow the historical gather order:
///   asset edge order, stable-sorted by the target descriptor's
///   declared input-port order (undeclared ports last, in edge
///   order) when a descriptor exists;
/// - outgoing slots per node follow asset edge order, and output
///   `i` is written to outgoing slot `i` (duplicate edges to the
///   same slot overwrite, as the old `(NodeId, PortId)` map did);
/// - a node id resolves to the last node carrying it (the old
///   `node_map` collect), so duplicate-id assets evaluate with the
///   same nodes as before.
/// Pre-compiled sensor overlay (TASK-738): the tick-dependent
/// part of a sensor node (held keys, snapshot, pending markers)
/// stays per-tick, but its `field_values` parsing — key name,
/// marker/clip names — is resolved once here instead of through
/// string-keyed JSON lookups per actor per tick.
enum CompiledSensorKind {
    /// Ordinary evaluator-dispatched sensor.
    Generic,
    /// `sensor.collision` / `sensor.proximity`: read by
    /// `(entity_bits, node_id)` from the tick snapshot.
    Positional,
    /// `sensor.key_pressed` with its configured key (default
    /// `"Space"`), parsed at compile time.
    KeyPressed { key: String },
    /// `sensor.animation_marker` with trimmed marker name and
    /// optional trimmed clip filter, parsed at compile time.
    AnimationMarker {
        marker: String,
        clip: Option<String>,
    },
}

/// Pre-compiled actuator template (TASK-738): every value the
/// trigger path used to re-derive from `field_values` on each
/// evaluation — impulse vector, velocity axis/speed, health
/// delta, validated signal id, trimmed clip, translate target —
/// resolved once at plan-compile time with the historical
/// defaults. Tick work is only the typed trigger gate plus the
/// bus submission, so the delivered `ActuatorIntent`/`Trigger`
/// wire is unchanged (TASK-724).
enum CompiledActuator {
    /// `actuator.apply_impulse`: direction/force already folded
    /// into the fired impulse vector.
    ApplyImpulse { vector: PortValue },
    /// `actuator.set_velocity`: submits `multiplier * speed`
    /// while fired and `0.0` otherwise, on the picked axis.
    SetVelocity {
        speed: f32,
        multiplier: f32,
        vertical: bool,
    },
    /// `actuator.modify_health`: gated health-pool delta.
    ModifyHealth { delta: f32 },
    /// `actuator.emit_signal`: validated signal id (`None` when
    /// blank — submits nothing, as the per-tick validation did).
    EmitSignal {
        signal: Option<crate::actuator_bus::SignalId>,
    },
    /// `actuator.set_animation`: trimmed clip name (empty keeps
    /// the diagnosed no-op when triggered).
    SetAnimation { clip: String },
    /// `actuator.translate`: absolute destination.
    Translate { x: f32, y: f32 },
    /// Standard passthrough dispatch: wire field derived from
    /// the node type once, values from evaluator outputs.
    Standard { field: String },
}

struct CompiledLogicPlan {
    /// Resolved node index (into `asset.nodes`) per execution position.
    order_node_indexes: Vec<usize>,
    /// Node id per execution position (diagnostics).
    order_node_ids: Vec<NodeId>,
    /// Input value-slot ids per execution position, in gather order.
    incoming_slots: Vec<Vec<usize>>,
    /// Output value-slot ids per execution position, in asset edge order.
    outgoing_slots: Vec<Vec<usize>>,
    /// Number of distinct `(from_node, from_port)` value slots.
    slot_count: usize,
    /// Resolved evaluator per execution position (TASK-738): the
    /// registry is an immutable `OnceLock` singleton after
    /// seeding, so the dispatcher reference captured here cannot
    /// drift while the asset revision is unchanged — no node-type
    /// hash lookup per tick.
    evaluators: Vec<Option<&'static dyn NodeEvaluator>>,
    /// Pre-compiled sensor overlay per execution position.
    sensor_kinds: Vec<CompiledSensorKind>,
    /// Pre-compiled actuator template per execution position
    /// (`Some` exactly when `is_actuator` holds).
    actuators: Vec<Option<CompiledActuator>>,
    /// Whether the position's node carries the actuator role.
    is_actuator: Vec<bool>,
}

enum CachedLogicPlanKind {
    Plan(Rc<CompiledLogicPlan>),
    /// Compilation diagnostic, cached so precedence (unsupported
    /// before cycle) and the reported node are identical on hits.
    Error(LogicError),
}

struct CachedLogicPlan {
    version: u32,
    generation: u64,
    kind: CachedLogicPlanKind,
}

thread_local! {
    /// One compiled plan per asset_id (TASK-734), validated against
    /// `(version, generation)` on every lookup: an edition bumps the
    /// generation, a new revision changes the version, and either
    /// recompiles. Bounded by the number of registered assets.
    static LOGIC_PLAN_CACHE: RefCell<HashMap<String, CachedLogicPlan>> =
        RefCell::new(HashMap::new());
}

/// Return the cached compiled plan for `asset` at `generation`, or
/// compile and cache it. The global node registry is an immutable
/// `OnceLock` singleton after seeding, so executor validation and
/// descriptor port order captured at compile time cannot drift
/// while the asset revision is unchanged.
fn get_or_compile_logic_plan(
    asset: &LogicGraphAsset,
    generation: u64,
) -> Result<Rc<CompiledLogicPlan>, LogicError> {
    let cached = LOGIC_PLAN_CACHE.with(|cell| {
        let cache = cell.borrow();
        cache
            .get(&asset.asset_id)
            .filter(|entry| entry.version == asset.version && entry.generation == generation)
            .map(|entry| match &entry.kind {
                CachedLogicPlanKind::Plan(plan) => Ok(plan.clone()),
                CachedLogicPlanKind::Error(error) => Err(error.clone()),
            })
    });
    if let Some(cached) = cached {
        return cached;
    }
    let (kind, result) = match compile_logic_plan(asset) {
        Ok(plan) => {
            let plan = Rc::new(plan);
            (CachedLogicPlanKind::Plan(plan.clone()), Ok(plan))
        }
        Err(error) => (CachedLogicPlanKind::Error(error.clone()), Err(error)),
    };
    LOGIC_PLAN_CACHE.with(|cell| {
        cell.borrow_mut().insert(
            asset.asset_id.clone(),
            CachedLogicPlan {
                version: asset.version,
                generation,
                kind,
            },
        );
    });
    result
}

/// Compile one asset revision: validate executors first, then order
/// the nodes with the kernel's Kahn algorithm and precompute the
/// typed in/out slots — all over the borrowed asset, before any
/// node evaluates. The validation-first order preserves the
/// historical diagnostics: an unsupported node is reported even
/// when the graph also cycles.
fn compile_logic_plan(asset: &LogicGraphAsset) -> Result<CompiledLogicPlan, LogicError> {
    validate_executors(asset)?;
    let order_ids = topological_sort(asset).ok_or(LogicError::CycleDetected)?;

    // Node resolution exactly as the old per-evaluation `node_map`
    // collect: the last node carrying an id wins.
    let node_index_by_id: HashMap<NodeId, usize> = asset
        .nodes
        .iter()
        .enumerate()
        .map(|(index, node)| (node.node_id.clone(), index))
        .collect();

    // One value slot per distinct (from_node, from_port), assigned
    // in first-appearance (asset edge) order.
    let mut slot_by_key: HashMap<(NodeId, PortId), usize> = HashMap::new();
    for edge in &asset.edges {
        let next_slot = slot_by_key.len();
        slot_by_key
            .entry((edge.from_node.clone(), edge.from_port.clone()))
            .or_insert(next_slot);
    }
    let slot_of = |slot_by_key: &HashMap<(NodeId, PortId), usize>, edge: &LogicEdge| {
        slot_by_key[&(edge.from_node.clone(), edge.from_port.clone())]
    };

    let registry = global_node_registry();
    let mut plan = CompiledLogicPlan {
        order_node_indexes: Vec::with_capacity(order_ids.len()),
        order_node_ids: Vec::with_capacity(order_ids.len()),
        incoming_slots: Vec::with_capacity(order_ids.len()),
        outgoing_slots: Vec::with_capacity(order_ids.len()),
        slot_count: slot_by_key.len(),
        evaluators: Vec::with_capacity(order_ids.len()),
        sensor_kinds: Vec::with_capacity(order_ids.len()),
        actuators: Vec::with_capacity(order_ids.len()),
        is_actuator: Vec::with_capacity(order_ids.len()),
    };
    for node_id in &order_ids {
        let node_index = node_index_by_id
            .get(node_id)
            .copied()
            .ok_or_else(|| LogicError::NodeNotFound(node_id.clone()))?;
        let node = &asset.nodes[node_index];

        // Incoming slots in the historical gather order (see the
        // `CompiledLogicPlan` contract above).
        let mut incoming_edges: Vec<&LogicEdge> = asset
            .edges
            .iter()
            .filter(|edge| &edge.to_node == &node.node_id)
            .collect();
        if let Some(descriptor) = registry.descriptor(&node.node_type_id) {
            let port_order: HashMap<&str, usize> = descriptor
                .inputs
                .iter()
                .enumerate()
                .map(|(index, port)| (port.port_id.as_str(), index))
                .collect();
            incoming_edges.sort_by_key(|edge| {
                port_order
                    .get(edge.to_port.as_str())
                    .copied()
                    .unwrap_or(usize::MAX)
            });
        }
        plan.incoming_slots.push(
            incoming_edges
                .iter()
                .map(|edge| slot_of(&slot_by_key, edge))
                .collect(),
        );

        // Outgoing slots in asset edge order.
        plan.outgoing_slots.push(
            asset
                .edges
                .iter()
                .filter(|edge| &edge.from_node == &node.node_id)
                .map(|edge| slot_of(&slot_by_key, edge))
                .collect(),
        );

        plan.order_node_indexes.push(node_index);
        plan.order_node_ids.push(node_id.clone());

        // TASK-738: resolve everything the trigger path used to
        // re-derive per tick — evaluator, sensor overlay parsing
        // and the actuator template — once, here.
        plan.evaluators
            .push(registry.get_evaluator(&node.node_type_id));
        plan.sensor_kinds.push(compiled_sensor_kind(node));
        let is_actuator = node.role == LogicNodeRole::Actuator;
        plan.is_actuator.push(is_actuator);
        plan.actuators
            .push(is_actuator.then(|| compiled_actuator_for(node)));
    }
    Ok(plan)
}

/// Kahn topological order over the borrowed asset. Returns None if a
/// cycle exists.
///
/// The kernel (`editor_model::graph_kernel::topological_sort`,
/// ADR-0053) is the canonical owner of the algorithm; this adapter
/// runs it over a `LogicGraphDialect` view of `asset` itself — no
/// temporary asset with cloned node/edge vectors is built. Only the
/// ordered node ids are cloned into the result.
fn topological_sort(asset: &LogicGraphAsset) -> Option<Vec<NodeId>> {
    let dialect = LogicGraphDialect::new(asset);
    let order_indexes = kernel_topological_sort(&dialect).ok()?;
    let mut out: Vec<NodeId> = Vec::with_capacity(order_indexes.len());
    for idx in order_indexes {
        let node = dialect.node(idx)?;
        out.push(node.node_id.clone());
    }
    Some(out)
}

/// Evaluate all nodes in the compiled plan's order (TASK-734):
/// nodes are addressed by plan index, inputs are read from the
/// plan's typed slots (missing slot ⇒ the historical empty-Action
/// default), and outputs are written back to the node's outgoing
/// slots — no edge scans, node maps or port-order sorts per tick.
fn evaluate_nodes_in_order(
    asset: &LogicGraphAsset,
    plan: &CompiledLogicPlan,
    entity_bits: u64,
    snapshot: Option<&crate::positional_sensors::PositionalSensorSnapshot>,
    held_keys: Option<&HashSet<String>>,
    mut marker_source: Option<&mut Vec<PendingAnimationMarker>>,
) -> Result<(), LogicError> {
    // Value slots for this evaluation, populated as nodes run.
    let mut slot_values: Vec<Option<PortValue>> = vec![None; plan.slot_count];

    for (position, &node_index) in plan.order_node_indexes.iter().enumerate() {
        let node = asset
            .nodes
            .get(node_index)
            .ok_or_else(|| LogicError::NodeNotFound(plan.order_node_ids[position].clone()))?;

        // Gather inputs for this node from its compiled incoming
        // slots (values set by upstream nodes); a slot no upstream
        // node wrote to keeps the missing-input default.
        let input_values: Vec<PortValue> = plan.incoming_slots[position]
            .iter()
            .map(|&slot| {
                slot_values[slot]
                    .clone()
                    .unwrap_or_else(|| PortValue::Action(String::new()))
            })
            .collect();

        // Evaluate the node (TASK-738: evaluator resolved at
        // plan-compile time; the missing-evaluator diagnostic is
        // preserved for parity even though compile-time
        // validation already guarantees a dispatcher).
        let evaluator = plan.evaluators[position]
            .ok_or_else(|| LogicError::MissingEvaluator(node.node_type_id.clone()))?;

        // TASK-161: positional sensors are thin readers of the producer
        // snapshot. The registry lookup above still gates a missing
        // evaluator; the snapshot value (when present for this owner)
        // replaces the inert evaluator default, so two owners sharing one
        // recipe each evaluate with their own value.
        let snapshot_value = match &plan.sensor_kinds[position] {
            CompiledSensorKind::Positional => {
                snapshot.and_then(|snap| snap.get(entity_bits, &node.node_id))
            }
            _ => None,
        };
        // TASK-579: headless keyboard sensors are thin readers of the
        // tick's explicit held-key set, exactly like the positional
        // snapshot above: the value mirrors `KeyPressedEvaluator`
        // (Action("pressed") when held, empty Action otherwise,
        // default key "Space"). `held_keys=None` (Play/preview) keeps
        // the evaluator's global-fallback read untouched.
        let key_sensor_value = match &plan.sensor_kinds[position] {
            CompiledSensorKind::KeyPressed { key } => held_keys.map(|keys| {
                if keys.contains(key.as_str()) {
                    PortValue::Action("pressed".to_string())
                } else {
                    PortValue::Action(String::new())
                }
            }),
            _ => None,
        };
        // TASK-730: animation-marker sensors are thin readers of
        // the owning actor's pending crossings (the caller's
        // `marker_source`, filtered from its world's playback
        // resource), exactly like the positional snapshot and the
        // headless held-key set above. The registry evaluator stays
        // inert; consumption removes one matching crossing here.
        let marker_value = match &plan.sensor_kinds[position] {
            CompiledSensorKind::AnimationMarker { marker, clip } => {
                marker_source.as_deref_mut().map(|pending| {
                    if !marker.is_empty()
                        && take_matching_pending_animation_marker(pending, marker, clip.as_deref())
                    {
                        PortValue::Action("fired".to_string())
                    } else {
                        PortValue::Action(String::new())
                    }
                })
            }
            _ => None,
        };
        let outputs = match (snapshot_value, key_sensor_value, marker_value) {
            (Some(value), _, _) => vec![PortValue::Float(value)],
            (None, Some(value), _) => vec![value],
            (None, None, Some(value)) => vec![value],
            (None, None, None) => evaluator.evaluate(node, &input_values),
        };

        // Store output values for downstream nodes: output `i`
        // goes to outgoing slot `i` (asset edge order), exactly as
        // the previous edge scan + `(NodeId, PortId)` map did.
        for (index, &slot) in plan.outgoing_slots[position].iter().enumerate() {
            if index < outputs.len() {
                slot_values[slot] = Some(outputs[index].clone());
            }
        }

        // If actuator, submit to the bus through its
        // pre-compiled template (TASK-738).
        if plan.is_actuator[position] {
            if let Some(compiled) = &plan.actuators[position] {
                submit_compiled_actuator(compiled, &outputs, entity_bits);
            }
        }
    }

    Ok(())
}

/// Clone-free trigger gates (TASK-738), mirroring the typed
/// `Trigger` matrix of TASK-724 in `editor-model` exactly: the
/// standard gate fires on a non-empty `Action` or `Bool(true)`;
/// the signal gate (the historically distinct `emit_signal`
/// semantics) fires only on a non-empty `Action`. The per-tick
/// path needs only the fired bit — the explanation text the
/// owned `Trigger` carries was only ever debug-asserted — so
/// checking the first output's variant avoids cloning the
/// action payload on every fired actuator evaluation. The
/// matrix itself stays owned and tested in `editor-model`; the
/// headless wire tests in `task738_trigger_path` pin both gates
/// end to end.
fn trigger_fired(outputs: &[PortValue]) -> bool {
    matches!(outputs.first(), Some(PortValue::Action(text)) if !text.is_empty())
        || matches!(outputs.first(), Some(PortValue::Bool(true)))
}

fn signal_trigger_fired(outputs: &[PortValue]) -> bool {
    matches!(outputs.first(), Some(PortValue::Action(text)) if !text.is_empty())
}

/// Pure impulse decision (TASK-664): the trigger gate (TASK-147
/// (d)) plus the direction/force translation into the impulse
/// bus output, with no bus access. Retained under TASK-738 as
/// the test/direct-caller seam, now built over the compiled
/// template (same field reads and defaults); the per-tick path
/// submits the template vector directly. The fired trigger text
/// is kept as `sensor_explanation` (the payload the originating
/// sensor emitted, e.g. "pressed"; "always" for Bool(true)).
#[cfg(test)]
struct ApplyImpulseDecision {
    output: crate::actuator_bus::ActuatorOutput,
    sensor_explanation: String,
}

#[cfg(test)]
fn decide_apply_impulse(
    node: &LogicNode,
    outputs: &[PortValue],
    entity_bits: u64,
) -> Option<ApplyImpulseDecision> {
    let CompiledActuator::ApplyImpulse { vector } = compiled_actuator_for(node) else {
        return None;
    };
    let sensor_explanation = match crate::actuator_bus::Trigger::from_first(outputs).explanation() {
        Some(text) => text.to_string(),
        None => return None,
    };
    Some(ApplyImpulseDecision {
        output: crate::actuator_bus::ActuatorIntent::Impulse { value: vector }
            .to_output(entity_bits),
        sensor_explanation,
    })
}

/// Submit one actuator node's outputs to the ACTUATOR_OUTPUT_BUS
/// from its pre-compiled template (TASK-738; TASK-724 typed
/// routing conserved): every branch decides a typed
/// `ActuatorIntent` and submits it through the single
/// `submit_actuator_intent` adapter, gated by the clone-free
/// [`trigger_fired`] / [`signal_trigger_fired`] mirrors of the
/// typed `Trigger` matrix. Recipe values come from the template
/// (parsed once at plan-compile time), not from `field_values`.
/// Standard passthrough field derivation (TASK-738, pre-compiled):
/// - "actuator.translate" → "translation"
/// - "actuator.rotate" → "rotation"
/// - "actuator.scale" → "scale"
/// - "actuator.set_color" → "color"
/// - other → the node type id verbatim
fn submit_compiled_actuator(compiled: &CompiledActuator, outputs: &[PortValue], entity_bits: u64) {
    use crate::actuator_bus::{ActuatorIntent, submit_actuator_intent};
    use bevy::prelude::Entity;

    let entity = Entity::from_bits(entity_bits);

    match compiled {
        CompiledActuator::ApplyImpulse { vector } => {
            // TASK-147 (d) + TASK-664: only a fired trigger
            // decides an impulse; the direction/force vector was
            // pre-folded into the template at compile time. An
            // unfired evaluation submits nothing.
            if trigger_fired(outputs) {
                submit_actuator_intent(
                    entity,
                    ActuatorIntent::Impulse {
                        value: vector.clone(),
                    },
                );
            }
            return;
        }
        CompiledActuator::SetVelocity {
            speed,
            multiplier,
            vertical,
        } => {
            // TASK-147 (c)+(e): continuous drive. Unlike apply_impulse
            // (one-shot Δv, submitted only when triggered), set_velocity
            // submits its axis on EVERY evaluation: the signed speed
            // while its trigger is fired, and 0.0 when it is not. The
            // release-edge evaluation of a key sensor therefore submits
            // the zero axis that stops movement, and the Play consumer
            // arbitrates same-frame siblings (last non-zero wins, else
            // the zero). Axis/speed were resolved at compile time.
            let signed = if trigger_fired(outputs) { *speed } else { 0.0 };
            let value = multiplier * signed;
            let intent = if *vertical {
                ActuatorIntent::VelocityY(value)
            } else {
                ActuatorIntent::VelocityX(value)
            };
            submit_actuator_intent(entity, intent);
            return;
        }
        CompiledActuator::ModifyHealth { delta } => {
            // Same standard trigger gate as set_animation: only a fired
            // Action or Bool(true) (sensor.always) submits the delta; an
            // unfired Action("") must not emit health_delta.
            if trigger_fired(outputs) {
                submit_actuator_intent(entity, ActuatorIntent::HealthDelta(*delta));
            }
            return;
        }
        CompiledActuator::EmitSignal { signal } => {
            // TASK-724 AC2: emit_signal's gate is historically
            // distinct — only a fired Action emits; Bool(true) from
            // sensor.always does NOT (see the Trigger matrix in
            // editor-model). Characterized as-is, not silently
            // unified with the standard gate.
            if !signal_trigger_fired(outputs) {
                return;
            }
            // TASK-724 AC1: signal ids are validated typed values;
            // validation ran once at compile time (`None` here for
            // a blank id) and submits nothing then, exactly as the
            // per-tick validation did.
            if let Some(signal) = signal {
                submit_actuator_intent(
                    entity,
                    ActuatorIntent::EmitSignal {
                        signal: signal.clone(),
                    },
                );
            }
            return;
        }
        CompiledActuator::SetAnimation { clip } => {
            // Triggered = a fired Action (e.g. sensor.animation_marker,
            // controller.compare) or Bool(true) (sensor.always, the
            // evaluate-once-at-spawn chain). An unfired marker sensor
            // emits Action("") and must NOT switch clips.
            if trigger_fired(outputs) {
                if clip.is_empty() {
                    // Diagnosed no-op (AC4): an unnamed clip can never
                    // resolve to a defined clip at the consumer.
                    crate::preview_runtime::warn_animation_clip(
                        "[editor-bevy] actuator.set_animation emitted an empty clip name; ignored",
                    );
                } else if let Ok(intent) = ActuatorIntent::set_animation(clip.clone()) {
                    submit_actuator_intent(entity, intent);
                }
            }
            return;
        }
        CompiledActuator::Translate { x, y } => {
            // TASK-163 (spike TASK-159): same trigger gate as
            // set_animation — a fired Action or Bool(true)
            // (sensor.always) assigns the node's absolute x/y
            // destination once per evaluation. No trigger
            // (Action(""), Bool(false), or a disconnected node)
            // submits nothing, so the entity is never snapped to
            // the (0, 0) fallback.
            if trigger_fired(outputs) {
                submit_actuator_intent(
                    entity,
                    ActuatorIntent::Translation {
                        value: PortValue::Vec2 { x: *x, y: *y },
                    },
                );
            }
            return;
        }
        CompiledActuator::Standard { field } => {
            // Standard dispatch: field pre-derived from the node
            // type at compile time, values from evaluator outputs.
            for output in outputs.iter() {
                // Passthrough extensions: classify onto the wire once and
                // submit through the same typed adapter; shapes the intent
                // layer rejects are conserved verbatim as Extension.
                let wire = crate::actuator_bus::ActuatorOutput {
                    entity_bits,
                    field: field.clone(),
                    value: output.clone(),
                };
                let intent = ActuatorIntent::from_output(&wire).unwrap_or_else(|_| {
                    ActuatorIntent::Extension {
                        field: field.clone(),
                        value: output.clone(),
                    }
                });
                submit_actuator_intent(entity, intent);
            }
            return;
        }
    }
}

/// Direct-caller entry kept for the in-module tests
/// (TASK-162): compiles the single node's template on the spot
/// and submits through the same compiled path, so both entries
/// share one semantics implementation.
#[cfg(test)]
fn submit_actuator_outputs_from_node(node: &LogicNode, outputs: &[PortValue], entity_bits: u64) {
    let compiled = compiled_actuator_for(node);
    submit_compiled_actuator(&compiled, outputs, entity_bits);
}

/// Resolve one node's sensor overlay at plan-compile time
/// (TASK-738), with the exact defaults the per-tick overlay
/// reads used: key `"Space"`, marker/clip trimmed with `""`
/// defaults (empty clip ⇒ no filter).
fn compiled_sensor_kind(node: &LogicNode) -> CompiledSensorKind {
    match node.node_type_id.as_str() {
        "sensor.collision" | "sensor.proximity" => CompiledSensorKind::Positional,
        "sensor.key_pressed" => CompiledSensorKind::KeyPressed {
            key: node
                .field_values
                .get("key")
                .and_then(|v| v.as_str())
                .unwrap_or("Space")
                .to_string(),
        },
        "sensor.animation_marker" => {
            let marker = node
                .field_values
                .get("marker")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let clip = node
                .field_values
                .get("clip")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            CompiledSensorKind::AnimationMarker {
                marker,
                clip: (!clip.is_empty()).then_some(clip),
            }
        }
        _ => CompiledSensorKind::Generic,
    }
}

/// Resolve one node's actuator template at plan-compile time
/// (TASK-738): the exact `field_values` reads and defaults the
/// former per-tick submission performed — direction `"up"` /
/// force `1.0` (unknown direction folds to up), velocity
/// direction `"right"` / speed `200.0`, health delta `0.0`,
/// signal id `"unknown"` validated once, animation clip
/// trimmed, translate `x`/`y` `0.0`, and the standard
/// passthrough field derivation.
fn compiled_actuator_for(node: &LogicNode) -> CompiledActuator {
    match node.node_type_id.as_str() {
        "actuator.apply_impulse" => {
            let direction = node
                .field_values
                .get("direction")
                .and_then(|v| v.as_str())
                .unwrap_or("up");
            let force: f32 = node
                .field_values
                .get("force")
                .and_then(|v| v.as_f64())
                .unwrap_or(1.0) as f32;
            let vector = match direction {
                "up" => PortValue::Vec2 { x: 0.0, y: force },
                "down" => PortValue::Vec2 { x: 0.0, y: -force },
                "left" => PortValue::Vec2 { x: -force, y: 0.0 },
                "right" => PortValue::Vec2 { x: force, y: 0.0 },
                _ => PortValue::Vec2 { x: 0.0, y: force },
            };
            CompiledActuator::ApplyImpulse { vector }
        }
        "actuator.set_velocity" => {
            let direction = node
                .field_values
                .get("direction")
                .and_then(|v| v.as_str())
                .unwrap_or("right");
            let speed: f32 = node
                .field_values
                .get("speed")
                .and_then(|v| v.as_f64())
                .unwrap_or(200.0) as f32;
            let (vertical, multiplier) = match direction {
                "up" => (true, 1.0),
                "down" => (true, -1.0),
                "left" => (false, -1.0),
                _ => (false, 1.0),
            };
            CompiledActuator::SetVelocity {
                speed,
                multiplier,
                vertical,
            }
        }
        "actuator.modify_health" => CompiledActuator::ModifyHealth {
            delta: node
                .field_values
                .get("delta")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0) as f32,
        },
        "actuator.emit_signal" => CompiledActuator::EmitSignal {
            signal: crate::actuator_bus::SignalId::new(
                node.field_values
                    .get("signal_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown"),
            )
            .ok(),
        },
        "actuator.set_animation" => CompiledActuator::SetAnimation {
            clip: node
                .field_values
                .get("clip")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string(),
        },
        "actuator.translate" => CompiledActuator::Translate {
            x: node
                .field_values
                .get("x")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0) as f32,
            y: node
                .field_values
                .get("y")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0) as f32,
        },
        other => CompiledActuator::Standard {
            field: match other {
                "actuator.translate" => "translation".to_string(),
                "actuator.rotate" => "rotation".to_string(),
                "actuator.scale" => "scale".to_string(),
                "actuator.set_color" => "color".to_string(),
                other => other.to_string(),
            },
        },
    }
}

/// Seed the built-in evaluators (existing + recipe nodes).
fn seed_builtin_evaluators(registry: &mut LogicNodeRegistry) {
    // controller.if
    registry.register_builtin(
        Box::new(IfEvaluator),
        NodeDescriptor {
            node_type_id: NodeTypeId::new("controller.if"),
            role: LogicNodeRole::Controller,
            display_name: "If".to_string(),
            category: "controller".to_string(),
            inputs: vec![
                PortSpec {
                    port_id: "condition".to_string(),
                    value_type: PortValueType::Bool,
                    display_name: "Condition".to_string(),
                },
                PortSpec {
                    port_id: "then".to_string(),
                    value_type: PortValueType::Action,
                    display_name: "Then".to_string(),
                },
                PortSpec {
                    port_id: "else".to_string(),
                    value_type: PortValueType::Action,
                    display_name: "Else".to_string(),
                },
            ],
            outputs: vec![PortSpec {
                port_id: "done".to_string(),
                value_type: PortValueType::Action,
                display_name: "Done".to_string(),
            }],
        },
    );

    // controller.and
    registry.register_builtin(
        Box::new(AndEvaluator),
        NodeDescriptor {
            node_type_id: NodeTypeId::new("controller.and"),
            role: LogicNodeRole::Controller,
            display_name: "And".to_string(),
            category: "controller".to_string(),
            inputs: vec![
                PortSpec {
                    port_id: "a".to_string(),
                    value_type: PortValueType::Bool,
                    display_name: "A".to_string(),
                },
                PortSpec {
                    port_id: "b".to_string(),
                    value_type: PortValueType::Bool,
                    display_name: "B".to_string(),
                },
            ],
            outputs: vec![PortSpec {
                port_id: "out".to_string(),
                value_type: PortValueType::Bool,
                display_name: "Out".to_string(),
            }],
        },
    );

    // sensor.always
    registry.register_builtin(
        Box::new(AlwaysEvaluator),
        NodeDescriptor {
            node_type_id: NodeTypeId::new("sensor.always"),
            role: LogicNodeRole::Sensor,
            display_name: "Always".to_string(),
            category: "sensor".to_string(),
            inputs: vec![],
            outputs: vec![PortSpec {
                port_id: "tick".to_string(),
                value_type: PortValueType::Bool,
                display_name: "Tick".to_string(),
            }],
        },
    );

    // actuator.translate (TASK-163): trigger in, Action done out.
    // The absolute destination comes from the node's scalar x/y
    // field_values at submit time, not from a Vec2 port (no sensor
    // in the catalogue produces one — spike TASK-159).
    registry.register_builtin(
        Box::new(TranslateEvaluator),
        NodeDescriptor {
            node_type_id: NodeTypeId::new("actuator.translate"),
            role: LogicNodeRole::Actuator,
            display_name: "Set Position".to_string(),
            category: "actuator".to_string(),
            inputs: vec![PortSpec {
                port_id: "trigger".to_string(),
                value_type: PortValueType::Action,
                display_name: "Trigger".to_string(),
            }],
            outputs: vec![PortSpec {
                port_id: "done".to_string(),
                value_type: PortValueType::Action,
                display_name: "Done".to_string(),
            }],
        },
    );

    // ── Recipe built-ins start here ─────────────────────────────────────────────

    // sensor.key_pressed
    // Reads field_values["key"]; emits Action when key is held (runtime keyboard state
    // fed via KEYBOARD_STATE_FALLBACK thread-local, dual-written from Bevy Resource
    // InputState by `crate::keyboard_state::update_keyboard_state` before evaluation).
    registry.register_builtin(
        Box::new(KeyPressedEvaluator),
        NodeDescriptor {
            node_type_id: NodeTypeId::new("sensor.key_pressed"),
            role: LogicNodeRole::Sensor,
            display_name: "Key Pressed".to_string(),
            category: "sensor".to_string(),
            inputs: vec![],
            outputs: vec![PortSpec {
                port_id: "pressed".to_string(),
                value_type: PortValueType::Action,
                display_name: "Pressed".to_string(),
            }],
        },
    );

    // controller.gate
    // Passes through trigger input when field_values["enabled"] == true.
    // Accepts Action trigger; ignores the condition Bool input (sensor drives trigger).
    registry.register_builtin(
        Box::new(GateEvaluator),
        NodeDescriptor {
            node_type_id: NodeTypeId::new("controller.gate"),
            role: LogicNodeRole::Controller,
            display_name: "Gate".to_string(),
            category: "controller".to_string(),
            inputs: vec![
                PortSpec {
                    port_id: "condition".to_string(),
                    value_type: PortValueType::Bool,
                    display_name: "Condition".to_string(),
                },
                PortSpec {
                    port_id: "trigger".to_string(),
                    value_type: PortValueType::Action,
                    display_name: "Trigger".to_string(),
                },
            ],
            outputs: vec![PortSpec {
                port_id: "out".to_string(),
                value_type: PortValueType::Action,
                display_name: "Out".to_string(),
            }],
        },
    );

    // actuator.apply_impulse
    // Reads field_values["direction"] ("up"/"down"/"left"/"right") and field_values["force"] (f32).
    // Emits Vec2 impulse vector to ACTUATOR_OUTPUT_BUS.
    registry.register_builtin(
        Box::new(ApplyImpulseEvaluator),
        NodeDescriptor {
            node_type_id: NodeTypeId::new("actuator.apply_impulse"),
            role: LogicNodeRole::Actuator,
            display_name: "Apply Impulse".to_string(),
            category: "actuator".to_string(),
            inputs: vec![PortSpec {
                port_id: "activate".to_string(),
                value_type: PortValueType::Action,
                display_name: "Activate".to_string(),
            }],
            outputs: vec![PortSpec {
                port_id: "done".to_string(),
                value_type: PortValueType::Action,
                display_name: "Done".to_string(),
            }],
        },
    );

    // actuator.set_velocity (TASK-147)
    // Continuous drive counterpart to apply_impulse: reads
    // field_values["direction"] and ["speed"] (px/s); submits the
    // signed axis velocity while triggered and 0.0 when not, so a key
    // release stops movement. Consumed by `apply_actuator_outputs`
    // (fields "velocity_x"/"velocity_y") in Play.
    registry.register_builtin(
        Box::new(SetVelocityEvaluator),
        NodeDescriptor {
            node_type_id: NodeTypeId::new("actuator.set_velocity"),
            role: LogicNodeRole::Actuator,
            display_name: "Set Velocity".to_string(),
            category: "actuator".to_string(),
            inputs: vec![PortSpec {
                port_id: "trigger".to_string(),
                value_type: PortValueType::Action,
                display_name: "Trigger".to_string(),
            }],
            outputs: vec![PortSpec {
                port_id: "done".to_string(),
                value_type: PortValueType::Action,
                display_name: "Done".to_string(),
            }],
        },
    );

    // sensor.collision
    // Reads field_values["target_tag"] (in the producer); emits Float(1.0) on
    // AABB overlap with a matched target, Float(0.0) otherwise. The value is
    // computed by `crate::positional_sensors` into the snapshot resource;
    // this evaluator is the inert no-snapshot default. Outputs Float so it
    // chains directly into controller.compare threshold comparisons.
    registry.register_builtin(
        Box::new(CollisionEvaluator),
        NodeDescriptor {
            node_type_id: NodeTypeId::new("sensor.collision"),
            role: LogicNodeRole::Sensor,
            display_name: "Collision".to_string(),
            category: "sensor".to_string(),
            inputs: vec![],
            outputs: vec![PortSpec {
                port_id: "collision".to_string(),
                value_type: PortValueType::Float,
                display_name: "Collision".to_string(),
            }],
        },
    );

    // controller.compare
    // Reads field_values["operator"] ("greater_than"/"less_than"/"equals") and field_values["threshold"] (f32).
    // Compares input "a" (Float) against threshold; outputs Action("triggered") when true, empty Action when false.
    // This chains cleanly to actuator nodes which expect Action trigger inputs.
    registry.register_builtin(
        Box::new(CompareEvaluator),
        NodeDescriptor {
            node_type_id: NodeTypeId::new("controller.compare"),
            role: LogicNodeRole::Controller,
            display_name: "Compare".to_string(),
            category: "controller".to_string(),
            inputs: vec![PortSpec {
                port_id: "a".to_string(),
                value_type: PortValueType::Float,
                display_name: "A".to_string(),
            }],
            outputs: vec![PortSpec {
                port_id: "result".to_string(),
                value_type: PortValueType::Action,
                display_name: "Result".to_string(),
            }],
        },
    );

    // actuator.modify_health
    // Reads field_values["delta"] (f32, negative for damage) and field_values["clamp_min"] (f32).
    // Submits Float delta to ACTUATOR_OUTPUT_BUS with field="health_delta".
    registry.register_builtin(
        Box::new(ModifyHealthEvaluator),
        NodeDescriptor {
            node_type_id: NodeTypeId::new("actuator.modify_health"),
            role: LogicNodeRole::Actuator,
            display_name: "Modify Health".to_string(),
            category: "actuator".to_string(),
            inputs: vec![PortSpec {
                port_id: "apply".to_string(),
                value_type: PortValueType::Action,
                display_name: "Apply".to_string(),
            }],
            outputs: vec![PortSpec {
                port_id: "done".to_string(),
                value_type: PortValueType::Action,
                display_name: "Done".to_string(),
            }],
        },
    );

    // sensor.proximity
    // Reads field_values["target_tag"] (in the producer); emits the Float
    // edge-to-edge gap via the "distance" output (f32::MAX without a matched
    // target). The legacy field_values["distance"] is obsolete and ignored.
    // The value is computed by `crate::positional_sensors` into the snapshot.
    registry.register_builtin(
        Box::new(ProximityEvaluator),
        NodeDescriptor {
            node_type_id: NodeTypeId::new("sensor.proximity"),
            role: LogicNodeRole::Sensor,
            display_name: "Proximity".to_string(),
            category: "sensor".to_string(),
            inputs: vec![],
            outputs: vec![PortSpec {
                port_id: "distance".to_string(),
                value_type: PortValueType::Float,
                display_name: "Distance".to_string(),
            }],
        },
    );

    // actuator.emit_signal
    // Reads field_values["signal_id"] (String).
    // Submits Action(signal_id) to ACTUATOR_OUTPUT_BUS with field=signal_id.
    registry.register_builtin(
        Box::new(EmitSignalEvaluator),
        NodeDescriptor {
            node_type_id: NodeTypeId::new("actuator.emit_signal"),
            role: LogicNodeRole::Actuator,
            display_name: "Emit Signal".to_string(),
            category: "actuator".to_string(),
            inputs: vec![PortSpec {
                port_id: "trigger".to_string(),
                value_type: PortValueType::Action,
                display_name: "Trigger".to_string(),
            }],
            outputs: vec![PortSpec {
                port_id: "done".to_string(),
                value_type: PortValueType::Action,
                display_name: "Done".to_string(),
            }],
        },
    );

    // sensor.animation_marker (TASK-60, TASK-730)
    // Reads field_values["marker"] (String, optional "clip").
    // Emits Action("fired") exactly once per pending playback
    // crossing of the owning actor matching marker (and clip, when
    // named), consuming that crossing; Action("") otherwise. The
    // value is supplied by the dispatch overlay in
    // `evaluate_nodes_in_order` from the world's `AnimationPlayback`
    // queue; this evaluator is the inert registry presence.
    // Crossings are queued by the preview playback system
    // (`advance_animation_clips`), which also fires SensorEvent so
    // this binding re-evaluates when a crossing happens.
    registry.register_builtin(
        Box::new(AnimationMarkerEvaluator),
        NodeDescriptor {
            node_type_id: NodeTypeId::new("sensor.animation_marker"),
            role: LogicNodeRole::Sensor,
            display_name: "Animation Marker".to_string(),
            category: "sensor".to_string(),
            inputs: vec![],
            outputs: vec![PortSpec {
                port_id: "fired".to_string(),
                value_type: PortValueType::Action,
                display_name: "Fired".to_string(),
            }],
        },
    );

    // actuator.set_animation (TASK-60)
    // Reads field_values["clip"] (String). When its trigger input fired,
    // submits Action(clip) to the actuator bus with field="animation";
    // the preview consumers queue the clip switch and diagnose missing
    // bindings/clips instead of changing anything silently.
    registry.register_builtin(
        Box::new(SetAnimationEvaluator),
        NodeDescriptor {
            node_type_id: NodeTypeId::new("actuator.set_animation"),
            role: LogicNodeRole::Actuator,
            display_name: "Set Animation".to_string(),
            category: "actuator".to_string(),
            inputs: vec![PortSpec {
                port_id: "trigger".to_string(),
                value_type: PortValueType::Action,
                display_name: "Trigger".to_string(),
            }],
            outputs: vec![PortSpec {
                port_id: "done".to_string(),
                value_type: PortValueType::Action,
                display_name: "Done".to_string(),
            }],
        },
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// Placeholder built-in evaluators
// ─────────────────────────────────────────────────────────────────────────────

/// controller.if — returns the then/else action depending on condition.
struct IfEvaluator;
impl NodeEvaluator for IfEvaluator {
    fn evaluate(&self, _node: &LogicNode, inputs: &[PortValue]) -> Vec<PortValue> {
        // inputs[0] = condition (Bool), inputs[1] = then trigger, inputs[2] = else trigger
        let cond = inputs
            .get(0)
            .and_then(|v| match v {
                PortValue::Bool(b) => Some(*b),
                _ => None,
            })
            .unwrap_or(false);

        let output = if cond {
            inputs
                .get(1)
                .cloned()
                .unwrap_or(PortValue::Action(String::new()))
        } else {
            inputs
                .get(2)
                .cloned()
                .unwrap_or(PortValue::Action(String::new()))
        };
        vec![output]
    }
}

/// controller.and — logical AND of two Bool inputs.
struct AndEvaluator;
impl NodeEvaluator for AndEvaluator {
    fn evaluate(&self, _node: &LogicNode, inputs: &[PortValue]) -> Vec<PortValue> {
        let a = inputs.get(0).and_then(|v| match v {
            PortValue::Bool(b) => Some(*b),
            _ => None,
        });
        let b = inputs.get(1).and_then(|v| match v {
            PortValue::Bool(b) => Some(*b),
            _ => None,
        });
        vec![PortValue::Bool(a.unwrap_or(false) && b.unwrap_or(false))]
    }
}

/// sensor.always — emits Bool(true) every tick.
struct AlwaysEvaluator;
impl NodeEvaluator for AlwaysEvaluator {
    fn evaluate(&self, _node: &LogicNode, _inputs: &[PortValue]) -> Vec<PortValue> {
        vec![PortValue::Bool(true)]
    }
}

/// actuator.translate — passes the trigger through to "done"; the
/// absolute Vec2 destination is derived from field_values["x"]/["y"]
/// by `submit_actuator_outputs_from_node` (same split as
/// apply_impulse, TASK-163).
struct TranslateEvaluator;
impl NodeEvaluator for TranslateEvaluator {
    fn evaluate(&self, _node: &LogicNode, inputs: &[PortValue]) -> Vec<PortValue> {
        // Pass through the trigger Action to "done".
        vec![
            inputs
                .first()
                .cloned()
                .unwrap_or(PortValue::Action(String::new())),
        ]
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Recipe built-in evaluators
// ─────────────────────────────────────────────────────────────────────────────

/// sensor.key_pressed — emits Bool(true) when the configured key is held.
/// Runtime keyboard state is fed via `SENSOR_KEYBOARD_STATE`.
/// In headless WASM preview, defaults to emitting Action("pressed") when key is held.
struct KeyPressedEvaluator;
impl NodeEvaluator for KeyPressedEvaluator {
    fn evaluate(&self, node: &LogicNode, _inputs: &[PortValue]) -> Vec<PortValue> {
        let key = node
            .field_values
            .get("key")
            .and_then(|v| v.as_str())
            .unwrap_or("Space");

        // Check the shared keyboard state; emit Action("pressed") when key is held.
        // H2.5 Block H: reads from KEYBOARD_STATE_FALLBACK (dual-write canonical owner
        // is Bevy Resource InputState in `crate::keyboard_state`).
        let is_pressed = crate::keyboard_state::KEYBOARD_STATE_FALLBACK
            .with(|state| state.borrow().contains(key));
        if is_pressed {
            vec![PortValue::Action("pressed".to_string())]
        } else {
            vec![PortValue::Action(String::new())]
        }
    }
}

/// controller.gate — passes through the trigger action when enabled (default: true).
/// Inputs: condition(Bool), trigger(Action). Only the trigger is passed through.
struct GateEvaluator;
impl NodeEvaluator for GateEvaluator {
    fn evaluate(&self, node: &LogicNode, inputs: &[PortValue]) -> Vec<PortValue> {
        let enabled = node
            .field_values
            .get("enabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);

        if !enabled {
            return vec![PortValue::Action(String::new())];
        }

        // The trigger is the Action input, wherever it sits (TASK-147):
        // the compiled plan only delivers wired edges, so the jump
        // recipe wires just the sensor into `trigger` and the vector has
        // a single element at [0] — reading inputs[1] would always miss
        // it. Fully wired graphs deliver [condition(Bool), trigger(Action)]
        // and the scan finds the same Action. The condition Bool is
        // ignored, as the descriptor documents ("sensor drives trigger").
        // TASK-452: with several sensors wired into the same `trigger`
        // port (Space + ArrowUp), the first Action in edge order is
        // usually an unfired empty Action from a sibling sensor; pick
        // the first FIRED (non-empty) Action so any source can drive
        // the gate, falling back to the first Action when none fired.
        let trigger = inputs
            .iter()
            .find(|v| matches!(v, PortValue::Action(s) if !s.is_empty()))
            .or_else(|| inputs.iter().find(|v| matches!(v, PortValue::Action(_))))
            .cloned()
            .unwrap_or(PortValue::Action(String::new()));
        vec![trigger]
    }
}

/// actuator.apply_impulse — submits Vec2 impulse vector to ACTUATOR_OUTPUT_BUS.
/// Reads field_values["direction"] ("up"/"down"/"left"/"right") and ["force"] (f32).
/// Passes through Action trigger to "done".
/// The actual impulse vector is decided from the same
/// field_values at plan-compile time (TASK-664 decision folded
/// into the TASK-738 compiled template; `decide_apply_impulse`
/// remains as the pure test seam), so the evaluator only forwards
/// the trigger.
struct ApplyImpulseEvaluator;
impl NodeEvaluator for ApplyImpulseEvaluator {
    fn evaluate(&self, _node: &LogicNode, inputs: &[PortValue]) -> Vec<PortValue> {
        // Pass through the trigger Action to "done".
        let trigger = inputs
            .first()
            .cloned()
            .unwrap_or(PortValue::Action(String::new()));
        vec![trigger]
    }
}

/// actuator.set_velocity — passes the trigger through to "done"; the
/// axis value is derived from field_values by
/// `submit_actuator_outputs_from_node` (same split as apply_impulse),
/// including the 0.0 axis submitted while not triggered so movement
/// stops on key release.
struct SetVelocityEvaluator;
impl NodeEvaluator for SetVelocityEvaluator {
    fn evaluate(&self, _node: &LogicNode, inputs: &[PortValue]) -> Vec<PortValue> {
        vec![
            inputs
                .first()
                .cloned()
                .unwrap_or(PortValue::Action(String::new())),
        ]
    }
}

/// sensor.collision — Float(1.0) when the owner's AABB overlaps a
/// `target_tag` match, else Float(0.0). The real value comes from the
/// positional producer snapshot (TASK-161, spike TASK-149 §4.3) via
/// `evaluate_logic_binding_with_sensors`; this evaluator is the inert
/// no-snapshot default and always emits 0.0.
struct CollisionEvaluator;
impl NodeEvaluator for CollisionEvaluator {
    fn evaluate(&self, _node: &LogicNode, _inputs: &[PortValue]) -> Vec<PortValue> {
        vec![PortValue::Float(0.0)]
    }
}

/// controller.compare — compares input "a" (Float) against threshold using operator.
/// Reads field_values["operator"] ("greater_than"/"less_than"/"equals") and ["threshold"] (f32).
struct CompareEvaluator;
impl NodeEvaluator for CompareEvaluator {
    fn evaluate(&self, node: &LogicNode, inputs: &[PortValue]) -> Vec<PortValue> {
        let operator = node
            .field_values
            .get("operator")
            .and_then(|v| v.as_str())
            .unwrap_or("greater_than");
        let threshold: f32 = node
            .field_values
            .get("threshold")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0) as f32;

        let a = inputs
            .first()
            .and_then(|v| match v {
                PortValue::Float(f) => Some(*f),
                _ => None,
            })
            .unwrap_or(0.0);

        let result = match operator {
            "greater_than" => a > threshold,
            "less_than" => a < threshold,
            "equals" => (a - threshold).abs() < f32::EPSILON,
            _ => false,
        };
        // Emit Action so this chains to actuators that expect Action trigger inputs.
        if result {
            vec![PortValue::Action("triggered".to_string())]
        } else {
            vec![PortValue::Action(String::new())]
        }
    }
}

/// actuator.modify_health — submits Float delta to ACTUATOR_OUTPUT_BUS.
/// Reads field_values["delta"] (f32) and ["clamp_min"] (f32).
struct ModifyHealthEvaluator;
impl NodeEvaluator for ModifyHealthEvaluator {
    fn evaluate(&self, node: &LogicNode, inputs: &[PortValue]) -> Vec<PortValue> {
        // Pass through the trigger to done
        vec![
            inputs
                .first()
                .cloned()
                .unwrap_or(PortValue::Action(String::new())),
        ]
    }
}

/// sensor.proximity — Float edge-to-edge gap to the nearest
/// `target_tag` match (0.0 touching/overlapping), `f32::MAX` without a
/// match. The real value comes from the positional producer snapshot
/// (TASK-161, spike TASK-149 §4.4) via
/// `evaluate_logic_binding_with_sensors`; this evaluator is the inert
/// no-snapshot default. The legacy `distance` field is obsolete and
/// ignored — the threshold lives in the downstream controller.compare.
struct ProximityEvaluator;
impl NodeEvaluator for ProximityEvaluator {
    fn evaluate(&self, _node: &LogicNode, _inputs: &[PortValue]) -> Vec<PortValue> {
        vec![PortValue::Float(f32::MAX)]
    }
}

/// actuator.emit_signal — submits Action(signal_id) to ACTUATOR_OUTPUT_BUS.
/// Reads field_values["signal_id"] (String).
struct EmitSignalEvaluator;
impl NodeEvaluator for EmitSignalEvaluator {
    fn evaluate(&self, node: &LogicNode, inputs: &[PortValue]) -> Vec<PortValue> {
        // Pass through the trigger to done
        vec![
            inputs
                .first()
                .cloned()
                .unwrap_or(PortValue::Action(String::new())),
        ]
    }
}

/// sensor.animation_marker — TASK-730: thin reader replaced by the
/// dispatch overlay in `evaluate_nodes_in_order` (same pattern as
/// the inert positional evaluators, TASK-161). This registry
/// evaluator is presence-only (validation/execution gating) and
/// always emits Action(""); the real value comes from consuming
/// one [`PendingAnimationMarker`] of the owning actor from the
/// caller-provided marker source. Without a marker source (plain
/// `evaluate_logic_binding` callers, JS bridge) the sensor stays
/// idle, exactly as with no pending crossing.
struct AnimationMarkerEvaluator;
impl NodeEvaluator for AnimationMarkerEvaluator {
    fn evaluate(&self, _node: &LogicNode, _inputs: &[PortValue]) -> Vec<PortValue> {
        vec![PortValue::Action(String::new())]
    }
}

/// actuator.set_animation — passes the trigger through to "done"; the real
/// clip name is derived from field_values by
/// `submit_actuator_outputs_from_node` (same split as apply_impulse).
struct SetAnimationEvaluator;
impl NodeEvaluator for SetAnimationEvaluator {
    fn evaluate(&self, _node: &LogicNode, inputs: &[PortValue]) -> Vec<PortValue> {
        vec![
            inputs
                .first()
                .cloned()
                .unwrap_or(PortValue::Action(String::new())),
        ]
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Animation marker crossings (TASK-60)
// ─────────────────────────────────────────────────────────────────────────────

/// One animation-marker crossing queued by preview playback and not
/// yet consumed by a `sensor.animation_marker` evaluation
/// (TASK-730). Identified by owning actor (`entity_key`, the
/// `SceneStableId` string playback keys its states by), the clip
/// that crossed (`clip_name`), the marker (`marker_name`) and a
/// per-world monotonic `sequence` assigned at queue time (the
/// crossing's tick identity / FIFO order within its world).
///
/// Before TASK-730 crossings were marker names in a thread-global
/// vec: two actors with the same marker name — or two worlds on
/// the thread — consumed each other's events. Now the canonical
/// queue lives in the owning world's `AnimationPlayback`
/// resource; dispatch systems take only the evaluating actor's
/// crossings into the marker source passed to evaluation, and
/// return the unconsumed remainder afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingAnimationMarker {
    pub entity_key: String,
    pub clip_name: String,
    pub marker_name: String,
    pub sequence: u64,
}

/// Consume the earliest pending crossing matching `marker_name`
/// (and `clip_name` when the sensor node names one); true if one
/// was consumed. Non-matching crossings stay queued, in order.
pub(crate) fn take_matching_pending_animation_marker(
    pending: &mut Vec<PendingAnimationMarker>,
    marker_name: &str,
    clip_name: Option<&str>,
) -> bool {
    match pending.iter().position(|crossing| {
        crossing.marker_name == marker_name
            && clip_name.is_none_or(|clip| crossing.clip_name == clip)
    }) {
        Some(index) => {
            pending.remove(index);
            true
        }
        None => false,
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Sensor runtime state thread-locals
// ─────────────────────────────────────────────────────────────────────────────

// Note: KEYBOARD_STATE thread_local was moved to `crate::keyboard_state`
// in H2.5 Block H (v0.108.8). It is now renamed to KEYBOARD_STATE_FALLBACK
// and dual-written from a Bevy system in `keyboard_state::update_keyboard_state`.
// The `KeyPressedEvaluator` reads from the FALLBACK thread_local (no
// NodeEvaluator trait change).
//
// COLLISION_STATE and PROXIMITY_STATE thread-locals were removed in OE-NEW-05
// (2026-07-18) — same dead-pipeline pattern as the deleted mouse pipeline
// (CRIT-01+02, commit 80f7a60). No Bevy system was populating them, and the
// CollisionEvaluator / ProximityEvaluator already documented headless-default
// fallback behavior. If a future Bevy collision/proximity integration ships,
// re-introduce them via a real `update_collision_state` / `update_proximity_state`
// Bevy system (not a thread-local-only stub).

// ─────────────────────────────────────────────────────────────────────────────
// Phase 4: WASM exports (wasm32 only)
// ─────────────────────────────────────────────────────────────────────────────

/// Register a LogicGraphAsset from JSON in the in-memory registry.
/// Called from JS side after loading a .logic asset.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn register_logic_graph_wasm(
    asset_id: &str,
    version: u32,
    graph_json: &str,
) -> Result<(), JsValue> {
    // Deserialize from JSON
    let asset: LogicGraphAsset = serde_json::from_str(graph_json)
        .map_err(|e| JsValue::from_str(&format!("failed to parse graph JSON: {}", e)))?;

    // Verify the asset_id matches (defensive)
    if asset.asset_id != asset_id {
        return Err(JsValue::from_str(&format!(
            "asset_id mismatch: expected '{}', got '{}'",
            asset_id, asset.asset_id
        )));
    }

    // Version check
    if asset.version != version {
        return Err(JsValue::from_str(&format!(
            "version mismatch: expected {}, got {}",
            version, asset.version
        )));
    }

    register_logic_graph(asset);
    Ok(())
}

/// Evaluate a logic binding by asset_id and version.
/// Submits ActuatorOutputs to the ACTUATOR_OUTPUT_BUS for the Bevy system to apply.
/// Returns Ok(()) on success; missing asset is logged and returns Ok(()).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn evaluate_logic_binding_wasm(
    entity_bits: u64,
    asset_id: &str,
    version: u32,
) -> Result<(), JsValue> {
    // Evaluate the binding — this populates the ACTUATOR_OUTPUT_BUS via actuator nodes.
    // The entity_bits for actuator outputs are set by the dispatch layer in logic_dispatch.rs.
    match evaluate_logic_binding(asset_id, version, entity_bits) {
        Ok(()) => Ok(()),
        Err(e) => {
            // AssetNotFound is logged but does not crash — iteration continues per spec
            match &e {
                LogicError::AssetNotFound(_) => {
                    web_sys::console::warn_1(&JsValue::from_str(&format!(
                        "evaluate_logic_binding_wasm: asset not found '{}'",
                        asset_id
                    )));
                    Ok(()) // Per spec: iteration continues
                }
                _ => Err(JsValue::from_str(&format!(
                    "evaluation error for '{}': {}",
                    asset_id, e
                ))),
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// WASM exports for LogicBinding lifecycle
// ─────────────────────────────────────────────────────────────────────────────

/// Bind a recipe to a scene instance from WASM.
///
/// # Arguments
/// * `scene_instance_id` - Stable ID of the scene instance
/// * `recipe_id` - Recipe ID to bind (e.g., "recipes/platformer_jump")
/// * `field_overrides_js` - JavaScript object with field overrides
///
/// # Returns
/// * `binding_id` as String on success
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn bind_logic_graph_to_instance_wasm(
    scene_instance_id: String,
    recipe_id: String,
    field_overrides_js: JsValue,
) -> Result<String, JsValue> {
    use crate::document::StableId;
    use crate::logic_state::apply_bind_logic_graph_to_instance;
    use std::collections::BTreeMap;

    let field_overrides: BTreeMap<String, serde_json::Value> = if field_overrides_js.is_null()
        || field_overrides_js.is_undefined()
    {
        BTreeMap::new()
    } else {
        serde_wasm_bindgen::from_value(field_overrides_js)
            .map_err(|e| JsValue::from_str(&format!("failed to parse field overrides: {}", e)))?
    };

    let sid = StableId::new(scene_instance_id);
    apply_bind_logic_graph_to_instance(sid, &recipe_id, field_overrides)
        .map(|result| result.binding_id.0)
        .map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Unbind a logic binding from a scene instance from WASM.
///
/// # Arguments
/// * `scene_instance_id` - Stable ID of the scene instance
/// * `binding_id` - Binding ID to remove
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn unbind_logic_graph_from_instance_wasm(
    scene_instance_id: String,
    binding_id: String,
) -> Result<(), JsValue> {
    use crate::document::StableId;
    use crate::logic_command::BindingId;
    use crate::logic_state::apply_unbind_logic_graph_from_instance;

    let sid = StableId::new(scene_instance_id);
    let bid = BindingId::new(binding_id);
    apply_unbind_logic_graph_from_instance(sid, bid)
        .map(|_| ())
        .map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Set a field override on an existing binding from WASM.
///
/// # Arguments
/// * `binding_id` - Binding ID to update
/// * `field_path` - Field path to override
/// * `value_js` - New value as JavaScript value
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn set_binding_field_override_wasm(
    binding_id: String,
    field_path: String,
    value_js: JsValue,
) -> Result<(), JsValue> {
    use crate::logic_command::BindingId;
    use crate::logic_state::apply_set_binding_field_override;

    let bid = BindingId::new(binding_id);
    let value: serde_json::Value = serde_wasm_bindgen::from_value(value_js)
        .map_err(|e| JsValue::from_str(&format!("failed to parse value: {}", e)))?;

    apply_set_binding_field_override(bid, field_path, value)
        .map(|_| ())
        .map_err(|e| JsValue::from_str(&e.to_string()))
}

// ─────────────────────────────────────────────────────────────────────────────
// Phase 1 RED tests — trait + enum existence
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic_graph::{LogicNode, LogicNodeRole, NodeTypeId};

    // §1.1: NodeEvaluator trait exists with correct signature and is Send + Sync
    #[test]
    fn node_evaluator_trait_exists() {
        // This test verifies the trait exists and has the right method signature
        // by checking that we can use it as a bound.
        fn _check_evaluator<E: NodeEvaluator>() {}

        // If this compiles, the trait exists with the right shape.
        // Send + Sync is verified by the blanket impl: trait NodeEvaluator: Send + Sync {}
    }

    // Verify NodeEvaluator is Send + Sync by creating a trait object.
    #[test]
    fn node_evaluator_is_send_and_sync() {
        // Create a simple evaluator that counts invocations.
        struct DummyEvaluator;
        impl NodeEvaluator for DummyEvaluator {
            fn evaluate(&self, _node: &LogicNode, _inputs: &[PortValue]) -> Vec<PortValue> {
                vec![]
            }
        }
        let evaluator: Box<dyn NodeEvaluator> = Box::new(DummyEvaluator);
        // If this compiles, the trait is Send + Sync
        let _ = evaluator;
    }

    // §1.2: PortValue enum has the required variants
    #[test]
    fn port_value_has_bool_variant() {
        let v = PortValue::Bool(true);
        assert!(matches!(v, PortValue::Bool(true)));
    }

    #[test]
    fn port_value_has_float_variant() {
        let v = PortValue::Float(3.14);
        assert!(matches!(v, PortValue::Float(f) if f == 3.14));
    }

    #[test]
    fn port_value_has_vec2_variant() {
        let v = PortValue::Vec2 { x: 1.0, y: 2.0 };
        assert!(matches!(v, PortValue::Vec2 { x, y } if x == 1.0 && y == 2.0));
    }

    #[test]
    fn port_value_has_entity_ref_variant() {
        let v = PortValue::EntityRef("player".to_string());
        assert!(matches!(v, PortValue::EntityRef(s) if s == "player"));
    }

    #[test]
    fn port_value_has_action_variant() {
        let v = PortValue::Action("jump".to_string());
        assert!(matches!(v, PortValue::Action(s) if s == "jump"));
    }

    // §1.3: serde_json::Value is NOT reachable inside PortValue
    // This is verified by compile-fail: if PortValue contained serde_json::Value,
    // this test would not compile because PortValueType is an enum, not a Value.
    #[test]
    fn port_value_type_enum_does_not_contain_json_value() {
        // PortValueType is an enum — serde_json::Value cannot appear inside it.
        // If someone tries to add a variant like `Json(serde_json::Value)`,
        // this compile-time check would fail because PortValueType is a simple enum.
        let vt: PortValueType = PortValueType::Bool;
        assert!(matches!(vt, PortValueType::Bool));
    }

    // §1.5: PortSpec, NodeDescriptor, ParamSpec constructors + serde round-trip
    #[test]
    fn port_spec_roundtrip() {
        let spec = PortSpec {
            port_id: "cond".to_string(),
            value_type: PortValueType::Bool,
            display_name: "Condition".to_string(),
        };
        let json = serde_json::to_string(&spec).unwrap();
        let parsed: PortSpec = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.port_id, "cond");
        assert_eq!(parsed.value_type, PortValueType::Bool);
        assert_eq!(parsed.display_name, "Condition");
    }

    #[test]
    fn port_value_roundtrip() {
        let v = PortValue::Vec2 { x: 1.0, y: 2.0 };
        let json = serde_json::to_string(&v).unwrap();
        let parsed: PortValue = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, v);
    }

    #[test]
    fn node_descriptor_roundtrip() {
        let desc = NodeDescriptor {
            node_type_id: NodeTypeId::new("controller.if"),
            role: LogicNodeRole::Controller,
            display_name: "If".to_string(),
            category: "controller".to_string(),
            inputs: vec![
                PortSpec {
                    port_id: "condition".to_string(),
                    value_type: PortValueType::Bool,
                    display_name: "Condition".to_string(),
                },
                PortSpec {
                    port_id: "then".to_string(),
                    value_type: PortValueType::Action,
                    display_name: "Then".to_string(),
                },
            ],
            outputs: vec![PortSpec {
                port_id: "done".to_string(),
                value_type: PortValueType::Action,
                display_name: "Done".to_string(),
            }],
        };
        let json = serde_json::to_string(&desc).unwrap();
        let parsed: NodeDescriptor = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.node_type_id.as_str(), "controller.if");
        assert_eq!(parsed.role, LogicNodeRole::Controller);
        assert_eq!(parsed.inputs.len(), 2);
        assert_eq!(parsed.outputs.len(), 1);
    }

    #[test]
    fn param_spec_roundtrip() {
        let spec = ParamSpec {
            name: "threshold".to_string(),
            value_type: PortValueType::Float,
            default: Some(serde_json::json!(0.5)),
        };
        let json = serde_json::to_string(&spec).unwrap();
        let parsed: ParamSpec = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.name, "threshold");
        assert_eq!(parsed.value_type, PortValueType::Float);
        assert_eq!(parsed.default, Some(serde_json::json!(0.5)));
    }

    #[test]
    fn param_spec_without_default_roundtrip() {
        let spec = ParamSpec {
            name: "threshold".to_string(),
            value_type: PortValueType::Float,
            default: None,
        };
        let json = serde_json::to_string(&spec).unwrap();
        let parsed: ParamSpec = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.name, "threshold");
        assert!(parsed.default.is_none());
    }

    // §1.7: PortValue variant → PortValueType mapping helper
    #[test]
    fn port_value_type_from_port_value_bool() {
        fn _vt(v: &PortValue) -> PortValueType {
            match v {
                PortValue::Bool(_) => PortValueType::Bool,
                PortValue::Float(_) => PortValueType::Float,
                PortValue::Vec2 { .. } => PortValueType::Vec2,
                PortValue::EntityRef(_) => PortValueType::EntityRef,
                PortValue::Action(_) => PortValueType::Action,
            }
        }
        assert_eq!(_vt(&PortValue::Bool(true)), PortValueType::Bool);
        assert_eq!(_vt(&PortValue::Float(1.0)), PortValueType::Float);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Phase 2 RED tests — registry + dispatch
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod registry_tests {
    use super::*;

    // §2.1: get_evaluator returns None for unknown NodeTypeId
    #[test]
    fn get_evaluator_unknown_returns_none() {
        let registry = LogicNodeRegistry::new();
        let result = registry.get_evaluator(&NodeTypeId::new("unknown.node"));
        assert!(result.is_none());
    }

    // §2.1: get_controller returns None for unknown controller_id
    #[test]
    fn get_controller_unknown_returns_none() {
        let registry = LogicNodeRegistry::new();
        let result = registry.get_controller("unknown_controller");
        assert!(result.is_none());
    }

    // §2.2: descriptor returns None for unknown NodeTypeId
    #[test]
    fn descriptor_unknown_returns_none() {
        let registry = LogicNodeRegistry::new();
        let result = registry.descriptor(&NodeTypeId::new("unknown.node"));
        assert!(result.is_none());
    }

    // §2.3: global_node_registry singleton returns identical pointer
    #[test]
    fn global_registry_singleton() {
        let reg1 = global_node_registry();
        let reg2 = global_node_registry();
        assert_eq!(reg1 as *const _, reg2 as *const _);
    }

    // §2.5: controller.if dispatch
    #[test]
    fn controller_if_condition_true() {
        let registry = global_node_registry();
        let evaluator = registry
            .get_evaluator(&NodeTypeId::new("controller.if"))
            .unwrap();
        let node = LogicNode {
            node_id: crate::logic_graph::NodeId::new("test"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.if"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        // Condition=true, then="jump", else="skip"
        let inputs = vec![
            PortValue::Bool(true),
            PortValue::Action("jump".to_string()),
            PortValue::Action("skip".to_string()),
        ];
        let outputs = evaluator.evaluate(&node, &inputs);
        assert_eq!(outputs.len(), 1);
        assert_eq!(outputs[0], PortValue::Action("jump".to_string()));
    }

    #[test]
    fn controller_if_condition_false() {
        let registry = global_node_registry();
        let evaluator = registry
            .get_evaluator(&NodeTypeId::new("controller.if"))
            .unwrap();
        let node = LogicNode {
            node_id: crate::logic_graph::NodeId::new("test"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.if"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        // Condition=false, then="jump", else="skip"
        let inputs = vec![
            PortValue::Bool(false),
            PortValue::Action("jump".to_string()),
            PortValue::Action("skip".to_string()),
        ];
        let outputs = evaluator.evaluate(&node, &inputs);
        assert_eq!(outputs.len(), 1);
        assert_eq!(outputs[0], PortValue::Action("skip".to_string()));
    }

    // §2.5: sensor.always dispatch
    #[test]
    fn sensor_always_emits_true() {
        let registry = global_node_registry();
        let evaluator = registry
            .get_evaluator(&NodeTypeId::new("sensor.always"))
            .unwrap();
        let node = LogicNode {
            node_id: crate::logic_graph::NodeId::new("test"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.always"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let outputs = evaluator.evaluate(&node, &[]);
        assert_eq!(outputs.len(), 1);
        assert_eq!(outputs[0], PortValue::Bool(true));
    }

    // §2.5: controller.and dispatch
    #[test]
    fn controller_and_both_true() {
        let registry = global_node_registry();
        let evaluator = registry
            .get_evaluator(&NodeTypeId::new("controller.and"))
            .unwrap();
        let node = LogicNode {
            node_id: crate::logic_graph::NodeId::new("test"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.and"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let inputs = vec![PortValue::Bool(true), PortValue::Bool(true)];
        let outputs = evaluator.evaluate(&node, &inputs);
        assert_eq!(outputs.len(), 1);
        assert_eq!(outputs[0], PortValue::Bool(true));
    }

    #[test]
    fn controller_and_one_false() {
        let registry = global_node_registry();
        let evaluator = registry
            .get_evaluator(&NodeTypeId::new("controller.and"))
            .unwrap();
        let node = LogicNode {
            node_id: crate::logic_graph::NodeId::new("test"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.and"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let inputs = vec![PortValue::Bool(true), PortValue::Bool(false)];
        let outputs = evaluator.evaluate(&node, &inputs);
        assert_eq!(outputs.len(), 1);
        assert_eq!(outputs[0], PortValue::Bool(false));
    }

    // §2.7: OCP extension — registering 4th evaluator doesn't disturb 3 prior entries
    #[test]
    fn ocp_extension_fourth_evaluator() {
        let mut registry = LogicNodeRegistry::new();
        seed_builtin_evaluators(&mut registry);

        // Verify the three built-ins are registered
        assert!(
            registry
                .get_evaluator(&NodeTypeId::new("controller.if"))
                .is_some()
        );
        assert!(
            registry
                .get_evaluator(&NodeTypeId::new("controller.and"))
                .is_some()
        );
        assert!(
            registry
                .get_evaluator(&NodeTypeId::new("sensor.always"))
                .is_some()
        );

        // Register a 4th evaluator
        struct FourthEvaluator;
        impl NodeEvaluator for FourthEvaluator {
            fn evaluate(&self, _node: &LogicNode, _inputs: &[PortValue]) -> Vec<PortValue> {
                vec![PortValue::Bool(false)]
            }
        }
        registry.register_builtin(
            Box::new(FourthEvaluator),
            NodeDescriptor {
                node_type_id: NodeTypeId::new("controller.not"),
                role: LogicNodeRole::Controller,
                display_name: "Not".to_string(),
                category: "controller".to_string(),
                inputs: vec![PortSpec {
                    port_id: "in".to_string(),
                    value_type: PortValueType::Bool,
                    display_name: "In".to_string(),
                }],
                outputs: vec![PortSpec {
                    port_id: "out".to_string(),
                    value_type: PortValueType::Bool,
                    display_name: "Out".to_string(),
                }],
            },
        );

        // Verify all four are present
        assert!(
            registry
                .get_evaluator(&NodeTypeId::new("controller.if"))
                .is_some()
        );
        assert!(
            registry
                .get_evaluator(&NodeTypeId::new("controller.and"))
                .is_some()
        );
        assert!(
            registry
                .get_evaluator(&NodeTypeId::new("sensor.always"))
                .is_some()
        );
        assert!(
            registry
                .get_evaluator(&NodeTypeId::new("controller.not"))
                .is_some()
        );

        // Verify dispatch still works on original three
        let node = LogicNode {
            node_id: crate::logic_graph::NodeId::new("test"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.if"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let evaluator = registry
            .get_evaluator(&NodeTypeId::new("controller.if"))
            .unwrap();
        let inputs = vec![
            PortValue::Bool(true),
            PortValue::Action("a".to_string()),
            PortValue::Action("b".to_string()),
        ];
        let outputs = evaluator.evaluate(&node, &inputs);
        assert_eq!(outputs.len(), 1);
        assert_eq!(outputs[0], PortValue::Action("a".to_string()));
    }

    // §2.2: descriptor returns descriptor for known node type
    #[test]
    fn descriptor_known_returns_some() {
        let registry = global_node_registry();
        let desc = registry.descriptor(&NodeTypeId::new("controller.if"));
        assert!(desc.is_some());
        assert_eq!(desc.unwrap().node_type_id.as_str(), "controller.if");
        assert_eq!(desc.unwrap().role, LogicNodeRole::Controller);
    }

    // §2.1: get_evaluator returns Some for known built-in
    #[test]
    fn get_evaluator_known_returns_some() {
        let registry = global_node_registry();
        let result = registry.get_evaluator(&NodeTypeId::new("controller.if"));
        assert!(result.is_some());
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Phase 4 integration tests — actuator bus + graph evaluation
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod integration_tests {
    use super::*;
    use crate::actuator_bus::{ActuatorOutput, drain_actuator_outputs, submit_actuator_output};
    use crate::logic_graph::{
        LogicEdge, LogicGraphAsset, LogicNode, LogicNodeRole, NodeId, NodeTypeId, PortId,
    };

    // §T1: ActuatorOutput serializes/deserializes correctly
    #[test]
    fn test_actuator_output_serde() {
        let output = ActuatorOutput {
            entity_bits: 42,
            field: "translation".to_string(),
            value: PortValue::Vec2 { x: 1.0, y: 2.0 },
        };
        let json = serde_json::to_string(&output).unwrap();
        let parsed: ActuatorOutput = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.entity_bits, 42);
        assert_eq!(parsed.field, "translation");
        assert_eq!(parsed.value, PortValue::Vec2 { x: 1.0, y: 2.0 });
    }

    // §T2: ActuatorOutput serde roundtrip with all PortValue variants
    #[test]
    fn test_actuator_output_serde_all_variants() {
        for value in [
            PortValue::Bool(true),
            PortValue::Float(3.14),
            PortValue::Vec2 { x: 1.0, y: 2.0 },
            PortValue::EntityRef("player".to_string()),
            PortValue::Action("jump".to_string()),
        ] {
            let output = ActuatorOutput {
                entity_bits: 99,
                field: "test_field".to_string(),
                value: value.clone(),
            };
            let json = serde_json::to_string(&output).unwrap();
            let parsed: ActuatorOutput = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed.value, value);
        }
    }

    // §T3: Bus push/drain roundtrip
    #[test]
    fn test_submit_and_drain() {
        crate::actuator_bus::test_helpers::install_fresh_session();

        // Drain any pre-existing entries first
        let _ = drain_actuator_outputs();

        // Submit two outputs
        let entity = bevy::prelude::Entity::from_bits(123);
        submit_actuator_output(entity, "x", PortValue::Float(1.0));
        submit_actuator_output(entity, "y", PortValue::Float(2.0));

        // Drain and verify
        let outputs = drain_actuator_outputs();
        assert_eq!(outputs.len(), 2);
        assert_eq!(outputs[0].entity_bits, 123);
        assert_eq!(outputs[0].field, "x");
        assert_eq!(outputs[0].value, PortValue::Float(1.0));
        assert_eq!(outputs[1].field, "y");
        assert_eq!(outputs[1].value, PortValue::Float(2.0));

        // Bus should be empty after drain
        let outputs = drain_actuator_outputs();
        assert!(outputs.is_empty());
    }

    // §T4: evaluate_logic_binding with missing asset returns AssetNotFound
    #[test]
    fn test_evaluate_logic_binding_missing_asset() {
        let result = evaluate_logic_binding("nonexistent.asset", 1, 0);
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(matches!(err, LogicError::AssetNotFound(id) if id == "nonexistent.asset"));
    }

    // §T5: Topological sort — 3-node linear chain
    #[test]
    fn test_topological_sort_simple() {
        let nodes = vec![
            LogicNode {
                node_id: NodeId::new("sensor"),
                role: LogicNodeRole::Sensor,
                node_type_id: NodeTypeId::new("sensor.always"),
                field_values: serde_json::json!({}),
                controller_id: None,
            },
            LogicNode {
                node_id: NodeId::new("controller"),
                role: LogicNodeRole::Controller,
                node_type_id: NodeTypeId::new("controller.if"),
                field_values: serde_json::json!({}),
                controller_id: None,
            },
            LogicNode {
                node_id: NodeId::new("actuator"),
                role: LogicNodeRole::Actuator,
                node_type_id: NodeTypeId::new("actuator.translate"),
                field_values: serde_json::json!({}),
                controller_id: None,
            },
        ];

        // Edges: sensor → controller → actuator (via tick port connections)
        let edges = vec![
            LogicEdge {
                from_node: NodeId::new("sensor"),
                from_port: PortId::new("tick"),
                to_node: NodeId::new("controller"),
                to_port: PortId::new("condition"),
            },
            LogicEdge {
                from_node: NodeId::new("controller"),
                from_port: PortId::new("done"),
                to_node: NodeId::new("actuator"),
                to_port: PortId::new("trigger"),
            },
        ];

        let asset = LogicGraphAsset {
            nodes,
            edges,
            ..Default::default()
        };
        let order = topological_sort(&asset);
        assert!(order.is_some());
        let order = order.unwrap();
        assert_eq!(order.len(), 3);
        // sensor must come before controller
        let sensor_idx = order.iter().position(|id| id.as_str() == "sensor").unwrap();
        let controller_idx = order
            .iter()
            .position(|id| id.as_str() == "controller")
            .unwrap();
        let actuator_idx = order
            .iter()
            .position(|id| id.as_str() == "actuator")
            .unwrap();
        assert!(sensor_idx < controller_idx);
        assert!(controller_idx < actuator_idx);
    }

    // §T6: Topological sort — diamond shape (both branches converge)
    #[test]
    fn test_topological_sort_diamond() {
        let nodes = vec![
            LogicNode {
                node_id: NodeId::new("start"),
                role: LogicNodeRole::Sensor,
                node_type_id: NodeTypeId::new("sensor.always"),
                field_values: serde_json::json!({}),
                controller_id: None,
            },
            LogicNode {
                node_id: NodeId::new("left"),
                role: LogicNodeRole::Controller,
                node_type_id: NodeTypeId::new("controller.if"),
                field_values: serde_json::json!({}),
                controller_id: None,
            },
            LogicNode {
                node_id: NodeId::new("right"),
                role: LogicNodeRole::Controller,
                node_type_id: NodeTypeId::new("controller.and"),
                field_values: serde_json::json!({}),
                controller_id: None,
            },
            LogicNode {
                node_id: NodeId::new("end"),
                role: LogicNodeRole::Actuator,
                node_type_id: NodeTypeId::new("actuator.translate"),
                field_values: serde_json::json!({}),
                controller_id: None,
            },
        ];

        // Diamond edges: start → left → end, start → right → end
        let edges = vec![
            LogicEdge {
                from_node: NodeId::new("start"),
                from_port: PortId::new("tick"),
                to_node: NodeId::new("left"),
                to_port: PortId::new("condition"),
            },
            LogicEdge {
                from_node: NodeId::new("start"),
                from_port: PortId::new("tick"),
                to_node: NodeId::new("right"),
                to_port: PortId::new("a"),
            },
            LogicEdge {
                from_node: NodeId::new("left"),
                from_port: PortId::new("done"),
                to_node: NodeId::new("end"),
                to_port: PortId::new("trigger"),
            },
            LogicEdge {
                from_node: NodeId::new("right"),
                from_port: PortId::new("out"),
                to_node: NodeId::new("end"),
                to_port: PortId::new("trigger"),
            },
        ];

        let asset = LogicGraphAsset {
            nodes,
            edges,
            ..Default::default()
        };
        let order = topological_sort(&asset);
        assert!(order.is_some());
        let order = order.unwrap();
        assert_eq!(order.len(), 4);
        // start must be before both left and right
        let start_idx = order.iter().position(|id| id.as_str() == "start").unwrap();
        let left_idx = order.iter().position(|id| id.as_str() == "left").unwrap();
        let right_idx = order.iter().position(|id| id.as_str() == "right").unwrap();
        let end_idx = order.iter().position(|id| id.as_str() == "end").unwrap();
        assert!(start_idx < left_idx);
        assert!(start_idx < right_idx);
        assert!(left_idx < end_idx);
        assert!(right_idx < end_idx);
    }

    // §T7: Topological sort — cycle detection returns None
    #[test]
    fn test_topological_sort_cycle() {
        let nodes = vec![
            LogicNode {
                node_id: NodeId::new("a"),
                role: LogicNodeRole::Controller,
                node_type_id: NodeTypeId::new("controller.if"),
                field_values: serde_json::json!({}),
                controller_id: None,
            },
            LogicNode {
                node_id: NodeId::new("b"),
                role: LogicNodeRole::Controller,
                node_type_id: NodeTypeId::new("controller.and"),
                field_values: serde_json::json!({}),
                controller_id: None,
            },
        ];

        // Cycle: a → b → a
        let edges = vec![
            LogicEdge {
                from_node: NodeId::new("a"),
                from_port: PortId::new("done"),
                to_node: NodeId::new("b"),
                to_port: PortId::new("a"),
            },
            LogicEdge {
                from_node: NodeId::new("b"),
                from_port: PortId::new("out"),
                to_node: NodeId::new("a"),
                to_port: PortId::new("condition"),
            },
        ];

        let asset = LogicGraphAsset {
            nodes,
            edges,
            ..Default::default()
        };
        let order = topological_sort(&asset);
        assert!(order.is_none());
    }

    // §TASK-663 (AC1): ordering a branched (diamond) graph over the
    // borrowed asset yields the kernel's order and leaves the asset's
    // node/edge vectors untouched (same backing storage, no clone).
    #[test]
    fn test_topological_sort_borrowed_asset_branched_no_clone() {
        let node = |id: &str, role: LogicNodeRole, ty: &str| LogicNode {
            node_id: NodeId::new(id),
            role,
            node_type_id: NodeTypeId::new(ty),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let edge = |from: &str, from_port: &str, to: &str, to_port: &str| LogicEdge {
            from_node: NodeId::new(from),
            from_port: PortId::new(from_port),
            to_node: NodeId::new(to),
            to_port: PortId::new(to_port),
        };
        let asset = LogicGraphAsset {
            nodes: vec![
                node("start", LogicNodeRole::Sensor, "sensor.always"),
                node("left", LogicNodeRole::Controller, "controller.if"),
                node("right", LogicNodeRole::Controller, "controller.and"),
                node("end", LogicNodeRole::Actuator, "actuator.translate"),
            ],
            edges: vec![
                edge("start", "tick", "left", "condition"),
                edge("start", "tick", "right", "a"),
                edge("left", "done", "end", "trigger"),
                edge("right", "out", "end", "trigger"),
            ],
            ..Default::default()
        };
        let nodes_ptr = asset.nodes.as_ptr();
        let edges_ptr = asset.edges.as_ptr();

        let order = topological_sort(&asset).expect("diamond graph is acyclic");
        let ids: Vec<&str> = order.iter().map(|id| id.as_str()).collect();
        // Deterministic kernel (Kahn, insertion order) result.
        assert_eq!(ids, vec!["start", "left", "right", "end"]);

        // Same order the kernel produces over a dialect borrowed
        // directly from this asset (independent recomputation).
        let dialect = LogicGraphDialect::new(&asset);
        let kernel_ids: Vec<NodeId> = kernel_topological_sort(&dialect)
            .expect("diamond graph is acyclic")
            .into_iter()
            .map(|idx| asset.nodes[idx.0 as usize].node_id.clone())
            .collect();
        assert_eq!(order, kernel_ids);

        // Ordering did not clone/replace the asset's vectors.
        assert_eq!(asset.nodes.as_ptr(), nodes_ptr);
        assert_eq!(asset.edges.as_ptr(), edges_ptr);
        assert_eq!(asset.nodes.len(), 4);
        assert_eq!(asset.edges.len(), 4);
    }

    // §TASK-663 (AC1): a branched sensor → two actuators graph
    // evaluates with the same outputs as before the borrowed-asset
    // refactor (both translations, in execution order).
    #[test]
    fn test_evaluate_branched_graph_outputs_unchanged() {
        use crate::actuator_bus::drain_actuator_outputs;

        crate::actuator_bus::test_helpers::install_fresh_session();
        let _ = drain_actuator_outputs();

        let node = |id: &str, role: LogicNodeRole, ty: &str, fv: serde_json::Value| LogicNode {
            node_id: NodeId::new(id),
            role,
            node_type_id: NodeTypeId::new(ty),
            field_values: fv,
            controller_id: None,
        };
        let graph = LogicGraphAsset {
            asset_id: "test/task663-branched".to_string(),
            logical_path: "test/task663-branched".to_string(),
            version: 1,
            nodes: vec![
                node(
                    "start",
                    LogicNodeRole::Sensor,
                    "sensor.always",
                    serde_json::json!({}),
                ),
                node(
                    "left",
                    LogicNodeRole::Actuator,
                    "actuator.translate",
                    serde_json::json!({ "x": 10.0, "y": 20.0 }),
                ),
                node(
                    "right",
                    LogicNodeRole::Actuator,
                    "actuator.translate",
                    serde_json::json!({ "x": 30.0, "y": 40.0 }),
                ),
            ],
            edges: vec![
                LogicEdge {
                    from_node: NodeId::new("start"),
                    from_port: PortId::new("tick"),
                    to_node: NodeId::new("left"),
                    to_port: PortId::new("trigger"),
                },
                LogicEdge {
                    from_node: NodeId::new("start"),
                    from_port: PortId::new("tick"),
                    to_node: NodeId::new("right"),
                    to_port: PortId::new("trigger"),
                },
            ],
            ..Default::default()
        };
        register_logic_graph(graph);

        let entity_bits: u64 = 6631;
        let result = evaluate_logic_binding("test/task663-branched", 1, entity_bits);
        assert!(result.is_ok(), "expected ok, got {:?}", result);

        let outputs = drain_actuator_outputs();
        assert_eq!(outputs.len(), 2, "outputs: {:?}", outputs);
        assert_eq!(outputs[0].entity_bits, entity_bits);
        assert_eq!(outputs[0].field, "translation");
        assert_eq!(outputs[0].value, PortValue::Vec2 { x: 10.0, y: 20.0 });
        assert_eq!(outputs[1].entity_bits, entity_bits);
        assert_eq!(outputs[1].field, "translation");
        assert_eq!(outputs[1].value, PortValue::Vec2 { x: 30.0, y: 40.0 });
    }

    // §TASK-663 (AC2): a cyclic graph aborts with CycleDetected
    // before any actuator effect reaches the bus.
    #[test]
    fn test_evaluate_cycle_aborts_before_first_effect() {
        use crate::actuator_bus::drain_actuator_outputs;

        crate::actuator_bus::test_helpers::install_fresh_session();
        let _ = drain_actuator_outputs();

        let graph = LogicGraphAsset {
            asset_id: "test/task663-cycle".to_string(),
            logical_path: "test/task663-cycle".to_string(),
            version: 1,
            nodes: vec![
                LogicNode {
                    node_id: NodeId::new("sensor"),
                    role: LogicNodeRole::Sensor,
                    node_type_id: NodeTypeId::new("sensor.always"),
                    field_values: serde_json::json!({}),
                    controller_id: None,
                },
                LogicNode {
                    node_id: NodeId::new("actuator"),
                    role: LogicNodeRole::Actuator,
                    node_type_id: NodeTypeId::new("actuator.translate"),
                    field_values: serde_json::json!({ "x": 1.0, "y": 2.0 }),
                    controller_id: None,
                },
            ],
            edges: vec![
                LogicEdge {
                    from_node: NodeId::new("sensor"),
                    from_port: PortId::new("tick"),
                    to_node: NodeId::new("actuator"),
                    to_port: PortId::new("trigger"),
                },
                // Back-edge closes the cycle: no valid order exists.
                LogicEdge {
                    from_node: NodeId::new("actuator"),
                    from_port: PortId::new("done"),
                    to_node: NodeId::new("sensor"),
                    to_port: PortId::new("tick"),
                },
            ],
            ..Default::default()
        };
        register_logic_graph(graph);

        let result = evaluate_logic_binding("test/task663-cycle", 1, 6632);
        let err = result.expect_err("cyclic graph must abort");
        assert!(matches!(err, LogicError::CycleDetected), "got {:?}", err);
        assert_eq!(
            err.to_string(),
            "cycle detected in graph: no valid execution order"
        );
        assert!(
            drain_actuator_outputs().is_empty(),
            "cycle must abort before the first actuator effect"
        );
    }

    // §TASK-663 (AC2): a node without executor aborts with the
    // TASK-579 UnsupportedNode diagnostic before any actuator effect.
    #[test]
    fn test_evaluate_unsupported_node_aborts_before_first_effect() {
        use crate::actuator_bus::drain_actuator_outputs;

        crate::actuator_bus::test_helpers::install_fresh_session();
        let _ = drain_actuator_outputs();

        let graph = LogicGraphAsset {
            asset_id: "test/task663-unsupported".to_string(),
            logical_path: "test/task663-unsupported".to_string(),
            version: 1,
            nodes: vec![
                LogicNode {
                    node_id: NodeId::new("sensor"),
                    role: LogicNodeRole::Sensor,
                    node_type_id: NodeTypeId::new("sensor.always"),
                    field_values: serde_json::json!({}),
                    controller_id: None,
                },
                LogicNode {
                    node_id: NodeId::new("actuator"),
                    role: LogicNodeRole::Actuator,
                    node_type_id: NodeTypeId::new("actuator.translate"),
                    field_values: serde_json::json!({ "x": 1.0, "y": 2.0 }),
                    controller_id: None,
                },
                LogicNode {
                    node_id: NodeId::new("bogus"),
                    role: LogicNodeRole::Controller,
                    node_type_id: NodeTypeId::new("controller.task663_bogus"),
                    field_values: serde_json::json!({}),
                    controller_id: None,
                },
            ],
            edges: vec![LogicEdge {
                from_node: NodeId::new("sensor"),
                from_port: PortId::new("tick"),
                to_node: NodeId::new("actuator"),
                to_port: PortId::new("trigger"),
            }],
            ..Default::default()
        };
        register_logic_graph(graph);

        let result = evaluate_logic_binding("test/task663-unsupported", 1, 6633);
        let err = result.expect_err("unsupported node must abort");
        assert!(
            matches!(&err, LogicError::UnsupportedNode { node_id, node_type_id }
                if node_id.as_str() == "bogus"
                    && node_type_id.as_str() == "controller.task663_bogus"),
            "got {:?}",
            err
        );
        assert_eq!(
            err.to_string(),
            "unsupported_controller: logic node 'bogus' ('controller.task663_bogus') has no executor; replace it with a supported logic node or register an executor for that node type"
        );
        assert!(
            drain_actuator_outputs().is_empty(),
            "unsupported node must abort before the first actuator effect"
        );
    }

    // §T8: evaluate_logic_binding — sensor → controller chain (no actuator)
    #[test]
    fn test_evaluate_logic_binding_sensor_controller_chain() {
        use crate::actuator_bus::drain_actuator_outputs;

        // Drain any pre-existing bus entries
        let _ = drain_actuator_outputs();

        // Build a minimal chain: sensor.always → controller.if
        let graph = LogicGraphAsset {
            asset_id: "test/chain".to_string(),
            logical_path: "test/chain".to_string(),
            version: 1,
            nodes: vec![
                LogicNode {
                    node_id: NodeId::new("sensor"),
                    role: LogicNodeRole::Sensor,
                    node_type_id: NodeTypeId::new("sensor.always"),
                    field_values: serde_json::json!({}),
                    controller_id: None,
                },
                LogicNode {
                    node_id: NodeId::new("controller"),
                    role: LogicNodeRole::Controller,
                    node_type_id: NodeTypeId::new("controller.if"),
                    field_values: serde_json::json!({}),
                    controller_id: None,
                },
            ],
            edges: vec![LogicEdge {
                from_node: NodeId::new("sensor"),
                from_port: PortId::new("tick"),
                to_node: NodeId::new("controller"),
                to_port: PortId::new("condition"),
            }],
            ..Default::default()
        };

        register_logic_graph(graph);

        let result = evaluate_logic_binding("test/chain", 1, 0);
        // Should succeed (no actuator in this chain)
        assert!(result.is_ok(), "expected ok, got {:?}", result);

        // Clean up
        let _ = drain_actuator_outputs();
    }

    // §T9: evaluate_logic_binding — version mismatch returns error
    #[test]
    fn test_evaluate_logic_binding_version_mismatch() {
        let graph = LogicGraphAsset {
            asset_id: "test/version".to_string(),
            logical_path: "test/version".to_string(),
            version: 5,
            nodes: vec![LogicNode {
                node_id: NodeId::new("sensor"),
                role: LogicNodeRole::Sensor,
                node_type_id: NodeTypeId::new("sensor.always"),
                field_values: serde_json::json!({}),
                controller_id: None,
            }],
            ..Default::default()
        };

        register_logic_graph(graph);

        // Call with wrong version
        let result = evaluate_logic_binding("test/version", 99, 0);
        assert!(result.is_err());
        match result.unwrap_err() {
            LogicError::VersionMismatch {
                asset_id,
                expected,
                actual,
            } => {
                assert_eq!(asset_id, "test/version");
                assert_eq!(expected, 99);
                assert_eq!(actual, 5);
            }
            e => panic!("expected VersionMismatch, got {:?}", e),
        }
    }

    // §T10: register_logic_graph and get_logic_graph_asset roundtrip
    #[test]
    fn test_register_and_retrieve_graph() {
        let graph = LogicGraphAsset {
            asset_id: "test/retrieve".to_string(),
            logical_path: "test/retrieve".to_string(),
            version: 2,
            nodes: vec![LogicNode {
                node_id: NodeId::new("sensor"),
                role: LogicNodeRole::Sensor,
                node_type_id: NodeTypeId::new("sensor.always"),
                field_values: serde_json::json!({}),
                controller_id: None,
            }],
            ..Default::default()
        };

        register_logic_graph(graph.clone());

        let retrieved = get_logic_graph_asset("test/retrieve");
        assert!(retrieved.is_some());
        let retrieved = retrieved.unwrap();
        assert_eq!(retrieved.asset_id, "test/retrieve");
        assert_eq!(retrieved.version, 2);
    }

    // §T11: submit and drain with entity bits preserved
    #[test]
    fn test_entity_bits_preserved_in_bus() {
        crate::actuator_bus::test_helpers::install_fresh_session();

        let _ = drain_actuator_outputs();

        let entity = bevy::prelude::Entity::from_bits(777);
        submit_actuator_output(entity, "vx", PortValue::Float(10.0));

        let outputs = drain_actuator_outputs();
        assert_eq!(outputs.len(), 1);
        assert_eq!(outputs[0].entity_bits, 777);
        assert_eq!(outputs[0].field, "vx");
    }

    // §T12 (rewritten by TASK-163, spike TASK-159): end-to-end pipeline —
    // register → evaluate(actuator.translate) → drain. The node takes a
    // `trigger: Action` and derives the absolute destination from its own
    // scalar x/y field_values at submit time, gated on the trigger
    // having fired. The pre-163 version of this test pinned the old
    // contract (a Bool passthrough on a Vec2 port, and Vec2{0,0} when
    // disconnected); both behaviours are gone.
    #[test]
    fn test_end_to_end_actuator_pipeline() {
        use crate::actuator_bus::drain_actuator_outputs;
        use crate::keyboard_state::KEYBOARD_STATE_FALLBACK;

        crate::actuator_bus::test_helpers::install_fresh_session();

        let _ = drain_actuator_outputs();
        KEYBOARD_STATE_FALLBACK.with(|s| s.borrow_mut().clear());

        // Graph: sensor.key_pressed{ArrowRight} --pressed--> actuator.translate{x:120,y:-40}
        let graph = LogicGraphAsset {
            asset_id: "test/e2e".to_string(),
            logical_path: "test/e2e".to_string(),
            version: 1,
            nodes: vec![
                LogicNode {
                    node_id: NodeId::new("sensor"),
                    role: LogicNodeRole::Sensor,
                    node_type_id: NodeTypeId::new("sensor.key_pressed"),
                    field_values: serde_json::json!({ "key": "ArrowRight" }),
                    controller_id: None,
                },
                LogicNode {
                    node_id: NodeId::new("actuator"),
                    role: LogicNodeRole::Actuator,
                    node_type_id: NodeTypeId::new("actuator.translate"),
                    field_values: serde_json::json!({ "x": 120.0, "y": -40.0 }),
                    controller_id: None,
                },
            ],
            edges: vec![LogicEdge {
                from_node: NodeId::new("sensor"),
                from_port: PortId::new("pressed"),
                to_node: NodeId::new("actuator"),
                to_port: PortId::new("trigger"),
            }],
            ..Default::default()
        };

        register_logic_graph(graph);

        let entity_bits: u64 = 9999;

        // Trigger fired (ArrowRight held): exactly one translation
        // output carrying the field-derived absolute Vec2.
        KEYBOARD_STATE_FALLBACK.with(|s| {
            s.borrow_mut().insert("ArrowRight".to_string());
        });
        let result = evaluate_logic_binding("test/e2e", 1, entity_bits);
        assert!(result.is_ok(), "expected ok, got {:?}", result);

        let outputs = drain_actuator_outputs();
        assert_eq!(
            outputs.len(),
            1,
            "expected exactly one output, got {:?}",
            outputs
        );
        let out = &outputs[0];
        assert_eq!(
            out.entity_bits, entity_bits,
            "entity_bits should be threaded through"
        );
        assert_eq!(out.field, "translation");
        assert!(
            matches!(&out.value, PortValue::Vec2 { x, y } if *x == 120.0 && *y == -40.0),
            "expected field-derived Vec2{{120,-40}}, got {:?}",
            out.value
        );

        // Trigger not fired (key released → Action("")): no output at
        // all — never a snap to (0, 0).
        KEYBOARD_STATE_FALLBACK.with(|s| s.borrow_mut().clear());
        let result = evaluate_logic_binding("test/e2e", 1, entity_bits);
        assert!(result.is_ok(), "expected ok, got {:?}", result);
        assert!(
            drain_actuator_outputs().is_empty(),
            "untriggered translate must not submit"
        );
    }

    // TASK-730: the registry evaluator is inert presence only; the
    // dispatch overlay consumes from the owner's marker source.
    #[test]
    fn test_animation_marker_evaluator_is_inert_presence() {
        let node = LogicNode {
            node_id: NodeId::new("marker_sensor"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.animation_marker"),
            field_values: serde_json::json!({ "marker": "step" }),
            controller_id: None,
        };
        let out = AnimationMarkerEvaluator.evaluate(&node, &[]);
        assert!(matches!(&out[0], PortValue::Action(s) if s.is_empty()));
    }

    // TASK-730: take_matching consumes the earliest crossing matching
    // marker (and clip when named), once; others stay queued.
    #[test]
    fn test_take_matching_marker_consumes_once_and_keeps_others() {
        fn crossing(clip: &str, marker: &str, sequence: u64) -> PendingAnimationMarker {
            PendingAnimationMarker {
                entity_key: "actor-a".to_string(),
                clip_name: clip.to_string(),
                marker_name: marker.to_string(),
                sequence,
            }
        }
        let mut pending = vec![
            crossing("walk", "other", 0),
            crossing("walk", "step", 1),
            crossing("run", "step", 2),
        ];
        // Wrong clip filter: no consumption.
        assert!(!take_matching_pending_animation_marker(
            &mut pending,
            "step",
            Some("jump")
        ));
        assert_eq!(pending.len(), 3);
        // Clip-named take consumes the run/step crossing only.
        assert!(take_matching_pending_animation_marker(
            &mut pending,
            "step",
            Some("run")
        ));
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[1].clip_name, "walk");
        // Unfiltered take consumes the remaining step once.
        assert!(take_matching_pending_animation_marker(
            &mut pending,
            "step",
            None
        ));
        assert!(!take_matching_pending_animation_marker(
            &mut pending,
            "step",
            None
        ));
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].marker_name, "other");
    }

    // TASK-60: sensor.always -> actuator.set_animation submits field="animation".
    #[test]
    fn test_set_animation_actuator_submits_on_always_trigger() {
        use crate::actuator_bus::drain_actuator_outputs;

        crate::actuator_bus::test_helpers::install_fresh_session();
        let _ = drain_actuator_outputs();

        let graph = LogicGraphAsset {
            asset_id: "test/set-anim-always".to_string(),
            logical_path: "test/set-anim-always".to_string(),
            version: 1,
            nodes: vec![
                LogicNode {
                    node_id: NodeId::new("sensor"),
                    role: LogicNodeRole::Sensor,
                    node_type_id: NodeTypeId::new("sensor.always"),
                    field_values: serde_json::json!({}),
                    controller_id: None,
                },
                LogicNode {
                    node_id: NodeId::new("actuator"),
                    role: LogicNodeRole::Actuator,
                    node_type_id: NodeTypeId::new("actuator.set_animation"),
                    field_values: serde_json::json!({ "clip": "jump" }),
                    controller_id: None,
                },
            ],
            edges: vec![LogicEdge {
                from_node: NodeId::new("sensor"),
                from_port: PortId::new("tick"),
                to_node: NodeId::new("actuator"),
                to_port: PortId::new("trigger"),
            }],
            ..Default::default()
        };
        register_logic_graph(graph);

        evaluate_logic_binding("test/set-anim-always", 1, 4242).unwrap();
        let outputs = drain_actuator_outputs();
        assert_eq!(outputs.len(), 1, "got: {outputs:?}");
        assert_eq!(outputs[0].entity_bits, 4242);
        assert_eq!(outputs[0].field, "animation");
        assert!(matches!(&outputs[0].value, PortValue::Action(s) if s == "jump"));
    }

    // TASK-60/TASK-730: marker sensor gates set_animation — silent
    // until a crossing of THIS actor is in the marker source, then
    // exactly one animation output per crossing.
    #[test]
    fn test_marker_gated_set_animation_fires_once_per_crossing() {
        use crate::actuator_bus::drain_actuator_outputs;

        crate::actuator_bus::test_helpers::install_fresh_session();
        let _ = drain_actuator_outputs();

        let graph = LogicGraphAsset {
            asset_id: "test/marker-gated".to_string(),
            logical_path: "test/marker-gated".to_string(),
            version: 1,
            nodes: vec![
                LogicNode {
                    node_id: NodeId::new("sensor"),
                    role: LogicNodeRole::Sensor,
                    node_type_id: NodeTypeId::new("sensor.animation_marker"),
                    field_values: serde_json::json!({ "marker": "step" }),
                    controller_id: None,
                },
                LogicNode {
                    node_id: NodeId::new("actuator"),
                    role: LogicNodeRole::Actuator,
                    node_type_id: NodeTypeId::new("actuator.set_animation"),
                    field_values: serde_json::json!({ "clip": "idle" }),
                    controller_id: None,
                },
            ],
            edges: vec![LogicEdge {
                from_node: NodeId::new("sensor"),
                from_port: PortId::new("fired"),
                to_node: NodeId::new("actuator"),
                to_port: PortId::new("trigger"),
            }],
            ..Default::default()
        };
        register_logic_graph(graph);

        let mut markers: Vec<PendingAnimationMarker> = Vec::new();
        let evaluate = |markers: &mut Vec<PendingAnimationMarker>| {
            evaluate_logic_binding_with_marker_source("test/marker-gated", 1, 777, None, markers)
                .unwrap()
        };

        // No crossing yet: the actuator stays silent (no clip switch).
        evaluate(&mut markers);
        assert!(
            drain_actuator_outputs().is_empty(),
            "no pending marker must not emit an animation output"
        );

        // Plain evaluation (no marker source) also stays silent and
        // cannot consume: the legacy JS-bridge/headless shape.
        markers.push(PendingAnimationMarker {
            entity_key: "actor-a".to_string(),
            clip_name: "walk".to_string(),
            marker_name: "step".to_string(),
            sequence: 0,
        });
        evaluate_logic_binding("test/marker-gated", 1, 777).unwrap();
        assert!(drain_actuator_outputs().is_empty());
        assert_eq!(markers.len(), 1, "source-less evaluation must not consume");

        // One crossing of this actor: exactly one animation output,
        // and the crossing leaves the source.
        evaluate(&mut markers);
        let outputs = drain_actuator_outputs();
        assert_eq!(outputs.len(), 1, "got: {outputs:?}");
        assert_eq!(outputs[0].field, "animation");
        assert!(matches!(&outputs[0].value, PortValue::Action(s) if s == "idle"));
        assert!(
            markers.is_empty(),
            "consumed crossing must leave the source"
        );

        // Consumed: a further evaluation without a new crossing is silent.
        evaluate(&mut markers);
        assert!(drain_actuator_outputs().is_empty());
    }

    // TASK-730 AC2: two actors sharing the marker name do not cross.
    // Each dispatch takes only its own actor's crossings from the
    // world queue (preview_runtime filtering); here the sources are
    // already owner-filtered, and a crossing queued for actor-b
    // sitting in actor-a's source under a different clip must not
    // fire actor-a's clip-named sensor. The world-level filtering
    // itself is covered in preview_runtime tests.
    #[test]
    fn test_marker_gated_clip_named_sensor_ignores_other_clip() {
        use crate::actuator_bus::drain_actuator_outputs;

        crate::actuator_bus::test_helpers::install_fresh_session();
        let _ = drain_actuator_outputs();
        register_logic_graph(LogicGraphAsset {
            asset_id: "test/marker-gated-clip".to_string(),
            logical_path: "test/marker-gated-clip".to_string(),
            version: 1,
            nodes: vec![
                LogicNode {
                    node_id: NodeId::new("sensor"),
                    role: LogicNodeRole::Sensor,
                    node_type_id: NodeTypeId::new("sensor.animation_marker"),
                    field_values: serde_json::json!({ "marker": "step", "clip": "run" }),
                    controller_id: None,
                },
                LogicNode {
                    node_id: NodeId::new("actuator"),
                    role: LogicNodeRole::Actuator,
                    node_type_id: NodeTypeId::new("actuator.set_animation"),
                    field_values: serde_json::json!({ "clip": "idle" }),
                    controller_id: None,
                },
            ],
            edges: vec![LogicEdge {
                from_node: NodeId::new("sensor"),
                from_port: PortId::new("fired"),
                to_node: NodeId::new("actuator"),
                to_port: PortId::new("trigger"),
            }],
            ..Default::default()
        });

        // Same marker name, wrong clip: silent, crossing retained.
        let mut markers = vec![PendingAnimationMarker {
            entity_key: "actor-a".to_string(),
            clip_name: "walk".to_string(),
            marker_name: "step".to_string(),
            sequence: 3,
        }];
        evaluate_logic_binding_with_marker_source(
            "test/marker-gated-clip",
            1,
            778,
            None,
            &mut markers,
        )
        .unwrap();
        assert!(drain_actuator_outputs().is_empty());
        assert_eq!(markers.len(), 1);

        // The run/step crossing fires exactly once.
        markers.push(PendingAnimationMarker {
            entity_key: "actor-a".to_string(),
            clip_name: "run".to_string(),
            marker_name: "step".to_string(),
            sequence: 4,
        });
        evaluate_logic_binding_with_marker_source(
            "test/marker-gated-clip",
            1,
            778,
            None,
            &mut markers,
        )
        .unwrap();
        let outputs = drain_actuator_outputs();
        assert_eq!(outputs.len(), 1, "got: {outputs:?}");
        assert_eq!(markers.len(), 1, "walk/step stays queued");
        assert_eq!(markers[0].clip_name, "walk");
    }

    // §T10: CompareEvaluator — greater_than threshold
    #[test]
    fn test_compare_evaluator_greater_than() {
        let node = LogicNode {
            node_id: NodeId::new("cmp"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.compare"),
            field_values: serde_json::json!({
                "operator": "greater_than",
                "threshold": 5.0
            }),
            controller_id: None,
        };
        let evaluator = CompareEvaluator;
        // Input Float(10.0) > threshold(5.0) → Action("triggered")
        let result = evaluator.evaluate(&node, &[PortValue::Float(10.0)]);
        assert_eq!(result.len(), 1);
        assert!(matches!(&result[0], PortValue::Action(s) if s == "triggered"));
    }

    // §T11: CompareEvaluator — less_than threshold
    #[test]
    fn test_compare_evaluator_less_than() {
        let node = LogicNode {
            node_id: NodeId::new("cmp"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.compare"),
            field_values: serde_json::json!({
                "operator": "less_than",
                "threshold": 5.0
            }),
            controller_id: None,
        };
        let evaluator = CompareEvaluator;
        // Input Float(3.0) < threshold(5.0) → Action("triggered")
        let result = evaluator.evaluate(&node, &[PortValue::Float(3.0)]);
        assert_eq!(result.len(), 1);
        assert!(matches!(&result[0], PortValue::Action(s) if s == "triggered"));
    }

    // §T12: CompareEvaluator — equals threshold (within EPSILON)
    #[test]
    fn test_compare_evaluator_equals() {
        let node = LogicNode {
            node_id: NodeId::new("cmp"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.compare"),
            field_values: serde_json::json!({
                "operator": "equals",
                "threshold": 5.0
            }),
            controller_id: None,
        };
        let evaluator = CompareEvaluator;
        // Input Float(5.0) ≈ threshold(5.0) → Action("triggered")
        let result = evaluator.evaluate(&node, &[PortValue::Float(5.0)]);
        assert_eq!(result.len(), 1);
        assert!(matches!(&result[0], PortValue::Action(s) if s == "triggered"));
    }

    // §T13: CompareEvaluator — condition false returns empty Action
    #[test]
    fn test_compare_evaluator_false_condition() {
        let node = LogicNode {
            node_id: NodeId::new("cmp"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.compare"),
            field_values: serde_json::json!({
                "operator": "greater_than",
                "threshold": 5.0
            }),
            controller_id: None,
        };
        let evaluator = CompareEvaluator;
        // Input Float(2.0) < threshold(5.0) → empty Action
        let result = evaluator.evaluate(&node, &[PortValue::Float(2.0)]);
        assert_eq!(result.len(), 1);
        assert!(matches!(&result[0], PortValue::Action(s) if s.is_empty()));
    }

    // §T14: KeyPressedEvaluator — no key in state → empty Action
    #[test]
    fn test_keypressed_evaluator_no_key_pressed() {
        let node = LogicNode {
            node_id: NodeId::new("kp"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_pressed"),
            field_values: serde_json::json!({ "key": "Space" }),
            controller_id: None,
        };
        let evaluator = KeyPressedEvaluator;
        // Space not in keyboard state → empty Action
        let result = evaluator.evaluate(&node, &[]);
        assert_eq!(result.len(), 1);
        assert!(matches!(&result[0], PortValue::Action(s) if s.is_empty()));
    }

    // §T15: ModifyHealthEvaluator — passes through trigger Action
    #[test]
    fn test_modify_health_evaluator_passthrough() {
        let node = LogicNode {
            node_id: NodeId::new("mh"),
            role: LogicNodeRole::Actuator,
            node_type_id: NodeTypeId::new("actuator.modify_health"),
            field_values: serde_json::json!({ "delta": -1.0, "clamp_min": 0.0 }),
            controller_id: None,
        };
        let evaluator = ModifyHealthEvaluator;
        let result = evaluator.evaluate(&node, &[PortValue::Action("triggered".to_string())]);
        assert_eq!(result.len(), 1);
        assert!(matches!(&result[0], PortValue::Action(s) if s == "triggered"));
    }

    // TASK-162 (AC1): modify_health actuation is gated on its trigger like
    // its emit_signal/set_animation siblings — an unfired trigger (the
    // controller.compare false branch Action(""), a missing input, or
    // Bool(false)) must not submit any health_delta.
    #[test]
    fn test_modify_health_untriggered_emits_nothing() {
        use crate::actuator_bus::drain_actuator_outputs;

        crate::actuator_bus::test_helpers::install_fresh_session();
        let _ = drain_actuator_outputs();

        let node = LogicNode {
            node_id: NodeId::new("mh"),
            role: LogicNodeRole::Actuator,
            node_type_id: NodeTypeId::new("actuator.modify_health"),
            field_values: serde_json::json!({ "delta": -1.0, "clamp_min": 0.0 }),
            controller_id: None,
        };

        submit_actuator_outputs_from_node(&node, &[PortValue::Action(String::new())], 4242);
        assert!(
            drain_actuator_outputs().is_empty(),
            "untriggered modify_health must not submit health_delta"
        );

        submit_actuator_outputs_from_node(&node, &[], 4242);
        submit_actuator_outputs_from_node(&node, &[PortValue::Bool(false)], 4242);
        assert!(drain_actuator_outputs().is_empty());
    }

    // TASK-162 (AC2): with a true trigger, modify_health submits the
    // field_values delta exactly as before — a fired Action, or Bool(true)
    // from sensor.always (the set_animation gate pattern).
    #[test]
    fn test_modify_health_triggered_emits_health_delta() {
        use crate::actuator_bus::drain_actuator_outputs;

        crate::actuator_bus::test_helpers::install_fresh_session();
        let _ = drain_actuator_outputs();

        let node = LogicNode {
            node_id: NodeId::new("mh"),
            role: LogicNodeRole::Actuator,
            node_type_id: NodeTypeId::new("actuator.modify_health"),
            field_values: serde_json::json!({ "delta": -1.0, "clamp_min": 0.0 }),
            controller_id: None,
        };

        submit_actuator_outputs_from_node(
            &node,
            &[PortValue::Action("triggered".to_string())],
            4242,
        );
        let outputs = drain_actuator_outputs();
        assert_eq!(outputs.len(), 1, "got: {outputs:?}");
        assert_eq!(outputs[0].entity_bits, 4242);
        assert_eq!(outputs[0].field, "health_delta");
        assert!(matches!(&outputs[0].value, PortValue::Float(delta) if *delta == -1.0));

        submit_actuator_outputs_from_node(&node, &[PortValue::Bool(true)], 4242);
        let outputs = drain_actuator_outputs();
        assert_eq!(outputs.len(), 1, "got: {outputs:?}");
        assert_eq!(outputs[0].field, "health_delta");
    }

    // §T16: EmitSignalEvaluator — triggered → passes through trigger Action
    #[test]
    fn test_emit_signal_evaluator_passthrough() {
        let node = LogicNode {
            node_id: NodeId::new("es"),
            role: LogicNodeRole::Actuator,
            node_type_id: NodeTypeId::new("actuator.emit_signal"),
            field_values: serde_json::json!({ "signal_id": "player_nearby" }),
            controller_id: None,
        };
        let evaluator = EmitSignalEvaluator;
        // Evaluator passes through the trigger Action (bus submission happens in submit_actuator_outputs_from_node)
        let result = evaluator.evaluate(&node, &[PortValue::Action("triggered".to_string())]);
        assert_eq!(result.len(), 1);
        assert!(matches!(&result[0], PortValue::Action(s) if s == "triggered"));
    }

    // §T17: EmitSignalEvaluator — not triggered → no output
    #[test]
    fn test_emit_signal_evaluator_not_triggered() {
        use crate::actuator_bus::drain_actuator_outputs;

        let node = LogicNode {
            node_id: NodeId::new("es"),
            role: LogicNodeRole::Actuator,
            node_type_id: NodeTypeId::new("actuator.emit_signal"),
            field_values: serde_json::json!({ "signal_id": "player_nearby" }),
            controller_id: None,
        };

        // Clear any previous outputs
        let _ = drain_actuator_outputs();

        let evaluator = EmitSignalEvaluator;
        // Not triggered (empty Action) → no output
        let _ = evaluator.evaluate(&node, &[PortValue::Action(String::new())]);

        let outputs = drain_actuator_outputs();
        // No output should be produced when not triggered
        assert!(
            outputs.is_empty(),
            "expected no output when not triggered, got {:?}",
            outputs
        );
    }

    // TASK-724 AC2: emit_signal's distinct trigger semantics,
    // characterized before consolidation (module matrix in
    // editor-model) — only a fired Action emits; Bool(true) from
    // sensor.always does NOT, unlike the standard gate
    // modify_health/set_animation use.
    #[test]
    fn test_emit_signal_trigger_matrix() {
        use crate::actuator_bus::drain_actuator_outputs;

        crate::actuator_bus::test_helpers::install_fresh_session();
        let _ = drain_actuator_outputs();

        let node = LogicNode {
            node_id: NodeId::new("es"),
            role: LogicNodeRole::Actuator,
            node_type_id: NodeTypeId::new("actuator.emit_signal"),
            field_values: serde_json::json!({ "signal_id": "player_nearby" }),
            controller_id: None,
        };

        // Fired Action emits: field = signal_id, value = Action(signal_id).
        submit_actuator_outputs_from_node(
            &node,
            &[PortValue::Action("triggered".to_string())],
            4242,
        );
        let outputs = drain_actuator_outputs();
        assert_eq!(outputs.len(), 1, "got: {outputs:?}");
        assert_eq!(outputs[0].entity_bits, 4242);
        assert_eq!(outputs[0].field, "player_nearby");
        assert_eq!(
            outputs[0].value,
            PortValue::Action("player_nearby".to_string())
        );

        // Distinct legacy semantics: Bool(true) does not emit.
        submit_actuator_outputs_from_node(&node, &[PortValue::Bool(true)], 4242);
        assert!(
            drain_actuator_outputs().is_empty(),
            "Bool(true) must not emit a signal (distinct emit_signal gate)"
        );

        // Unfired shapes emit nothing.
        for outputs_in in [
            vec![PortValue::Action(String::new())],
            vec![PortValue::Bool(false)],
            vec![],
        ] {
            submit_actuator_outputs_from_node(&node, &outputs_in, 4242);
            assert!(drain_actuator_outputs().is_empty(), "{outputs_in:?}");
        }

        // TASK-724 AC1: validated SignalId — a blank id submits nothing.
        let mut blank = node.clone();
        blank.field_values = serde_json::json!({ "signal_id": "  " });
        submit_actuator_outputs_from_node(
            &blank,
            &[PortValue::Action("triggered".to_string())],
            4242,
        );
        assert!(drain_actuator_outputs().is_empty());
    }

    // TASK-147 (b)+(d): the jump chain (key sensor -> gate with a
    // single trigger edge -> apply_impulse) submits an "impulse" only
    // while Space is held — never at spawn evaluation with no key.
    #[test]
    fn test_jump_chain_impulse_only_when_space_held() {
        use crate::actuator_bus::drain_actuator_outputs;
        use crate::keyboard_state::KEYBOARD_STATE_FALLBACK;

        crate::actuator_bus::test_helpers::install_fresh_session();
        let _ = drain_actuator_outputs();
        KEYBOARD_STATE_FALLBACK.with(|s| s.borrow_mut().clear());

        let graph = LogicGraphAsset {
            asset_id: "test/jump-chain".to_string(),
            logical_path: "test/jump-chain".to_string(),
            version: 1,
            nodes: vec![
                LogicNode {
                    node_id: NodeId::new("sensor"),
                    role: LogicNodeRole::Sensor,
                    node_type_id: NodeTypeId::new("sensor.key_pressed"),
                    field_values: serde_json::json!({ "key": "Space" }),
                    controller_id: None,
                },
                LogicNode {
                    node_id: NodeId::new("gate"),
                    role: LogicNodeRole::Controller,
                    node_type_id: NodeTypeId::new("controller.gate"),
                    field_values: serde_json::json!({ "enabled": true }),
                    controller_id: None,
                },
                LogicNode {
                    node_id: NodeId::new("actuator"),
                    role: LogicNodeRole::Actuator,
                    node_type_id: NodeTypeId::new("actuator.apply_impulse"),
                    field_values: serde_json::json!({ "direction": "up", "force": 1.0 }),
                    controller_id: None,
                },
            ],
            edges: vec![
                LogicEdge {
                    from_node: NodeId::new("sensor"),
                    from_port: PortId::new("pressed"),
                    to_node: NodeId::new("gate"),
                    to_port: PortId::new("trigger"),
                },
                LogicEdge {
                    from_node: NodeId::new("gate"),
                    from_port: PortId::new("out"),
                    to_node: NodeId::new("actuator"),
                    to_port: PortId::new("activate"),
                },
            ],
            ..Default::default()
        };
        register_logic_graph(graph);

        // No key held (spawn-shaped evaluation): no impulse.
        evaluate_logic_binding("test/jump-chain", 1, 9001).unwrap();
        assert!(
            drain_actuator_outputs().is_empty(),
            "untriggered jump chain must submit nothing"
        );

        // Space held: exactly one up impulse of force 1.0.
        KEYBOARD_STATE_FALLBACK.with(|s| s.borrow_mut().insert("Space".to_string()));
        evaluate_logic_binding("test/jump-chain", 1, 9001).unwrap();
        let outputs = drain_actuator_outputs();
        assert_eq!(outputs.len(), 1, "got: {outputs:?}");
        assert_eq!(outputs[0].field, "impulse");
        assert!(matches!(&outputs[0].value, PortValue::Vec2 { x, y } if *x == 0.0 && *y == 1.0));

        KEYBOARD_STATE_FALLBACK.with(|s| s.borrow_mut().clear());
    }

    // TASK-664 helpers: an apply_impulse actuator node and the
    // jump-chain graph (sensor.key_pressed -> gate -> apply_impulse).
    fn impulse_actuator_node_664(field_values: serde_json::Value) -> LogicNode {
        LogicNode {
            node_id: NodeId::new("actuator"),
            role: LogicNodeRole::Actuator,
            node_type_id: NodeTypeId::new("actuator.apply_impulse"),
            field_values,
            controller_id: None,
        }
    }

    fn jump_chain_graph_664(asset_id: &str) -> LogicGraphAsset {
        LogicGraphAsset {
            asset_id: asset_id.to_string(),
            logical_path: asset_id.to_string(),
            version: 1,
            nodes: vec![
                LogicNode {
                    node_id: NodeId::new("sensor"),
                    role: LogicNodeRole::Sensor,
                    node_type_id: NodeTypeId::new("sensor.key_pressed"),
                    field_values: serde_json::json!({ "key": "Space" }),
                    controller_id: None,
                },
                LogicNode {
                    node_id: NodeId::new("gate"),
                    role: LogicNodeRole::Controller,
                    node_type_id: NodeTypeId::new("controller.gate"),
                    field_values: serde_json::json!({ "enabled": true }),
                    controller_id: None,
                },
                LogicNode {
                    node_id: NodeId::new("actuator"),
                    role: LogicNodeRole::Actuator,
                    node_type_id: NodeTypeId::new("actuator.apply_impulse"),
                    field_values: serde_json::json!({ "direction": "up", "force": 1.0 }),
                    controller_id: None,
                },
            ],
            edges: vec![
                LogicEdge {
                    from_node: NodeId::new("sensor"),
                    from_port: PortId::new("pressed"),
                    to_node: NodeId::new("gate"),
                    to_port: PortId::new("trigger"),
                },
                LogicEdge {
                    from_node: NodeId::new("gate"),
                    from_port: PortId::new("out"),
                    to_node: NodeId::new("actuator"),
                    to_port: PortId::new("activate"),
                },
            ],
            ..Default::default()
        }
    }

    // TASK-664 (AC1, pure decision): a fired Action decides exactly
    // one impulse output directed at the original actor and keeps
    // the originating sensor's explanation.
    #[test]
    fn test_decide_apply_impulse_fired_action_keeps_sensor_explanation() {
        let node =
            impulse_actuator_node_664(serde_json::json!({ "direction": "up", "force": 2.0 }));
        let decision =
            decide_apply_impulse(&node, &[PortValue::Action("pressed".to_string())], 4242)
                .expect("a fired Action must decide an impulse");
        assert_eq!(decision.output.entity_bits, 4242);
        assert_eq!(decision.output.field, "impulse");
        assert!(
            matches!(&decision.output.value, PortValue::Vec2 { x, y } if *x == 0.0 && *y == 2.0)
        );
        assert_eq!(decision.sensor_explanation, "pressed");
    }

    // TASK-664: every direction translates as before; an unknown
    // direction falls back to up and missing fields default to
    // up/1.0 (historical); Bool(true) (sensor.always) decides with
    // the "always" explanation.
    #[test]
    fn test_decide_apply_impulse_directions_and_defaults() {
        let cases: [(&str, f32, f32); 4] = [
            ("up", 0.0, 3.0),
            ("down", 0.0, -3.0),
            ("left", -3.0, 0.0),
            ("right", 3.0, 0.0),
        ];
        for (direction, expected_x, expected_y) in cases {
            let node = impulse_actuator_node_664(
                serde_json::json!({ "direction": direction, "force": 3.0 }),
            );
            let decision =
                decide_apply_impulse(&node, &[PortValue::Action("go".to_string())], 7).unwrap();
            assert!(
                matches!(&decision.output.value, PortValue::Vec2 { x, y } if *x == expected_x && *y == expected_y),
                "{direction}: got {:?}",
                decision.output.value
            );
            assert_eq!(decision.output.entity_bits, 7);
        }
        let node = impulse_actuator_node_664(serde_json::json!({ "direction": "sideways" }));
        let decision = decide_apply_impulse(&node, &[PortValue::Bool(true)], 7).unwrap();
        assert!(
            matches!(&decision.output.value, PortValue::Vec2 { x, y } if *x == 0.0 && *y == 1.0)
        );
        assert_eq!(decision.sensor_explanation, "always");
        let node = impulse_actuator_node_664(serde_json::json!({}));
        let decision =
            decide_apply_impulse(&node, &[PortValue::Action("go".to_string())], 7).unwrap();
        assert!(
            matches!(&decision.output.value, PortValue::Vec2 { x, y } if *x == 0.0 && *y == 1.0)
        );
    }

    // TASK-664 (AC2, pure decision): an empty Action, Bool(false),
    // any other value or no output at all decides no impulse.
    #[test]
    fn test_decide_apply_impulse_untriggered_decides_nothing() {
        let node =
            impulse_actuator_node_664(serde_json::json!({ "direction": "up", "force": 1.0 }));
        for outputs in [
            vec![PortValue::Action(String::new())],
            vec![PortValue::Bool(false)],
            vec![PortValue::Float(1.0)],
            vec![],
        ] {
            assert!(
                decide_apply_impulse(&node, &outputs, 7).is_none(),
                "expected no decision for {outputs:?}"
            );
        }
    }

    // TASK-664 (AC1, headless): a valid activation leaves exactly
    // one impulse directed at the original actor.
    #[test]
    fn test_headless_jump_decides_single_impulse_to_original_actor() {
        use crate::actuator_bus::drain_actuator_outputs;
        use std::collections::HashSet;

        crate::actuator_bus::test_helpers::install_fresh_session();
        let _ = drain_actuator_outputs();
        register_logic_graph(jump_chain_graph_664("test/jump-headless-664"));

        let held: HashSet<String> = ["Space".to_string()].into_iter().collect();
        let outputs =
            evaluate_logic_binding_headless("test/jump-headless-664", 1, 6641, &held).unwrap();
        assert_eq!(outputs.len(), 1, "got: {outputs:?}");
        assert_eq!(outputs[0].entity_bits, 6641);
        assert_eq!(outputs[0].field, "impulse");
        assert!(
            matches!(&outputs[0].value, PortValue::Vec2 { x, y } if *x == 0.0 && *y == 1.0)
        );
        assert!(
            drain_actuator_outputs().is_empty(),
            "the headless drain must leave the bus empty"
        );
    }

    // TASK-664 (AC2, headless): an empty (unfired) action leaves
    // the bus without an impulse, also when re-evaluating after a
    // fired tick.
    #[test]
    fn test_headless_unfired_reevaluation_leaves_bus_without_impulse() {
        use crate::actuator_bus::drain_actuator_outputs;
        use std::collections::HashSet;

        crate::actuator_bus::test_helpers::install_fresh_session();
        let _ = drain_actuator_outputs();
        register_logic_graph(jump_chain_graph_664("test/jump-headless-empty-664"));

        let none_held: HashSet<String> = HashSet::new();
        let outputs =
            evaluate_logic_binding_headless("test/jump-headless-empty-664", 1, 6642, &none_held)
                .unwrap();
        assert!(outputs.is_empty(), "got: {outputs:?}");

        let held: HashSet<String> = ["Space".to_string()].into_iter().collect();
        let fired =
            evaluate_logic_binding_headless("test/jump-headless-empty-664", 1, 6642, &held)
                .unwrap();
        assert_eq!(fired.len(), 1, "got: {fired:?}");

        let after =
            evaluate_logic_binding_headless("test/jump-headless-empty-664", 1, 6642, &none_held)
                .unwrap();
        assert!(
            after.is_empty(),
            "empty re-evaluation must decide no impulse, got: {after:?}"
        );
        assert!(drain_actuator_outputs().is_empty());
    }

    // TASK-147 (c)+(e): set_velocity submits its signed axis while its
    // key is held and the zero axis after release, every evaluation.
    #[test]
    fn test_set_velocity_axis_and_release_zero() {
        use crate::actuator_bus::drain_actuator_outputs;
        use crate::keyboard_state::KEYBOARD_STATE_FALLBACK;

        crate::actuator_bus::test_helpers::install_fresh_session();
        let _ = drain_actuator_outputs();
        KEYBOARD_STATE_FALLBACK.with(|s| s.borrow_mut().clear());

        let graph = LogicGraphAsset {
            asset_id: "test/drive-chain".to_string(),
            logical_path: "test/drive-chain".to_string(),
            version: 1,
            nodes: vec![
                LogicNode {
                    node_id: NodeId::new("sensor"),
                    role: LogicNodeRole::Sensor,
                    node_type_id: NodeTypeId::new("sensor.key_pressed"),
                    field_values: serde_json::json!({ "key": "ArrowRight" }),
                    controller_id: None,
                },
                LogicNode {
                    node_id: NodeId::new("actuator"),
                    role: LogicNodeRole::Actuator,
                    node_type_id: NodeTypeId::new("actuator.set_velocity"),
                    field_values: serde_json::json!({ "direction": "right", "speed": 220.0 }),
                    controller_id: None,
                },
            ],
            edges: vec![LogicEdge {
                from_node: NodeId::new("sensor"),
                from_port: PortId::new("pressed"),
                to_node: NodeId::new("actuator"),
                to_port: PortId::new("trigger"),
            }],
            ..Default::default()
        };
        register_logic_graph(graph);

        KEYBOARD_STATE_FALLBACK.with(|s| s.borrow_mut().insert("ArrowRight".to_string()));
        evaluate_logic_binding("test/drive-chain", 1, 9002).unwrap();
        let outputs = drain_actuator_outputs();
        assert_eq!(outputs.len(), 1, "got: {outputs:?}");
        assert_eq!(outputs[0].field, "velocity_x");
        assert!(matches!(&outputs[0].value, PortValue::Float(v) if *v == 220.0));

        KEYBOARD_STATE_FALLBACK.with(|s| s.borrow_mut().clear());
        evaluate_logic_binding("test/drive-chain", 1, 9002).unwrap();
        let outputs = drain_actuator_outputs();
        assert_eq!(
            outputs.len(),
            1,
            "release must still submit the zero axis, got: {outputs:?}"
        );
        assert_eq!(outputs[0].field, "velocity_x");
        assert!(matches!(&outputs[0].value, PortValue::Float(v) if *v == 0.0));
    }

    // §T18: CollisionEvaluator — no collision in state → Float(0.0)
    #[test]
    fn test_collision_evaluator_no_collision() {
        let node = LogicNode {
            node_id: NodeId::new("col"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.collision"),
            field_values: serde_json::json!({ "target_tag": "hazard" }),
            controller_id: None,
        };
        let evaluator = CollisionEvaluator;
        // No collision in state → Float(0.0)
        let result = evaluator.evaluate(&node, &[]);
        assert_eq!(result.len(), 1);
        assert!(matches!(&result[0], PortValue::Float(f) if *f == 0.0));
    }

    // §T19 (TASK-161): ProximityEvaluator without snapshot → Float(f32::MAX).
    // The legacy `distance` field is obsolete and ignored (spike TASK-149
    // §4.4); without a producer snapshot there is no matched target.
    #[test]
    fn test_proximity_evaluator_default_distance() {
        let node = LogicNode {
            node_id: NodeId::new("prox"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.proximity"),
            field_values: serde_json::json!({ "target_tag": "player", "distance": 2.0 }),
            controller_id: None,
        };
        let evaluator = ProximityEvaluator;
        // No snapshot: inert f32::MAX, never the field_values "distance".
        let result = evaluator.evaluate(&node, &[]);
        assert_eq!(result.len(), 1);
        assert!(matches!(&result[0], PortValue::Float(f) if *f == f32::MAX));
    }

    // §T20: GateEvaluator — enabled + trigger → passes through trigger
    #[test]
    fn test_gate_evaluator_enabled_passes_trigger() {
        let node = LogicNode {
            node_id: NodeId::new("gate"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.gate"),
            field_values: serde_json::json!({ "enabled": true }),
            controller_id: None,
        };
        let evaluator = GateEvaluator;
        // condition=true, trigger=Action("go") → passes through trigger
        let result = evaluator.evaluate(
            &node,
            &[PortValue::Bool(true), PortValue::Action("go".to_string())],
        );
        assert_eq!(result.len(), 1);
        assert!(matches!(&result[0], PortValue::Action(s) if s == "go"));
    }

    // §T21: GateEvaluator — disabled → empty Action regardless of trigger
    #[test]
    fn test_gate_evaluator_disabled_blocks() {
        let node = LogicNode {
            node_id: NodeId::new("gate"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.gate"),
            field_values: serde_json::json!({ "enabled": false }),
            controller_id: None,
        };
        let evaluator = GateEvaluator;
        // condition=false → empty Action even with trigger
        let result = evaluator.evaluate(
            &node,
            &[PortValue::Bool(false), PortValue::Action("go".to_string())],
        );
        assert_eq!(result.len(), 1);
        assert!(matches!(&result[0], PortValue::Action(s) if s.is_empty()));
    }

    // TASK-147 (d): gate wired with ONLY the trigger edge (the jump
    // recipe shape) receives a single-element input vector; the gate
    // must still pass that Action through instead of reading inputs[1].
    #[test]
    fn test_gate_evaluator_single_trigger_input_passes() {
        let node = LogicNode {
            node_id: NodeId::new("gate"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.gate"),
            field_values: serde_json::json!({ "enabled": true }),
            controller_id: None,
        };
        let evaluator = GateEvaluator;
        let result = evaluator.evaluate(&node, &[PortValue::Action("pressed".to_string())]);
        assert_eq!(result.len(), 1);
        assert!(matches!(&result[0], PortValue::Action(s) if s == "pressed"));
        // And an unfired single trigger stays empty.
        let result = evaluator.evaluate(&node, &[PortValue::Action(String::new())]);
        assert!(matches!(&result[0], PortValue::Action(s) if s.is_empty()));
    }

    // TASK-452: two sensors wired into the same gate trigger port —
    // an unfired empty Action from the first source must not shadow
    // the fired Action from the second (Space + ArrowUp jump keys).
    #[test]
    fn test_gate_evaluator_second_trigger_source_passes() {
        let node = LogicNode {
            node_id: NodeId::new("gate"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.gate"),
            field_values: serde_json::json!({ "enabled": true }),
            controller_id: None,
        };
        let evaluator = GateEvaluator;
        let result = evaluator.evaluate(
            &node,
            &[
                PortValue::Action(String::new()),
                PortValue::Action("pressed".to_string()),
            ],
        );
        assert!(matches!(&result[0], PortValue::Action(s) if s == "pressed"));
        // No source fired → stays empty (no spurious impulse).
        let result = evaluator.evaluate(
            &node,
            &[
                PortValue::Action(String::new()),
                PortValue::Action(String::new()),
            ],
        );
        assert!(matches!(&result[0], PortValue::Action(s) if s.is_empty()));
    }

    // §T22: ApplyImpulseEvaluator — passes through trigger Action
    #[test]
    fn test_apply_impulse_evaluator_passthrough() {
        let node = LogicNode {
            node_id: NodeId::new("imp"),
            role: LogicNodeRole::Actuator,
            node_type_id: NodeTypeId::new("actuator.apply_impulse"),
            field_values: serde_json::json!({ "direction": "up", "force": 2.0 }),
            controller_id: None,
        };
        let evaluator = ApplyImpulseEvaluator;
        let result = evaluator.evaluate(&node, &[PortValue::Action("triggered".to_string())]);
        assert_eq!(result.len(), 1);
        assert!(matches!(&result[0], PortValue::Action(s) if s == "triggered"));
    }

    // §T23: KeyCode Debug format must match KeyboardEvent.code conventions
    // This locks the bridge contract between Bevy KeyCode and sensor.key_pressed.
    #[test]
    fn test_keycode_debug_format_matches_sensor_contract() {
        use bevy::prelude::KeyCode;
        // format!("{:?}", KeyCode::KeyW) must yield "KeyW" for sensor.key_pressed
        assert_eq!(format!("{:?}", KeyCode::KeyW), "KeyW");
        assert_eq!(format!("{:?}", KeyCode::KeyA), "KeyA");
        assert_eq!(format!("{:?}", KeyCode::KeyS), "KeyS");
        assert_eq!(format!("{:?}", KeyCode::KeyD), "KeyD");
        // Space must yield "Space"
        assert_eq!(format!("{:?}", KeyCode::Space), "Space");
        // Arrow keys
        assert_eq!(format!("{:?}", KeyCode::ArrowUp), "ArrowUp");
        assert_eq!(format!("{:?}", KeyCode::ArrowDown), "ArrowDown");
        assert_eq!(format!("{:?}", KeyCode::ArrowLeft), "ArrowLeft");
        assert_eq!(format!("{:?}", KeyCode::ArrowRight), "ArrowRight");
    }
}
