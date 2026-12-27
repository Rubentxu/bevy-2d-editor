//! Shared `runtime.inspect` shape (TASK-627, AF-02).
//!
//! One inspection vocabulary for every host that runs a real play
//! session — the headless service (`runtime_service`, native), the
//! windowed player and the WASM preview — instead of a second API
//! per surface. The headless service and the preview projection
//! both report: what kind of session this is (`session_kind`:
//! `"headless"` | `"window"` | `"wasm"`), which level is loaded
//! (`level`), the tick counter, whether simulation is paused, the
//! focused entity, and the actions valid *right now*
//! (`valid_actions`). Fields a host cannot honestly supply (the
//! headless mutation `revision`, the preview `attempt`) stay
//! host-specific and are documented as such; nothing here invents
//! a value a session does not have.

use serde_json::{Value, json};

use crate::PlaySession;

/// Session-kind wire names: who owns the simulation loop.
pub const SESSION_KIND_HEADLESS: &str = "headless";
/// Native windowed player (`play-window`).
pub const SESSION_KIND_WINDOW: &str = "window";
/// Browser preview (WASM).
pub const SESSION_KIND_WASM: &str = "wasm";

/// Actions valid on a live session in the given pause state.
/// Pausing (mirroring the preview's `PlaySession` gate) replaces
/// the multi-tick advances with exactly one single-step action;
/// inspection, held-input changes and evidence queries stay valid
/// in both states. `runtime.launch`/`runtime.export` are not
/// session-scoped and are deliberately absent.
pub fn valid_actions(paused: bool) -> Vec<&'static str> {
    let mut actions = vec![
        "runtime.inspect",
        "runtime.events",
        "runtime.input",
        "runtime.pause",
        "runtime.diagnose_jump",
        "runtime.receipt",
        "runtime.verify_receipt",
        "runtime.cancel",
        "runtime.close",
        "runtime.batch",
    ];
    if paused {
        actions.push("runtime.step_once");
    } else {
        actions.push("runtime.step");
        actions.push("runtime.run");
        actions.push("runtime.tape");
    }
    actions
}

fn phase_name(phase: crate::PlayPhase) -> &'static str {
    match phase {
        crate::PlayPhase::Edit => "edit",
        crate::PlayPhase::Loading => "loading",
        crate::PlayPhase::Ready => "ready",
        crate::PlayPhase::Failed => "failed",
    }
}

/// Project a preview `PlaySession` (the GUI player's per-attempt
/// state, TASK-626) into the shared inspection shape. `entities`
/// is caller-built in the same `{name, translation,
/// enemy_direction}` form the headless snapshot uses, from the
/// caller's own world snapshot — this function reads no world and
/// invents no tick count: both are the caller's observed facts.
/// The preview's generation counter is reported as `attempt`; the
/// headless service's confirmed-mutation counter is `revision`.
/// The two are different counters for different hosts and are
/// never conflated here.
pub fn play_session_snapshot(
    session: &PlaySession,
    session_kind: &str,
    level: &str,
    tick_count: u64,
    focus_entity: Option<&str>,
    entities: Vec<Value>,
) -> Value {
    json!({
        "session_kind": session_kind,
        "level": level,
        "scene_path": level,
        "tick_count": tick_count,
        "paused": session.paused,
        "phase": phase_name(session.phase),
        "attempt": session.attempt,
        "focus_entity": focus_entity,
        "valid_actions": valid_actions(session.paused),
        "entities": entities,
    })
}
