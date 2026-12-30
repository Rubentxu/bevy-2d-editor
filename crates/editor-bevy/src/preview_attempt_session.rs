//! Play-attempt session lifecycle for Preview (TASK-658, R24-08c).
//!
//! Extracted from `preview_runtime` (R24-08c): restarting or ending
//! an attempt coordinated the movement clock, jump-edge memory, held
//! keyboard state and fixed-step accumulator inline in the
//! presentation module, beside the sprite/visual resources
//! (diagnostics: TASK-656; texture resolution: TASK-657). This
//! private submodule — registered by `preview_runtime` via
//! `#[path]` so the crate root stays untouched — now groups the
//! whole attempt cycle:
//!
//! - session gates and host controls ([`play_simulating`],
//!   [`play_ready`], [`set_play_paused`], [`request_play_step`],
//!   [`play_session`], `clear_step_request`);
//! - attempt teardown ([`release_attempt_artifacts`]:
//!   despawn of unnamed play-spawned fragments, sensor/animation
//!   queues, actuator drain) and input clearing
//!   ([`clear_attempt_inputs`]);
//! - the Enter/Exit/restart request consumer
//!   ([`process_play_mode_request`]), loading completion
//!   ([`complete_play_attempt_load`]) and the attempt-tagged match
//!   reset ([`MatchResetRequested`], [`apply_match_reset_request`]).
//!
//! Behaviour, system registration order and WASM contracts are
//! unchanged: `preview_runtime` still registers these systems in
//! the same positions (`add_preview_gameplay_systems`,
//! `start_engine`) and re-exports the public names. The authored
//! document is read (fingerprint/snapshot) but never mutated here —
//! exiting Play restores transforms and computes deltas exactly as
//! before.

use std::collections::HashSet;

use bevy::prelude::*;

use gameplay_runtime::{JumpState, MatchState, reset_match_state};

use crate::document::SceneDocument;
use crate::state::{PLAY_MODE_REQUEST_FALLBACK, PlayModeRequest, mark_dirty};
use crate::{
    PlayMode, PlayPhase, PlaySession, SceneDocumentState, SceneEntity, SceneInstanceChild,
    TransformSnapshot,
};

use super::{
    AmbiguousMovementActors, AnimationPlayback, EditorComponent, PreviewStepAccumulator,
    ambiguous_movement_actor_names, capture_tunable_baselines_internal,
    compute_runtime_deltas_internal,
};

/// RunIf gate for every simulation system (TASK-626 AC3): true only
/// once the attempt is `Ready` — resources resolved and match state
/// captured — and not paused (or a one-step advance covers this
/// frame). The first tick therefore cannot precede ready. Worlds
/// without a [`PlaySession`] resource (bare test apps that set
/// `PlayMode::Playing` directly) keep the legacy mode-only gate.
pub fn play_simulating(
    mode: Res<PlayMode>,
    session: Option<Res<PlaySession>>,
    stack: Option<Res<crate::screen_flow::ScreenStack>>,
) -> bool {
    // TASK-630 (SES-02): an open screen (pause/settings over the
    // root) freezes simulation by gating alone — the attempt under
    // it is untouched (same generation, still Ready), unlike an
    // Exit. The host pause flag ([`set_play_paused`]) ANDs with
    // this: either one frozen keeps the world frozen.
    if stack.as_deref().is_some_and(|s| s.blocks_simulation()) {
        return false;
    }
    match session.as_deref() {
        Some(session) => *mode == PlayMode::Playing && session.is_simulating(),
        None => *mode == PlayMode::Playing,
    }
}

/// RunIf gate for ready-only observers (match-state publishing): true
/// in `Ready` even while paused. Same legacy fallback as
/// [`play_simulating`].
pub fn play_ready(mode: Res<PlayMode>, session: Option<Res<PlaySession>>) -> bool {
    match session.as_deref() {
        Some(session) => *mode == PlayMode::Playing && session.is_ready(),
        None => *mode == PlayMode::Playing,
    }
}

/// Host/test control (TASK-626 AC3): pause or resume simulation inside
/// a ready attempt. No-op when no session resource is installed.
/// Pausing never touches the document or the attempt generation.
pub fn set_play_paused(world: &mut World, paused: bool) {
    if let Some(mut session) = world.get_resource_mut::<PlaySession>() {
        session.paused = paused;
        if !paused {
            session.step_requested = false;
        }
    }
}

/// Host/test control (TASK-626 AC3): advance exactly one simulation
/// frame while paused. The request is consumed at frame end
/// ([`clear_step_request`]), so repeated frames without a new request
/// stay frozen and one request never duplicates a tick or a jump
/// edge. No-op unless a ready attempt is paused.
pub fn request_play_step(world: &mut World) {
    if let Some(mut session) = world.get_resource_mut::<PlaySession>() {
        if session.phase == PlayPhase::Ready && session.paused {
            session.step_requested = true;
        }
    }
}

/// Snapshot of the installed play session, if any (TASK-626).
pub fn play_session(world: &World) -> Option<PlaySession> {
    world.get_resource::<PlaySession>().cloned()
}

// ─────────────────────────────────────────────────────────────────────────────
// TASK-788: bridge-queued play controls + per-tick inspection.
//
// Free `#[wasm_bindgen]` controls cannot reach the world's ECS
// resources, so pause/step requests from the GUI stage in the
// session staging vec (`pending_play_controls`, the TASK-423
// stance; thread-local fallback only for session-less bare apps)
// and `apply_queued_play_controls` folds them into the installed
// `PlaySession` in `PreUpdate`, ahead of every simulation system.
// The one-step request keeps the TASK-626 end-of-frame consumption
// (`clear_step_request` in `Last`), so a queued step can never
// duplicate a tick or a jump edge.
// ─────────────────────────────────────────────────────────────────────────────

thread_local! {
    /// Queued pause flag from the bridge; `Some(true)` pauses,
    /// `Some(false)` resumes. Consumed every frame by
    /// [`apply_queued_play_controls`] and cleared on Enter/Exit so a
    /// stale request never leaks into the next attempt (TASK-788
    /// AC3: a second run starts without states of the previous one).
    static PLAY_PAUSED_REQUEST_FALLBACK: std::cell::RefCell<Option<bool>> =
        const { std::cell::RefCell::new(None) };
    /// Queued one-tick advance while paused. Consumed into
    /// `PlaySession.step_requested` by [`apply_queued_play_controls`]
    /// and cleared on Enter/Exit.
    static PLAY_STEP_REQUEST_FALLBACK: std::cell::RefCell<bool> =
        const { std::cell::RefCell::new(false) };
}

/// Stage one bridge play-control op (TASK-788): session-first
/// (`pending_play_controls`, drained by the owning world whatever
/// thread the executor lands it on), thread-local fallback when
/// no session is installed (bare test apps). Returns false when
/// only the fallback was written.
fn stage_play_control(op: serde_json::Value) -> bool {
    crate::ports_bridge::with_session_mut(|sess| {
        sess.preview_inspector_mut().pending_play_controls.push(op);
    })
    .is_some()
}

/// Bridge control (TASK-788): queue a pause (`true`) / resume
/// (`false`) for the owning world's next frame. Latest request
/// wins; the world applies it in `PreUpdate`.
pub fn queue_play_paused(paused: bool) {
    if !stage_play_control(serde_json::json!({ "pause": paused })) {
        PLAY_PAUSED_REQUEST_FALLBACK.with(|r| *r.borrow_mut() = Some(paused));
    }
}

/// Bridge control (TASK-788): queue exactly one simulation tick
/// while paused. Repeated queues before the next frame coalesce
/// into the single `step_requested` flag (consumed at frame end).
pub fn queue_play_step() {
    if !stage_play_control(serde_json::json!({ "step": true })) {
        PLAY_STEP_REQUEST_FALLBACK.with(|r| *r.borrow_mut() = true);
    }
}

fn clear_queued_play_controls() {
    PLAY_PAUSED_REQUEST_FALLBACK.with(|r| *r.borrow_mut() = None);
    PLAY_STEP_REQUEST_FALLBACK.with(|r| *r.borrow_mut() = false);
    let _ = crate::ports_bridge::with_session_mut(|sess| {
        sess.preview_inspector_mut().pending_play_controls.clear();
    });
}

/// Drain queued bridge controls: the session staging vec (in
/// queue order) plus the thread-local fallback slots. Returns
/// `(paused_override, step_requested)` folded in queue order.
/// The staging vec drains through the `PortsRoot` resource when
/// the world carries one (the `process_play_mode_request`
/// precedent): the composition root itself is thread-local
/// installed, so a `PreUpdate` system the multi-threaded executor
/// lands on a pool thread could not see it — the resource view
/// is the same root, reachable from any thread. Without the
/// resource the bridge seam (same-thread installs) is used. A
/// contended session lock leaves the vec staged for next frame.
fn drain_queued_play_controls(
    ports: Option<&editor_model::ports::CompositionRoot>,
) -> (Option<bool>, bool) {
    let mut paused: Option<bool> = PLAY_PAUSED_REQUEST_FALLBACK.with(|r| r.borrow_mut().take());
    let mut step = PLAY_STEP_REQUEST_FALLBACK.with(|r| {
        let mut slot = r.borrow_mut();
        let was = *slot;
        *slot = false;
        was
    });
    let staged = match ports {
        Some(root) => {
            root.with_session_mut(|sess| {
                std::mem::take(&mut sess.preview_inspector_mut().pending_play_controls)
            })
            .unwrap_or_default()
        }
        None => crate::ports_bridge::with_session_mut(|sess| {
            std::mem::take(&mut sess.preview_inspector_mut().pending_play_controls)
        })
        .unwrap_or_default(),
    };
    for op in &staged {
        if let Some(p) = op.get("pause").and_then(|v| v.as_bool()) {
            paused = Some(p);
            if !p {
                step = false;
            }
        }
        if op.get("step").and_then(|v| v.as_bool()) == Some(true) {
            step = true;
        }
    }
    (paused, step)
}

/// Fold queued bridge pause/step requests into the installed
/// `PlaySession` (TASK-788). Runs in `PreUpdate` so the pause gate
/// and the one-step advance are settled before any simulation
/// system reads them this frame. Pause changes mirror
/// [`set_play_paused`] semantics (resuming drops a pending step);
/// a step request only arms when a ready attempt is paused
/// (`request_play_step` semantics). No-op without a session.
pub(super) fn apply_queued_play_controls(
    mut session: Option<ResMut<PlaySession>>,
    ports: Option<Res<crate::ports_bridge::PortsRoot>>,
) {
    let (paused_req, step_req) =
        drain_queued_play_controls(ports.as_deref().map(|p| &p.0));
    let Some(mut session) = session.as_deref_mut() else {
        return;
    };
    if let Some(paused) = paused_req {
        session.paused = paused;
        if !paused {
            session.step_requested = false;
        }
    }
    if step_req && session.phase == PlayPhase::Ready && session.paused {
        session.step_requested = true;
    }
}

/// TASK-788 AC3: a fresh attempt starts without the previous run's
/// runtime events or apply-back state — drop the pending runtime
/// deltas and the logic-activation ring in the session. Baselines
/// are re-captured for the new attempt by the load-completion path,
/// so no stale comparison survives either. No-op when no session
/// is installed (bare test apps).
fn clear_previous_attempt_runtime_state() {
    let _ = crate::ports_bridge::with_session_mut(|sess| {
        sess.runtime_delta_buffer_mut().clear();
        sess.logic_activation_ring_mut().clear();
    });
}

/// Per-tick inspection snapshot of the live attempt (TASK-788 AC1).
///
/// Pure read of the world: the attempt session (phase/paused/
/// attempt), the `MatchState` tick + score/resources, the player
/// actor (name, pose, velocity/grounded when a velocity carrier is
/// present), the play camera pose, and the held gameplay input.
/// Every field is transient runtime state — the snapshot names the
/// split explicitly (`transient` vs `persistent`): the authored
/// document, selection, zoom and history live on the editor side
/// and are never mutated by a tick. Returns a `phase: "edit"`
/// skeleton (tick 0, nulls) when no attempt is installed, so the
/// GUI probe always answers honestly instead of inventing values.
pub fn play_tick_inspection(world: &World) -> serde_json::Value {
    use gameplay_runtime::components::{PlatformBody, PlatformProfile};
    use gameplay_runtime::{MatchState, PlayerController};

    let session = world.get_resource::<PlaySession>().cloned().unwrap_or_default();
    let (tick, score, total_pickups, outcome) =
        match world.get_resource::<MatchState>() {
            Some(m) => (m.tick, m.score, m.total_pickups, m.outcome.as_str()),
            None => (0, 0, 0, "playing"),
        };

    // Player actor: first entity carrying PlayerController.
    let mut actor = serde_json::Value::Null;
    let mut inventory = serde_json::Map::new();
    for entity in world.iter_entities() {
        let entity = entity.id();
        if world.get::<PlayerController>(entity).is_none() {
            continue;
        }
        let (x, y) = match world.get::<Transform>(entity) {
            Some(t) => (t.translation.x, t.translation.y),
            None => (0.0, 0.0),
        };
        let name = world
            .get::<Name>(entity)
            .map(|n| n.as_str().to_string())
            .unwrap_or_else(|| "Player".to_string());
        let (vx, vy, grounded) = match world.get::<super::Velocity>(entity) {
            Some(v) => (
                serde_json::json!(v.linvel.x),
                serde_json::json!(v.linvel.y),
                serde_json::json!(v.grounded),
            ),
            None => match world.get::<PlatformBody>(entity) {
                Some(b) => (
                    serde_json::json!(b.velocity[0]),
                    serde_json::json!(b.velocity[1]),
                    serde_json::json!(b.grounded),
                ),
                None => (
                    serde_json::Value::Null,
                    serde_json::Value::Null,
                    serde_json::Value::Null,
                ),
            },
        };
        // TASK-789: authored gravity rides the same snapshot so
        // the debug view (cinta/tick/estado) shows it synced
        // with the tick; `null` when the actor has no profile.
        let gravity = world.get::<PlatformProfile>(entity).map(|p| p.gravity);
        actor = serde_json::json!({
            "name": name,
            "x": x,
            "y": y,
            "vx": vx,
            "vy": vy,
            "grounded": grounded,
            "gravity": gravity,
        });
        if let Some(inv) = world.get::<gameplay_runtime::Inventory>(entity) {
            inventory = inv
                .balances
                .iter()
                .map(|(k, v)| (k.clone(), serde_json::json!(v)))
                .collect();
        }
        break;
    }

    // Play camera pose (first Camera2d), when one is spawned.
    let mut camera = serde_json::Value::Null;
    for entity in world.iter_entities() {
        let entity = entity.id();
        if world.get::<Camera2d>(entity).is_some() {
            if let Some(t) = world.get::<Transform>(entity) {
                camera = serde_json::json!({ "x": t.translation.x, "y": t.translation.y });
            }
            break;
        }
    }

    let (left, right, jump) = match world.get_resource::<ButtonInput<KeyCode>>() {
        Some(keys) => (
            keys.pressed(KeyCode::ArrowLeft) || keys.pressed(KeyCode::KeyA),
            keys.pressed(KeyCode::ArrowRight) || keys.pressed(KeyCode::KeyD),
            keys.pressed(KeyCode::Space),
        ),
        None => (false, false, false),
    };
    let jump_edge_pending = world
        .get_resource::<JumpState>()
        .map(|j| j.pending_edge)
        .unwrap_or(false);

    serde_json::json!({
        "attempt": session.attempt,
        "phase": phase_name(session.phase),
        "paused": session.paused,
        "tick": tick,
        "actor": actor,
        "camera": camera,
        "input": {
            "left": left,
            "right": right,
            "jump": jump,
            "jump_edge_pending": jump_edge_pending,
        },
        "resources": {
            "score": score,
            "total_pickups": total_pickups,
            "outcome": outcome,
            "inventory": inventory,
        },
        "transient": ["tick", "actor", "camera", "input", "resources"],
        "persistent": ["document", "selection", "zoom", "history"],
    })
}

/// Typed per-tick tape frame for cross-profile first-divergence
/// comparison (TASK-789 AC1/AC2).
///
/// Pure read of the world at tape index `tick` (the caller owns
/// the index: replay-relative, so warm-up frames never fork the
/// tape — the same stance as the replay digest). Actors are
/// every named transform; velocity/grounded come from the
/// preview `Velocity` carrier when present, else the platform
/// `PlatformBody`; gravity from `PlatformProfile`; animation
/// from the world's `AnimationPlayback` states keyed by actor
/// name (absent state = not observed, never invented). Events
/// are the Lab events stamped with the current Lab tick, in
/// log order — the observable system order for the tick.
/// Worlds without a `LabState` report `events: None` (the leg
/// does not observe the stream). The authored document is
/// never mutated.
pub fn capture_tick_frame(
    world: &World,
    tick: u64,
) -> gameplay_runtime::first_divergence::TickFrame {
    use std::collections::BTreeMap;

    use gameplay_runtime::components::{PlatformBody, PlatformProfile};
    use gameplay_runtime::first_divergence::{ActorFrame, AnimationFrame, TickFrame};
    use gameplay_runtime::{EnemyDirection, Inventory, LabState, MatchState};

    // Animation states first (owned copy): the resource borrow
    // must not span the entity walk below.
    let animations: std::collections::HashMap<String, AnimationFrame> = world
        .get_resource::<AnimationPlayback>()
        .map(|playback| {
            playback
                .states
                .iter()
                .map(|(name, state)| {
                    (
                        name.clone(),
                        AnimationFrame {
                            playing: state.playing,
                            frame_index: state.frame_index.map(|i| i as u32),
                        },
                    )
                })
                .collect()
        })
        .unwrap_or_default();

    let mut actors: BTreeMap<String, ActorFrame> = BTreeMap::new();
    let mut inventory: BTreeMap<String, BTreeMap<String, i32>> = BTreeMap::new();
    for entity in world.iter_entities() {
        let entity = entity.id();
        let (Some(name), Some(transform)) =
            (world.get::<Name>(entity), world.get::<Transform>(entity))
        else {
            continue;
        };
        let name = name.as_str().to_string();
        let (velocity, grounded) = match world.get::<super::Velocity>(entity) {
            Some(v) => (Some([v.linvel.x, v.linvel.y]), Some(v.grounded)),
            None => match world.get::<PlatformBody>(entity) {
                Some(b) => (Some(b.velocity), Some(b.grounded)),
                None => (None, None),
            },
        };
        actors.insert(
            name.clone(),
            ActorFrame {
                translation: transform.translation.to_array(),
                velocity,
                grounded,
                gravity: world.get::<PlatformProfile>(entity).map(|p| p.gravity),
                enemy_direction: world.get::<EnemyDirection>(entity).map(|d| d.0),
                animation: animations.get(&name).copied(),
            },
        );
        if let Some(inv) = world.get::<Inventory>(entity) {
            inventory.insert(name, inv.balances.clone());
        }
    }

    let mut camera = None;
    for entity in world.iter_entities() {
        let entity = entity.id();
        if world.get::<Camera2d>(entity).is_some() {
            if let Some(t) = world.get::<Transform>(entity) {
                camera = Some([t.translation.x, t.translation.y]);
            }
            break;
        }
    }

    let (score, total_pickups, outcome) = match world.get_resource::<MatchState>() {
        Some(m) => (m.score, m.total_pickups, m.outcome.as_str().to_string()),
        None => (0, 0, "playing".to_string()),
    };

    let events = world.get_resource::<LabState>().map(|lab| {
        let current = lab.tick();
        lab.events()
            .iter()
            .filter(|e| e.tick == current)
            .map(|e| format!("{} {:?}", e.behavior, e.kind))
            .collect()
    });

    TickFrame {
        tick,
        actors,
        camera,
        score,
        total_pickups,
        outcome,
        inventory: Some(inventory),
        events,
    }
}

fn phase_name(phase: PlayPhase) -> &'static str {
    match phase {
        PlayPhase::Edit => "edit",
        PlayPhase::Loading => "loading",
        PlayPhase::Ready => "ready",
        PlayPhase::Failed => "failed",
    }
}

/// Frame-end publisher (TASK-788): refresh the bridge-visible
/// inspection snapshot after the simulation frame (and the
/// one-step consumption) settled, so the GUI always reads the
/// post-tick state. Exclusive because the pure snapshot reads the
/// whole world; runs in `Last` next to `clear_step_request`.
pub(super) fn publish_play_tick_inspection(world: &mut World) {
    let snapshot = play_tick_inspection(world);
    // Same cross-thread stance as the drain: prefer the world's
    // `PortsRoot` resource view of the session; fall back to the
    // thread-local bridge seam (bare apps, same-thread executor).
    let published = world
        .get_resource::<crate::ports_bridge::PortsRoot>()
        .and_then(|root| {
            root.0.with_session_mut(|sess| {
                sess.preview_inspector_mut().play_tick_inspection = snapshot.clone();
            })
        })
        .is_some();
    if !published {
        crate::preview_inspector::set_play_tick_inspection(snapshot);
    }
}

/// Frame-end consumption of a one-step advance (TASK-626): runs in
/// `Last` so every system of the step frame observed the request
/// exactly once.
pub(super) fn clear_step_request(mut session: Option<ResMut<PlaySession>>) {
    if let Some(mut session) = session.as_deref_mut() {
        session.step_requested = false;
    }
}

/// Stable fingerprint of a document's serialized bytes (TASK-626):
/// taken at Enter and re-checked at load completion so an attempt
/// never captures a world built from a different document revision
/// than the one it started loading.
pub(super) fn document_fingerprint(doc: &SceneDocument) -> u64 {
    use std::hash::{Hash, Hasher};
    let bytes = serde_json::to_string(doc).unwrap_or_default();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// Release attempt-scoped artifacts (TASK-626 AC2): despawn unnamed
/// non-scene entities spawned during play (pickup bursts and other
/// unnamed fragments — `SceneEntity` actors belong to the Edit
/// rebuild, named rig entities to their own sync), drop sensor edge
/// memory, drop queued animation intents, and drain the session
/// actuator bus + staged bridge animation requests so nothing
/// produced by the ending attempt can be consumed by the next one.
fn release_attempt_artifacts(
    commands: &mut Commands,
    ephemeral: &Query<
        (bevy::prelude::Entity, Option<&Name>),
        (With<Transform>, Without<SceneEntity>, Without<Camera2d>),
    >,
    mut sensor_cache: Option<ResMut<crate::sensor_state_cache::SensorStateCache>>,
    mut playback: Option<ResMut<AnimationPlayback>>,
) {
    for (entity, name) in ephemeral.iter() {
        if name.is_none() {
            commands.entity(entity).despawn();
        }
    }
    if let Some(mut cache) = sensor_cache.as_deref_mut() {
        cache.retain_entities(&HashSet::new());
    }
    if let Some(mut playback) = playback.as_deref_mut() {
        playback.clear_pending_requests();
    }
    let _ = crate::ports_bridge::with_session_mut(|s| {
        s.runtime_actuator_outputs_mut().drain();
    });
    let _ = crate::ports_bridge::with_runtime_mut(|s| {
        s.preview_inspector_mut().pending_animation_requests.clear();
    });
}

/// TASK-576 (AC2) input clearing shared by Exit and attempt teardown:
/// held action inputs, the jump edge memory and both fixed-step
/// accumulators, so no stale input or partial step leaks across the
/// attempt boundary.
fn clear_attempt_inputs(
    mut movement_clock: Option<ResMut<gameplay_runtime::MovementClock>>,
    mut jump_state: Option<ResMut<gameplay_runtime::JumpState>>,
    mut keys: Option<ResMut<ButtonInput<KeyCode>>>,
    mut step_acc: Option<ResMut<PreviewStepAccumulator>>,
) {
    if let Some(mut clock) = movement_clock.as_deref_mut() {
        clock.reset();
    }
    if let Some(mut jump) = jump_state.as_deref_mut() {
        jump.space_was_pressed = false;
        jump.pending_edge = false;
    }
    if let Some(mut keys) = keys.as_deref_mut() {
        keys.release(KeyCode::ArrowLeft);
        keys.release(KeyCode::ArrowRight);
        keys.release(KeyCode::Space);
    }
    if let Some(mut acc) = step_acc.as_deref_mut() {
        acc.remainder = 0.0;
    }
}

/// Handles play mode enter/exit requests from WASM (TASK-626):
/// Enter begins (or restarts) an attempt in `Loading` — resources
/// resolve and the snapshot/baselines are captured by
/// [`complete_play_attempt_load`] once the authored world is rebuilt;
/// Exit ends the attempt (deltas + restore + release) or cancels a
/// still-loading one. Runs BEFORE process_commands so Enter
/// transitions are committed before editor commands are processed,
/// and Exit restores before rebuild_preview_world. A duplicate/late
/// Exit with no active attempt is discarded without touching
/// deltas, transforms or the dirty flag.
#[allow(clippy::too_many_arguments)]
pub(super) fn process_play_mode_request(
    mut commands: Commands,
    ports: Option<Res<crate::ports_bridge::PortsRoot>>,
    mut play_mode: ResMut<PlayMode>,
    mut snapshot: ResMut<TransformSnapshot>,
    mut session: Option<ResMut<PlaySession>>,
    doc_state: Option<Res<SceneDocumentState>>,
    // Hito 5 (bevy-engine-hardening): Bevy 0.19 enforces no-aliasing on
    // system parameters. Two queries filtered by the same `With<SceneEntity>`
    // are considered aliasing (the mutable one could invalidate the
    // immutable one) — even if the system only uses one at a time in
    // separate `match` arms. We use `ParamSet` to declare them as
    // mutually exclusive at runtime.
    mut scene_transforms: ParamSet<(
        Query<(bevy::prelude::Entity, &Transform), With<SceneEntity>>,
        Query<(bevy::prelude::Entity, &mut Transform), With<SceneEntity>>,
    )>,
    // ADR-0042: Query EditorComponent + SceneInstanceChild for tunable baseline capture.
    baseline_components: Query<(&EditorComponent, &SceneInstanceChild)>,
    // TASK-626: attempt-release queries/resources (despawn of unnamed
    // play-spawned fragments, sensor edge memory, queued animation
    // intents). Option params keep bare test apps alive.
    ephemeral_entities: Query<
        (bevy::prelude::Entity, Option<&Name>),
        (With<Transform>, Without<SceneEntity>, Without<Camera2d>),
    >,
    mut sensor_cache: Option<ResMut<crate::sensor_state_cache::SensorStateCache>>,
    mut playback: Option<ResMut<AnimationPlayback>>,
    // TASK-576 (AC2): mode change clears shared action inputs and the
    // fixed-step accumulators. Option params keep bare test apps that
    // never install the gameplay resources alive.
    mut movement_clock: Option<ResMut<gameplay_runtime::MovementClock>>,
    mut jump_state: Option<ResMut<gameplay_runtime::JumpState>>,
    mut keys: Option<ResMut<ButtonInput<KeyCode>>>,
    mut step_acc: Option<ResMut<PreviewStepAccumulator>>,
) {
    // H2.5 Block G: dual-write read — session first, fallback to FALLBACK thread_local.
    // TASK-59 fix: flatten the session slot — with a registered session the
    // clone yields Some(None) while empty, which previously shadowed the
    // FALLBACK bus that `enter_play_mode`/`exit_play_mode` (editor-wasm)
    // write to, so bridge Play requests never engaged. Session slot still
    // wins whenever it holds a request; both slots are cleared below.
    let request: Option<PlayModeRequest> = ports
        .as_ref()
        .and_then(|p| p.0.with_session_mut(|s| s.runtime_play_mode_request_mut().clone()))
        .or_else(|| crate::ports_bridge::with_session_mut(|s| s.runtime_play_mode_request_mut().clone()))
        .and_then(|slot| slot)
            .or_else(|| PLAY_MODE_REQUEST_FALLBACK.with(|r| (*r.borrow()).clone()));

    // Working copy of the attempt session (TASK-626): bare apps with
    // no installed resource start from the default and get it
    // inserted by the write-back below, so the Loading → Ready flow
    // applies uniformly.
    let session_present = session.is_some();
    let mut sess: PlaySession = session.as_deref().map(|s| (*s).clone()).unwrap_or_default();
    macro_rules! write_back_session {
        () => {
            match session.as_deref_mut() {
                Some(slot) => *slot = sess.clone(),
                None => commands.insert_resource(sess.clone()),
            }
        };
    }

    match request {
        Some(PlayModeRequest::Enter) => {
            // TASK-788 AC3: every run starts clean — no queued
            // pause/step, pending deltas or activation events from a
            // previous attempt survive into this one.
            clear_queued_play_controls();
            clear_previous_attempt_runtime_state();
            // Restart semantics (TASK-626 AC1): Enter while an attempt
            // is active first tears that attempt down — restore its
            // snapshot (never re-snapshot live Play positions over the
            // authored spawn), release its artifacts, discard its
            // pending match reset — then begins a fresh attempt.
            // Deltas are NOT computed on restart: the interrupted
            // attempt produces no apply-back.
            let attempt_active = sess.phase == PlayPhase::Ready
                || sess.phase == PlayPhase::Loading
                || *play_mode == PlayMode::Playing;
            if attempt_active {
                if sess.attempt > 0 && snapshot.attempt == sess.attempt {
                    for (entity, mut transform) in scene_transforms.p1().iter_mut() {
                        if let Some(saved) = snapshot.transforms.get(&entity) {
                            *transform = *saved;
                        }
                    }
                }
                snapshot.transforms.clear();
                snapshot.attempt = 0;
                release_attempt_artifacts(
                    &mut commands,
                    &ephemeral_entities,
                    sensor_cache,
                    playback,
                );
                clear_attempt_inputs(
                    movement_clock,
                    jump_state,
                    keys,
                    step_acc,
                );
                *play_mode = PlayMode::Edit;
                commands.insert_resource(MatchResetRequested(0));
                mark_dirty();
            }

            sess.attempt += 1;
            sess.paused = false;
            sess.step_requested = false;
            sess.loading_frames = 0;
            sess.load_error = None;
            sess.document_fingerprint = None;
            // Resolve the document authority BEFORE confirming
            // anything (TASK-626 AC2): a production preview (state
            // resource installed) with no focused document is a
            // failed load — the attempt parks in `Failed` and no tick
            // ever runs for it. Bare worlds without a state resource
            // keep the legacy manual-spawn behaviour.
            match crate::scene_session::snapshot_active_doc() {
                Some(doc) => {
                    sess.document_fingerprint = Some(document_fingerprint(&doc));
                    sess.phase = PlayPhase::Loading;
                }
                None if doc_state.is_some() => {
                    sess.phase = PlayPhase::Failed;
                    sess.load_error =
                        Some("no active scene document to play".to_string());
                }
                None => {
                    sess.phase = PlayPhase::Loading;
                }
            }
            write_back_session!();
            clear_play_mode_request(ports.as_ref().map(|p| &p.0));
        }
        Some(PlayModeRequest::Exit) => {
            // TASK-788: queued bridge controls belong to the ending
            // attempt; drop them so none leaks into the next run.
            clear_queued_play_controls();
            // Only the attempt that owns the live snapshot may end
            // through the full path (TASK-626): a duplicate/late Exit
            // after the attempt already ended (or was superseded by a
            // restart) is discarded — no phantom deltas, no dirty.
            let owns_snapshot = sess.attempt > 0 && snapshot.attempt == sess.attempt;
            match (session_present, sess.phase) {
                (_, PlayPhase::Ready) if *play_mode == PlayMode::Playing => {
                    if owns_snapshot {
                        // v0.90 PR1: compute runtime deltas BEFORE
                        // restoring transforms, so the comparison reads
                        // the post-play-mode values from EditorComponent.
                        let now_ms = crate::time::now_millis();
                        let _count = compute_runtime_deltas_internal(
                            |instance_id| {
                                for (editor_comp, instance_child) in baseline_components.iter() {
                                    if instance_child.instance_id.as_str() == instance_id {
                                        return Some(editor_comp.0.clone());
                                    }
                                }
                                None
                            },
                            now_ms,
                        );
                        for (entity, mut transform) in scene_transforms.p1().iter_mut() {
                            if let Some(saved) = snapshot.transforms.get(&entity) {
                                *transform = *saved;
                            }
                        }
                    }
                    snapshot.transforms.clear();
                    snapshot.attempt = 0;
                    release_attempt_artifacts(
                        &mut commands,
                        &ephemeral_entities,
                        sensor_cache,
                        playback,
                    );
                    clear_attempt_inputs(
                        movement_clock,
                        jump_state,
                        keys,
                        step_acc,
                    );
                    *play_mode = PlayMode::Edit;
                    sess.phase = PlayPhase::Edit;
                    sess.paused = false;
                    sess.step_requested = false;
                    // TASK-571: Play may have despawned pickups and
                    // moved actors; dirtying makes the Edit rebuild
                    // respawn the authored world for the next attempt.
                    mark_dirty();
                    write_back_session!();
                }
                (_, PlayPhase::Loading) => {
                    // Cancel a still-loading attempt (TASK-626 AC2):
                    // nothing was captured, so no deltas and no
                    // restore; just release and return to Edit. A
                    // later Enter retries as a NEW attempt.
                    if owns_snapshot {
                        for (entity, mut transform) in scene_transforms.p1().iter_mut() {
                            if let Some(saved) = snapshot.transforms.get(&entity) {
                                *transform = *saved;
                            }
                        }
                    }
                    snapshot.transforms.clear();
                    snapshot.attempt = 0;
                    release_attempt_artifacts(
                        &mut commands,
                        &ephemeral_entities,
                        sensor_cache,
                        playback,
                    );
                    clear_attempt_inputs(
                        movement_clock,
                        jump_state,
                        keys,
                        step_acc,
                    );
                    commands.insert_resource(MatchResetRequested(0));
                    *play_mode = PlayMode::Edit;
                    sess.phase = PlayPhase::Edit;
                    sess.paused = false;
                    sess.step_requested = false;
                    write_back_session!();
                }
                (_, PlayPhase::Failed) => {
                    // Cancel a failed load (TASK-626 AC2): clears the
                    // error so a retry Enter starts clean; nothing was
                    // spawned or subscribed for this attempt.
                    sess.phase = PlayPhase::Edit;
                    sess.load_error = None;
                    sess.paused = false;
                    sess.step_requested = false;
                    write_back_session!();
                }
                (false, PlayPhase::Edit) if *play_mode == PlayMode::Playing => {
                    // Legacy bare world (no session resource was ever
                    // installed and PlayMode was set directly): keep
                    // the pre-TASK-626 Exit behaviour.
                    let now_ms = crate::time::now_millis();
                    let _count = compute_runtime_deltas_internal(
                        |instance_id| {
                            for (editor_comp, instance_child) in baseline_components.iter() {
                                if instance_child.instance_id.as_str() == instance_id {
                                    return Some(editor_comp.0.clone());
                                }
                            }
                            None
                        },
                        now_ms,
                    );
                    for (entity, mut transform) in scene_transforms.p1().iter_mut() {
                        if let Some(saved) = snapshot.transforms.get(&entity) {
                            *transform = *saved;
                        }
                    }
                    snapshot.transforms.clear();
                    snapshot.attempt = 0;
                    release_attempt_artifacts(
                        &mut commands,
                        &ephemeral_entities,
                        sensor_cache,
                        playback,
                    );
                    clear_attempt_inputs(
                        movement_clock,
                        jump_state,
                        keys,
                        step_acc,
                    );
                    *play_mode = PlayMode::Edit;
                    mark_dirty();
                }
                _ => {
                    // Late/duplicate Exit (TASK-626): discard. In
                    // particular, never append a second delta batch
                    // for an attempt that already ended.
                }
            }
            clear_play_mode_request(ports.as_ref().map(|p| &p.0));
        }
        None => {}
    }
}

/// Complete a `Loading` play attempt (TASK-626): once the authored
/// world has been rebuilt from the document the attempt started
/// with, snapshot transforms + tunable baselines, engage Playing and
/// queue the attempt-tagged match reset — all BEFORE any simulation
/// tick (the reset flips the session to `Ready` ahead of the step
/// chain in the same frame's ordering). Runs at least one full frame
/// in `Loading` with zero ticks. A document that changed or
/// disappeared mid-load restarts the load / fails the attempt
/// instead of capturing a mixed world.
#[allow(clippy::too_many_arguments)]
pub(super) fn complete_play_attempt_load(
    mut commands: Commands,
    ports: Option<Res<crate::ports_bridge::PortsRoot>>,
    // Option params: bare apps that register the gameplay bundle
    // without the preview resources (TASK-576 harness) must not fail
    // validation — completion is simply a no-op there.
    mut play_mode: Option<ResMut<PlayMode>>,
    mut snapshot: Option<ResMut<TransformSnapshot>>,
    mut session: Option<ResMut<PlaySession>>,
    doc_state: Option<Res<SceneDocumentState>>,
    scene_transforms: Query<(bevy::prelude::Entity, &Transform), With<SceneEntity>>,
    baseline_components: Query<(&EditorComponent, &SceneInstanceChild)>,
) {
    let (Some(mut sess), Some(mut play_mode), Some(mut snapshot)) = (
        session.as_deref_mut(),
        play_mode.as_deref_mut(),
        snapshot.as_deref_mut(),
    ) else {
        return;
    };
    if sess.phase != PlayPhase::Loading {
        return;
    }
    if sess.loading_frames == 0 {
        // One full frame in Loading: Enter never ticks on its own
        // frame, even when no rebuild is pending.
        sess.loading_frames = 1;
        return;
    }
    // Wait for the Edit rebuild to deliver the authored world the
    // fingerprint was taken from. Bare worlds without a document
    // state have no rebuild to wait for; drop their stale external
    // dirty flag so it cannot stick the load forever.
    let pending_rebuild = match doc_state.as_deref() {
        Some(state) => state.dirty || crate::scene_session::is_dirty(),
        None => false,
    };
    if pending_rebuild {
        return;
    }
    crate::scene_session::clear_dirty();
    if let Some(expected) = sess.document_fingerprint {
        match crate::scene_session::snapshot_active_doc() {
            Some(doc) if document_fingerprint(&doc) == expected => {}
            Some(_) => {
                // Document changed under the load: rebuild from the
                // new revision and capture against it, never mixed.
                sess.loading_frames = 0;
                sess.document_fingerprint =
                    crate::scene_session::snapshot_active_doc()
                        .map(|doc| document_fingerprint(&doc));
                mark_dirty();
                return;
            }
            None => {
                sess.phase = PlayPhase::Failed;
                sess.load_error = Some(
                    "active scene document disappeared during load".to_string(),
                );
                return;
            }
        }
    }
    // Capture from the freshly rebuilt authored world (TASK-571
    // spawn-then-reset order, now attempt-tagged).
    snapshot.transforms.clear();
    for (entity, transform) in scene_transforms.iter() {
        snapshot.transforms.insert(entity, *transform);
    }
    snapshot.attempt = sess.attempt;
    capture_tunable_baselines_internal(&baseline_components, ports.as_ref().map(|p| &p.0));
    *play_mode = PlayMode::Playing;
    commands.insert_resource(MatchResetRequested(sess.attempt));
}

/// Consume the play-mode request from BOTH buses (TASK-571).
///
/// `enter_play_mode`/`exit_play_mode` (editor-wasm) write only the
/// FALLBACK thread-local. The previous clear stopped at the session
/// slot whenever a session was installed (always in production), so
/// the FALLBACK request survived and `process_play_mode_request`
/// re-processed it every frame — re-snapshotting live Play positions
/// over the spawn snapshot, which is why Stop restored the
/// end-of-match position instead of the spawn.
fn clear_play_mode_request(root: Option<&editor_model::ports::CompositionRoot>) {
    let _ = root
        .and_then(|r| {
            r.with_session_mut(|s| {
                *s.runtime_play_mode_request_mut() = None;
            })
        })
        .or_else(|| {
            crate::ports_bridge::with_session_mut(|s| {
                *s.runtime_play_mode_request_mut() = None;
            })
        });
    PLAY_MODE_REQUEST_FALLBACK.with(|r| *r.borrow_mut() = None);
}

/// TASK-571/TASK-626: Play-enter match reset request carrying the
/// owning attempt generation (0 = none pending), set by
/// [`complete_play_attempt_load`] and consumed by the exclusive
/// [`apply_match_reset_request`] system. A reset tagged with a
/// superseded attempt is discarded, never applied to a newer one.
#[derive(Debug, Default, Resource)]
pub struct MatchResetRequested(pub u64);

/// Exclusive system: run `reset_match_state` over the preview world
/// when a play attempt finished loading (TASK-571). Captures the
/// authored named entities (spawned by the Edit rebuild, markers
/// already attached by `GameplayComponents`), counts pickups and
/// zeroes score/tick/outcome — the same call `playtest_app` and the
/// headless runner make after spawning a session. Stamps the match
/// with the attempt generation and flips the session to `Ready`
/// (TASK-626), so the first tick — ordered after this system — only
/// runs once ready is confirmed. Publishes the fresh
/// `playing/0/total` tuple to the preview metrics immediately so
/// the HUD shows the reset state on the first Play frame.
pub(super) fn apply_match_reset_request(world: &mut World) {
    let requested = world
        .get_resource::<MatchResetRequested>()
        .map(|r| r.0)
        .unwrap_or(0);
    if requested == 0 {
        return;
    }
    world.insert_resource(MatchResetRequested(0));
    // Discard a late reset from a superseded attempt (TASK-626 AC2).
    if let Some(session) = world.get_resource::<PlaySession>()
        && session.attempt != requested
    {
        return;
    }
    reset_match_state(world);
    if let Some(mut state) = world.get_resource_mut::<MatchState>() {
        state.set_attempt(requested);
    }
    if let Some(mut session) = world.get_resource_mut::<PlaySession>()
        && session.attempt == requested
    {
        session.phase = PlayPhase::Ready;
        session.paused = false;
        session.step_requested = false;
    }
    // TASK-600: Play enter discards any jump edge latched before
    // the boundary (reset already cleared the platform clock and
    // the legacy edge memory; the latch clears with them).
    if let Some(mut jump) = world.get_resource_mut::<JumpState>() {
        jump.space_was_pressed = false;
        jump.pending_edge = false;
    }
    // TASK-576 (AC1/AC2): Play enter also clears the preview fixed-step
    // remainder (reset_match_state already cleared the shared inputs
    // and MovementClock) and reports actors whose movement owner is
    // ambiguous, so resolution is requested before export instead of
    // silently double-integrating them.
    if let Some(mut acc) = world.get_resource_mut::<PreviewStepAccumulator>() {
        acc.remainder = 0.0;
    }
    let ambiguous = ambiguous_movement_actor_names(world);
    if !ambiguous.is_empty() {
        eprintln!(
            "[editor-bevy] TASK-576 ambiguous movement owner on {ambiguous:?}: \
             PlayerController + LogicBinding without explicit MovementOwner — \
             resolve the owner before export; in Play the legacy player route \
             integrates these actors exactly once"
        );
    }
    world.insert_resource(AmbiguousMovementActors(ambiguous));
    let state = world.resource::<MatchState>();
    // TASK-614 (declared minimal): publish the outcome tick with
    // the motive so the Inspector names the same pair as RESULT.
    crate::preview_inspector::set_match_state_with_tick(
        state.outcome.as_str(),
        state.score,
        state.total_pickups,
        state.outcome_tick,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use gameplay_runtime::jump::capture_jump_edge_system;

    /// One-shot arming flag so the harness can run the real
    /// [`clear_attempt_inputs`] forwarding wrapper exactly on the
    /// frame that simulates the attempt boundary.
    #[derive(Resource)]
    struct ClearArmed(bool);

    fn clear_when_armed(
        mut armed: ResMut<ClearArmed>,
        clock: Option<ResMut<gameplay_runtime::MovementClock>>,
        jump: Option<ResMut<gameplay_runtime::JumpState>>,
        keys: Option<ResMut<ButtonInput<KeyCode>>>,
        acc: Option<ResMut<PreviewStepAccumulator>>,
    ) {
        if !armed.0 {
            return;
        }
        armed.0 = false;
        clear_attempt_inputs(clock, jump, keys, acc);
    }

    /// App seeded mid-attempt: partial clock step, integrator
    /// remainder, held action keys and a latched jump edge.
    fn seeded_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(bevy::input::InputPlugin);
        app.world_mut().insert_resource(ClearArmed(false));
        app.world_mut().insert_resource(gameplay_runtime::MovementClock {
            accumulator: 0.37,
        });
        app.world_mut().insert_resource(JumpState {
            space_was_pressed: true,
            pending_edge: true,
            enabled: true,
        });
        app.world_mut()
            .insert_resource(PreviewStepAccumulator { remainder: 0.01 });
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::ArrowLeft);
        keys.press(KeyCode::ArrowRight);
        keys.press(KeyCode::Space);
        // Capture runs before the clearing wrapper every frame, as
        // in production (capture after InputSystems; clearing runs
        // at the Play Enter/Exit boundary).
        app.add_systems(
            Update,
            (capture_jump_edge_system, clear_when_armed).chain(),
        );
        app
    }

    fn arm_clear(app: &mut App) {
        app.world_mut().resource_mut::<ClearArmed>().0 = true;
    }

    // TASK-658 AC1: after release and restart (the armed clear),
    // the movement clock and the integrator remainder return to
    // zero and held action keys are released.
    #[test]
    fn clear_zeroes_clock_remainder_and_releases_held_keys() {
        let mut app = seeded_app();
        arm_clear(&mut app);
        app.update();

        assert_eq!(
            app.world().resource::<gameplay_runtime::MovementClock>().accumulator,
            0.0,
            "movement clock back to zero"
        );
        assert_eq!(
            app.world().resource::<PreviewStepAccumulator>().remainder,
            0.0,
            "fixed-step remainder back to zero"
        );
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(
            !keys.pressed(KeyCode::ArrowLeft)
                && !keys.pressed(KeyCode::ArrowRight)
                && !keys.pressed(KeyCode::Space),
            "held action keys released"
        );
    }

    // TASK-658 AC1/AC2: a jump edge latched before the restart does
    // not cross it (nothing fires on the following frames with no
    // press), and the next real Space press latches a fresh edge —
    // the player responds to the next real jump.
    #[test]
    fn pending_jump_does_not_cross_clear_and_next_press_latches() {
        let mut app = seeded_app();
        // Sanity: the seeded latch survives a frame with the key
        // merely held (no fresh edge, no consumption without clear).
        app.update();
        assert!(
            app.world().resource::<JumpState>().pending_edge,
            "seeded pending edge present before the boundary"
        );

        arm_clear(&mut app);
        app.update();
        let jump = app.world().resource::<JumpState>();
        assert!(!jump.pending_edge, "pending jump discarded at restart");
        assert!(!jump.space_was_pressed, "jump edge memory cleared");

        // No press since the boundary: capture must not resurrect
        // the discarded edge.
        app.update();
        assert!(
            !app.world().resource::<JumpState>().pending_edge,
            "discarded jump does not cross the restart"
        );

        // The next real press is observed as a fresh rising edge.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Space);
        app.update();
        assert!(
            app.world().resource::<JumpState>().pending_edge,
            "next real jump latches a fresh edge"
        );
    }
}
