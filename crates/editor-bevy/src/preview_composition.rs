//! Preview composition and scheduling (TASK-744, R26-b29).
//!
//! Extracted from `preview_runtime` (R26-b29): after the owner seams
//! (animation TASK-738, rebuild TASK-742, apply-back TASK-743), the
//! root unit still mixed wiring/order with system bodies. This
//! private submodule -- registered by `preview_runtime` via `#[path]`
//! so the crate root stays untouched -- is the single explicit
//! scheduling owner:
//!
//! - RunIf gates (`in_play_mode` / `in_edit_mode`);
//! - TASK-630 screen-stack wiring systems (registered only here);
//! - `add_preview_gameplay_systems` + `PreviewGameplayPlugin`
//!   (TASK-190 shared gameplay registration);
//! - `add_preview_update_systems`: every full-app `Update`/`Last`
//!   registration formerly chained inside `start_engine`, verbatim
//!   (same systems, same `.before()`/`.after()` edges, same order);
//! - the two systems those registrations solely consume
//!   (`publish_match_state`, `follow_player_camera`).
//!
//! No simulation rule lives here and no parallelism is introduced:
//! every ordering edge is preserved exactly, so edit/play/restart/
//! hot-reload behaviour and Bevy's aliasing guarantees are unchanged.
//! `preview_runtime` re-exports the public names and its
//! `start_engine` entry point now only builds the `App` and calls
//! `add_preview_update_systems`.

use bevy::prelude::*;
use bevy::window::WindowFocused;

use gameplay_runtime::{
    JumpState, MatchState, PlayerController, advance_world_step_clock,
    jump::capture_jump_edge_system, match_outcome_system, pickup_collision_system,
    player_movement_system,
};

use crate::actuator_bus;
use crate::logic_dispatch;
use crate::state::{PLAY_MODE_REQUEST_FALLBACK, PlayModeRequest};
use crate::{PlayMode, PlayPhase, PlaySession, SceneEntity};

use super::preview_animation::advance_animation_clips;
use super::preview_attempt_session::{
    MatchResetRequested, apply_match_reset_request, apply_queued_play_controls,
    clear_step_request, complete_play_attempt_load, play_ready, play_simulating,
    process_play_mode_request, publish_play_tick_inspection,
};
use super::preview_movement::{
    AmbiguousMovementActors, PreviewStepAccumulator, apply_actuator_outputs_in_preview,
    integrate_preview_velocity,
};
use super::preview_rebuild::rebuild_preview_world;
use super::{
    emit_events, poll_recent_change_sets_system, process_commands,
    process_hot_reload_requests_system, sync_log_state,
};

// ─────────────────────────────────────────────────────────────────────────────
// RunIf helpers
// ─────────────────────────────────────────────────────────────────────────────

/// RunIf helper — returns true when PlayMode is Playing.
pub fn in_play_mode(mode: Res<PlayMode>) -> bool {
    *mode == PlayMode::Playing
}

/// RunIf helper — returns true when PlayMode is Edit.
#[allow(dead_code)] // consumed by `add_preview_update_systems` (wasm app); tests drive it directly
pub(super) fn in_edit_mode(mode: Res<PlayMode>) -> bool {
    *mode == PlayMode::Edit
}

// ─────────────────────────────────────────────────────────────────────────────
// TASK-630 (SES-02): screen-stack wiring over the play attempt
// ─────────────────────────────────────────────────────────────────────────────
//
// The declarative stack (`crate::screen_flow`) lives here as the
// consumption layer over `PlaySession`: keyboard opens/closes
// screens and moves focus, the Bevy `State<ScreenPhase>` mirrors
// the stack top for other systems, and the one host action the
// preview itself handles (`quit`) is forwarded through the normal
// Play Exit request. Nothing here ends or restarts the attempt
// except that explicit host consumption, and nothing here touches
// match state, campaign progress or the document.

/// Previous-frame pressed memory for the screen keys. Edge =
/// freshly pressed (covers drivers that only call `press()`) or
/// `just_pressed` (covers sub-frame taps on the real event path);
/// the engine clears `just_pressed` before post-`InputSystems`
/// systems run, so neither signal alone is reliable.
#[derive(Debug, Default, Resource)]
pub struct ScreenInputMemory {
    escape: bool,
    enter: bool,
    down: bool,
    up: bool,
    tab: bool,
}

fn screen_key_edge(keys: &ButtonInput<KeyCode>, key: KeyCode, previous: &mut bool) -> bool {
    let now = keys.pressed(key);
    let edge = (now && !*previous) || keys.just_pressed(key);
    *previous = now;
    edge
}

/// Keys released when the window loses focus: gameplay keys first
/// (no stuck movement, no fresh jump edge on return), then the
/// screen navigation keys.
const SCREEN_FOCUS_LOSS_KEYS: [KeyCode; 11] = [
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
    KeyCode::Space,
    KeyCode::KeyA,
    KeyCode::KeyD,
    KeyCode::ArrowDown,
    KeyCode::ArrowUp,
    KeyCode::Tab,
    KeyCode::Enter,
    KeyCode::Escape,
    KeyCode::ShiftLeft,
];

/// Focus loss (TASK-630 AC1 recovery): release every held gameplay
/// and navigation key, reset the screen edge memory and the jump
/// edge memory, and leave the stack — including its remembered
/// focus — exactly as it was. Runs before the keyboard system so
/// a key still physically held cannot look fresh on return.
fn screen_focus_loss(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut memory: ResMut<ScreenInputMemory>,
    mut stack: Option<ResMut<crate::screen_flow::ScreenStack>>,
    mut jump: Option<ResMut<JumpState>>,
    mut platform: Option<ResMut<gameplay_runtime::jump::PlatformClock>>,
    mut reader: MessageReader<WindowFocused>,
) {
    for event in reader.read() {
        if event.focused {
            continue;
        }
        for key in SCREEN_FOCUS_LOSS_KEYS {
            keys.release(key);
        }
        memory.escape = false;
        memory.enter = false;
        memory.down = false;
        memory.up = false;
        memory.tab = false;
        if let Some(jump) = jump.as_deref_mut() {
            jump.space_was_pressed = false;
            jump.pending_edge = false;
        }
        if let Some(clock) = platform.as_deref_mut() {
            clock.space_was_pressed = false;
            clock.pending_edge = false;
        }
        if let Some(stack) = stack.as_deref_mut() {
            stack.on_focus_lost();
        }
    }
}

/// Screen keyboard (TASK-630 AC1/AC2), Play mode only and only over
/// a `Ready` attempt — during Loading/Failed there is no level to
/// overlay yet. Escape drives the declared `escape` transitions;
/// while an overlay is open, ArrowDown/ArrowUp (and Tab /
/// Shift+Tab) move focus and Enter activates the focused entry.
/// While playing, only Escape is observed: arrows and Space keep
/// flowing to movement/jump untouched (the HUD/stack layer never
/// intercepts the jump), and a tap made under an overlay cannot
/// latch because simulation stays gated off.
fn screen_keyboard_input(
    keys: Res<ButtonInput<KeyCode>>,
    session: Option<Res<PlaySession>>,
    mut stack: Option<ResMut<crate::screen_flow::ScreenStack>>,
    mut memory: ResMut<ScreenInputMemory>,
) {
    let (Some(session), Some(stack)) = (session.as_deref(), stack.as_deref_mut()) else {
        return;
    };
    if session.phase != PlayPhase::Ready {
        // Refresh edge memories so a key held through Loading
        // cannot fire as a fresh menu edge once the attempt is
        // Ready.
        memory.escape = keys.pressed(KeyCode::Escape);
        memory.enter = keys.pressed(KeyCode::Enter);
        memory.down = keys.pressed(KeyCode::ArrowDown);
        memory.up = keys.pressed(KeyCode::ArrowUp);
        memory.tab = keys.pressed(KeyCode::Tab);
        return;
    }
    let overlay_open = stack.blocks_simulation();
    if screen_key_edge(&keys, KeyCode::Escape, &mut memory.escape) {
        let _ = stack.escape();
        return;
    }
    if !overlay_open {
        // Keep edge memories fresh without acting: a key pressed
        // during gameplay must not fire as a menu edge the frame
        // pause opens.
        memory.down = keys.pressed(KeyCode::ArrowDown);
        memory.up = keys.pressed(KeyCode::ArrowUp);
        memory.tab = keys.pressed(KeyCode::Tab);
        memory.enter = keys.pressed(KeyCode::Enter);
        return;
    }
    if screen_key_edge(&keys, KeyCode::ArrowDown, &mut memory.down) {
        stack.move_focus(1);
    } else if screen_key_edge(&keys, KeyCode::ArrowUp, &mut memory.up) {
        stack.move_focus(-1);
    } else if screen_key_edge(&keys, KeyCode::Tab, &mut memory.tab) {
        if keys.pressed(KeyCode::ShiftLeft) {
            stack.move_focus(-1);
        } else {
            stack.move_focus(1);
        }
    } else if screen_key_edge(&keys, KeyCode::Enter, &mut memory.enter) {
        let _ = stack.activate_focused();
    }
}

/// Per-frame reconciliation (TASK-630): outside a Ready attempt
/// the stack resets to the root (overlays never outlive their
/// attempt); inside one, the Bevy `ScreenPhase` state mirrors the
/// stack top and a pending `quit` host action is forwarded as the
/// ordinary Play Exit request — the stack itself never ends the
/// attempt. Other host actions are consumed here as observations
/// for the host surface; campaign advance is never among them.
fn sync_screen_state(
    mode: Res<PlayMode>,
    session: Option<Res<PlaySession>>,
    mut stack: Option<ResMut<crate::screen_flow::ScreenStack>>,
    phase: Res<State<crate::screen_flow::ScreenPhase>>,
    mut next_state: ResMut<NextState<crate::screen_flow::ScreenPhase>>,
) {
    let Some(stack) = stack.as_deref_mut() else {
        return;
    };
    let attempt_ready = session
        .as_deref()
        .is_some_and(|s| s.phase == PlayPhase::Ready)
        && *mode == PlayMode::Playing;
    if !attempt_ready {
        if stack.blocks_simulation() || stack.pending_action().is_some() {
            stack.reset();
        }
        if *phase.get() != crate::screen_flow::ScreenPhase::Playing {
            next_state.set(crate::screen_flow::ScreenPhase::Playing);
        }
        return;
    }
    if let Some(action) = stack.take_pending_action() {
        if action == "quit" {
            PLAY_MODE_REQUEST_FALLBACK.with(|r| {
                *r.borrow_mut() = Some(PlayModeRequest::Exit);
            });
        }
        // Any other host action was surfaced for the host surface
        // and is consumed here; the preview only executes `quit`.
    }
    let wanted = stack.phase();
    if *phase.get() != wanted {
        next_state.set(wanted);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Shared gameplay systems in the preview (TASK-190)
// ─────────────────────────────────────────────────────────────────────────────
//
// The preview registers the exact systems defined in
// `gameplay-runtime` — player movement, jump, enemy patrol, pickup
// collision, match outcome (TASK-203) — the same set the headless harness and the compiled
// export profile run (`gameplay_runtime::add_gameplay_plugins`).
// Only schedule policy is preview-local: Play mode only (Edit mode
// keeps authored transforms untouched, as with the other play
// systems), ordered after the preview velocity integrator and the
// animation-clip playback, before frame-end events — which also
// keeps Bevy's Transform aliasing detector satisfied against the
// play-mode ParamSet systems above. The resource setup comes from
// the shared crate (`init_gameplay_resources`); this function is
// the native-testable registration path `start_engine` consumes
// through `PreviewGameplayPlugin` (the wasm entry point itself
// cannot run natively).

/// Register the shared production gameplay systems for the preview,
/// gated to Play mode and ordered into the preview chain.
pub fn add_preview_gameplay_systems(app: &mut App) {
    gameplay_runtime::init_gameplay_resources(app);
    app.init_resource::<MatchResetRequested>();
    // TASK-630 (SES-02): screen stack + stable phase state. Bare
    // apps that never install a `PlaySession` keep the legacy
    // mode-only gates (`play_simulating` falls back when the stack
    // or session is absent); apps calling this get the default flow
    // at the playing root.
    app.init_resource::<crate::screen_flow::ScreenStack>();
    app.init_resource::<ScreenInputMemory>();
    // Bare test apps run MinimalPlugins without the states plugin;
    // production (DefaultPlugins) already has it. `insert_state`
    // panics without the StateTransition schedule, so install the
    // plugin only when missing.
    if !app.is_plugin_added::<bevy::state::app::StatesPlugin>() {
        app.add_plugins(bevy::state::app::StatesPlugin);
    }
    if app
        .world()
        .get_resource::<State<crate::screen_flow::ScreenPhase>>()
        .is_none()
    {
        app.insert_state(crate::screen_flow::ScreenPhase::Playing);
    }
    if app
        .world()
        .get_resource::<Messages<WindowFocused>>()
        .is_none()
    {
        app.add_message::<WindowFocused>();
    }
    app.add_systems(
        PreUpdate,
        screen_focus_loss
            .before(screen_keyboard_input)
            .after(bevy::input::InputSystems),
    );
    app.add_systems(
        PreUpdate,
        screen_keyboard_input
            .run_if(in_play_mode)
            .after(bevy::input::InputSystems),
    );
    // Ordered before load completion (registered just below, same
    // schedule) so the phase mirror settles ahead of the step
    // chain; the quit forwarding lands in the fallback request
    // slot and is consumed by `process_play_mode_request` on its
    // next run, whichever app registered that system.
    app.add_systems(Update, sync_screen_state.before(complete_play_attempt_load));
    // TASK-576: fixed-step remainder for the preview velocity
    // integrator + the Play-enter ambiguity report (owners resolved
    // before export; see `apply_match_reset_request`).
    app.init_resource::<PreviewStepAccumulator>();
    // TASK-635: visual interpolation state (presentation only; the
    // recorder below only reads physics transforms).
    app.init_resource::<crate::visual_interpolation::VisualInterpolationState>();
    app.init_resource::<AmbiguousMovementActors>();
    // TASK-571: Play-enter match reset (exclusive, needs `&mut
    // World` for `reset_match_state`). Ordered after the play-mode
    // request consumer (which snapshots transforms and raises the
    // flag) and before the step clock, movement and pickup
    // collision (TASK-611: the capture — and the step-clock reset
    // inside it — must land before any of this frame's gameplay
    // consumes time or moves actors), so the capture sees the
    // authored world untouched — the same spawn-then-reset order
    // `playtest_app`/headless run.
    // TASK-626: attempt load completion — after the request consumer
    // (and, in the full app, after the Edit rebuild via the dirty
    // flags it waits on), before the match reset. Captures the
    // snapshot/baselines only from the rebuilt authored world.
    app.add_systems(
        Update,
        complete_play_attempt_load.after(process_play_mode_request),
    );
    app.add_systems(
        Update,
        apply_match_reset_request
            .after(complete_play_attempt_load)
            .before(advance_world_step_clock)
            .before(player_movement_system)
            .before(pickup_collision_system),
    );
    // TASK-626: a one-step advance while paused is consumed at frame
    // end, after every system of the step frame observed it.
    app.add_systems(Last, clear_step_request);
    // TASK-788: bridge-queued pause/step fold into the session in
    // PreUpdate (ahead of every simulation system this frame), and
    // the per-tick inspection snapshot publishes at frame end next
    // to the step consumption, so the GUI reads post-tick state.
    app.add_systems(PreUpdate, apply_queued_play_controls);
    app.add_systems(Last, publish_play_tick_inspection);
    // TASK-600: every-frame jump-edge capture in Play, after the
    // engine keyboard system — the shared jump systems consume
    // the latch on their next run, so a brief tap between
    // simulation steps registers exactly once in the preview too.
    // Play-enter discards any stale latch (see
    // `apply_match_reset_request`); Edit never captures. TASK-626:
    // gated on simulating, so a tap during Loading or pause is
    // dropped here instead of latching into the next tick.
    app.add_systems(
        PreUpdate,
        capture_jump_edge_system
            .run_if(play_simulating)
            .after(bevy::input::InputSystems),
    );
    // TASK-611: the shared world step itself — one registration
    // (system set, chain order, tick-gated patrol/pickup/burst/
    // match, step clock) shared with headless/export and the
    // player window. Preview policy is only the Play gate and
    // the local anchors: after the preview velocity integrator
    // and animation playback, before frame-end events. The
    // chain orders pickup collection before match evaluation
    // with a deferred flush between them, so the score settles
    // on the collection tick in every executor (the old preview
    // tuple had no pickup→match edge and lagged one frame under
    // pooled executors). TASK-612: an actor carrying BOTH a
    // LogicBinding and a PlatformProfile integrates exactly once
    // in Play — its intents route to the PlatformBody (see
    // `actuator_bus::apply_actuator_outputs`) and the preview
    // Velocity integrator skips body carriers. TASK-571 latching stays observational (never freezes
    // movement), like every other profile; `publish_match_state`
    // below surfaces the tuple on the preview metrics.
    gameplay_runtime::add_gameplay_systems_in(
        app,
        Update,
        play_simulating,
        Some(integrate_preview_velocity),
        Some(advance_animation_clips),
        Some(emit_events),
    );
    // TASK-571: surface the match tuple on the preview metrics the
    // HUD polls (`get_preview_metrics_wasm`), after the outcome
    // system has evaluated this tick. Play-only: in Edit the HUD is
    // unmounted and the last Play tuple stays as authored context.
    app.add_systems(
        Update,
        publish_match_state
            .run_if(play_ready)
            .after(match_outcome_system),
    );
    // TASK-635: record physics positions for visual interpolation
    // after the step chain and the preview integrator have written
    // this frame's transforms. Read-only over actors; gated to
    // simulating Play exactly like the step it observes.
    app.add_systems(
        Update,
        crate::visual_interpolation::record_visual_positions
            .run_if(play_simulating)
            .after(match_outcome_system)
            .after(integrate_preview_velocity),
    );
}

/// Plugin form of [`add_preview_gameplay_systems`] for the
/// `start_engine` plugin chain.
#[allow(dead_code)] // constructed only by the wasm `start_engine` entry point
pub(super) struct PreviewGameplayPlugin;

impl Plugin for PreviewGameplayPlugin {
    fn build(&self, app: &mut App) {
        add_preview_gameplay_systems(app);
    }
}

/// Full-app frame scheduling (TASK-744): every `Update`/`Last`
/// registration and the dirty-bindings observer formerly chained
/// directly in `start_engine`, moved verbatim -- same registration
/// order, same `.before()`/`.after()` edges, same gates. The
/// `Startup` system (`setup`), resource/plugin installation and
/// `app.run()` stay in the `start_engine` entry point; the shared
/// gameplay registration stays in [`add_preview_gameplay_systems`]
/// above, consumed through `PreviewGameplayPlugin`.
#[allow(dead_code)] // called only by the wasm `start_engine` entry point
pub(super) fn add_preview_update_systems(app: &mut App) {
    // BUG-2 (Bevy 0.19 B0001) fix: every system pair that could alias on
    // `Transform` / `Sprite` is connected by an explicit `.before()` /
    // `.after()` chain OR by a `Without<SceneEntity>` disjoint filter on
    // the editor/legacy systems. `apply_actuator_outputs` (play mode) is
    // chained after `process_play_mode_request` + `process_commands` so
    // Bevy 0.19's stricter conflict detector sees the systems as ordered
    // (never running in parallel) and accepts the Transform/Sprite
    // mutable overlap with the scene-entity ParamSet below.
    app.add_systems(Update, process_play_mode_request)
        // process_hot_reload_requests drains the hot-reload bus (session first, FALLBACK otherwise) each frame before rebuild
        .add_systems(
            Update,
            process_hot_reload_requests_system.before(rebuild_preview_world),
        )
        // Editor-only systems gated during play mode. `Without<SceneEntity>`
        // keeps these queries provably disjoint from play-mode systems that
        // write to scene-entity Transforms/Sprites (process_play_mode_request
        // ParamSet, apply_actuator_outputs).
        .add_systems(
            Update,
            process_commands
                .run_if(in_edit_mode)
                .before(actuator_bus::apply_actuator_outputs),
        )
        .add_systems(
            Update,
            rebuild_preview_world
                .run_if(in_edit_mode)
                .after(process_commands),
        )
        // TASK-237: materialize the document's rig studio state
        // (all instances: hierarchy, slots, skinning, clips) into
        // the same preview world. Exclusive system; its revision
        // guard respawns only on studio changes and advances
        // active clips in Play mode. Runs in both modes (Play
        // keeps the Edit-spawned rig and animates it).
        .add_systems(
            Update,
            crate::rig_runtime::sync_rig_studio_preview.after(rebuild_preview_world),
        )
        .add_systems(
            Update,
            sync_log_state
                .run_if(in_edit_mode)
                .after(rebuild_preview_world),
        )
        // v0.92 HIGH-4: poll recent change sets after process_commands so
        // each apply shows up in the ApplyBackPanel's "Recent History" view.
        .add_systems(
            Update,
            poll_recent_change_sets_system
                .run_if(in_edit_mode)
                .after(process_commands),
        )
        // Play-mode sensor systems — run before logic evaluation
        .add_systems(
            Update,
            crate::keyboard_state::update_keyboard_state
                .run_if(play_simulating)
                .before(logic_dispatch::dispatch_dirty_bindings),
        )
        // Dirty-tracking dispatch: mark_bindings_dirty is an Observer (observers
        // fire synchronously when the event is triggered — no schedule order
        // required). In Bevy 0.20 only lifecycle observers changed shape
        // (`On<Add<B>>`); this custom-event observer keeps `On<SensorEvent>`.
        // dispatch_dirty_bindings is a regular Update system that runs the
        // evaluator over dirty bindings.
        .add_observer(logic_dispatch::mark_bindings_dirty)
        // TASK-147: keyboard sensor producer — emits SensorEvent on the
        // rising edge of sensor.key_pressed nodes and re-dirties held /
        // released bindings, so dispatch sees key presses and holds.
        .add_systems(
            Update,
            logic_dispatch::emit_keyboard_sensor_events
                .run_if(play_simulating)
                .after(crate::keyboard_state::update_keyboard_state)
                .before(logic_dispatch::dispatch_dirty_bindings),
        )
        // TASK-161: positional sensor producer (Play) — writes the
        // snapshot and fires SensorEvent on 0→1 edges before dispatch,
        // mirroring the keyboard producer ordering.
        .add_systems(
            Update,
            crate::positional_sensors::update_positional_sensors
                .run_if(play_simulating)
                .after(logic_dispatch::emit_keyboard_sensor_events)
                .before(logic_dispatch::dispatch_dirty_bindings),
        )
        .add_systems(
            Update,
            logic_dispatch::dispatch_dirty_bindings
                .run_if(play_simulating)
                .after(sync_log_state),
        )
        // apply_actuator_outputs (play mode) is explicitly ordered AFTER
        // process_play_mode_request and process_commands so Bevy 0.19 treats
        // the &mut Transform overlap with those systems as sequential rather
        // than parallel. `before(emit_events)` makes the Update→Last ordering
        // explicit for the same reason.
        .add_systems(
            Update,
            actuator_bus::apply_actuator_outputs
                .run_if(play_simulating)
                .after(logic_dispatch::logic_evaluation_system)
                .after(logic_dispatch::dispatch_dirty_bindings)
                .after(process_play_mode_request)
                .before(emit_events),
        )
        // TASK-59 zone (atlas/playback): ephemeral clip playback. Ordered
        // after the actuator writes and before emit_events; runs in both
        // modes (manual start in edit mode previews the clip; Play-enter
        // auto-starts bound clips, Play-exit restores authored sprites).
        .add_systems(
            Update,
            advance_animation_clips
                .after(actuator_bus::apply_actuator_outputs)
                .before(emit_events),
        )
        // apply_actuator_outputs_in_preview: logic evaluation in edit mode
        // Runs alongside rebuild_preview_world so velocity updates appear immediately.
        // TASK-60: ordered after advance_animation_clips so a marker crossing
        // fired this frame (SensorEvent re-dirties the binding) evaluates the
        // same frame instead of the next.
        .add_systems(
            Update,
            apply_actuator_outputs_in_preview
                .run_if(in_edit_mode)
                .after(rebuild_preview_world)
                .after(advance_animation_clips),
        )
        // TASK-161: positional sensor producer (Edit) — after the world
        // rebuild and clip advance, before Edit evaluation, so an
        // Inspector teleport onto a target fires the edge the same frame
        // without entering Play.
        .add_systems(
            Update,
            crate::positional_sensors::update_positional_sensors
                .run_if(in_edit_mode)
                .after(rebuild_preview_world)
                .after(advance_animation_clips)
                .before(apply_actuator_outputs_in_preview),
        )
        // TASK-147: preview integrator — gravity + Velocity→Transform +
        // floor landing for Play. After the actuator consumer writes
        // Velocity, before frame-end events read positions.
        .add_systems(
            Update,
            integrate_preview_velocity
                .run_if(play_simulating)
                .after(actuator_bus::apply_actuator_outputs)
                .before(emit_events),
        )
        // TASK-568: Play camera follow (minimum wiring; the preview
        // spawned a bare Camera2d at the origin and nothing ever
        // moved it, so the avatar left the frame at the level
        // extremes). Runs in both modes: Playing copies the player
        // position, Edit restores the authored origin view. Ordered
        // after every Transform writer on the player path so the
        // follow reads post-move positions in the same frame.
        .add_systems(
            Update,
            follow_player_camera
                .after(process_play_mode_request)
                .after(process_commands)
                .after(actuator_bus::apply_actuator_outputs)
                .after(advance_animation_clips)
                .after(integrate_preview_velocity)
                .after(crate::rig_runtime::sync_rig_studio_preview)
                .before(emit_events),
        )
        .add_systems(Last, emit_events);
}

/// Publish the shared-runtime match tuple (outcome wire name, score,
/// total pickups) to the preview metrics whenever it changes
/// (TASK-571). The GameOverlay HUD reads it via
/// `get_preview_metrics_wasm`; the strings are the same terminal
/// names `play-scene` prints (`win`/`lose_hazard`/`lose_enemy`).
fn publish_match_state(
    state: Res<MatchState>,
    mut last: Local<Option<(String, u32, u32, Option<u64>)>>,
) {
    let current = (
        state.outcome.as_str().to_string(),
        state.score,
        state.total_pickups,
        state.outcome_tick,
    );
    if last.as_ref() != Some(&current) {
        // TASK-614 (declared minimal): same motive + tick the
        // agentic RESULT line prints from this MatchState.
        crate::preview_inspector::set_match_state_with_tick(
            &current.0, current.1, current.2, current.3,
        );
        *last = Some(current);
    }
}

/// TASK-568: camera follow for Play (LUMI-14 draft validation).
/// The preview spawns one bare `Camera2d` at the origin and, before
/// this wiring, nothing moved it in either mode: at the level
/// extremes (LUMI spawn x=-320, goal x=+320 on a 800-wide ground)
/// the avatar sat at — or beyond — the frame edge in any canvas
/// narrower than the level. In Playing the camera copies the
/// [`PlayerController`] entity's x/y every frame (z preserved), so
/// the avatar stays centered at both extremes and when Play is
/// (re-)entered; in Edit it restores the authored origin view the
/// shell's pointer mapping assumes. First camera / first player
/// wins; no player in Playing leaves the camera untouched.
#[allow(dead_code)] // registered in the wasm app builder; native tests drive it directly
pub(super) fn follow_player_camera(
    mode: Res<PlayMode>,
    // TASK-635: when the visual layer is installed, the camera
    // follows the player's interpolated (purely visual) position;
    // absent it, the legacy verbatim copy below is unchanged.
    visual: Option<Res<crate::visual_interpolation::VisualInterpolationState>>,
    mut cameras: Query<
        &mut Transform,
        (
            With<Camera2d>,
            Without<SceneEntity>,
            Without<PlayerController>,
        ),
    >,
    players: Query<
        (bevy::prelude::Entity, &Transform),
        (With<PlayerController>, Without<Camera2d>),
    >,
) {
    let Some(mut camera) = cameras.iter_mut().next() else {
        return;
    };
    let z = camera.translation.z;
    match *mode {
        PlayMode::Playing => {
            if let Some((entity, player)) = players.iter().next() {
                let target = visual
                    .and_then(|state| state.visual_position(entity))
                    .unwrap_or(player.translation);
                camera.translation = Vec3::new(target.x, target.y, z);
            }
        }
        PlayMode::Edit => {
            camera.translation = Vec3::new(0.0, 0.0, z);
        }
    }
}
