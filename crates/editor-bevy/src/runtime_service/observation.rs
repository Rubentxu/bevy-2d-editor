//! Observation seam (TASK-739): session/runner state projected
//! to snapshot and causal-event JSON. Read-only; change reason:
//! snapshot wire shape (TASK-677 initial tick, match state).
//! The summary mode never walks the tape (TASK-654).

use serde_json::{Value, json};

use examples_bevy_harness::{
    CausalEvent, EventKind, RUNTIME_PROTOCOL_VERSION, RUNTIME_STACK_VERSION, current_artefact_id,
    inputs_hash,
};

use super::RuntimeSession;

pub(super) fn snapshot_json(session: &RuntimeSession, summary: bool) -> Value {
    let runner = &session.runner;
    let snapshot = runner.snapshot();
    let entities: Vec<Value> = snapshot
        .entities
        .iter()
        .map(|(name, e)| {
            json!({
                "name": name,
                "translation": e.translation,
                "enemy_direction": e.enemy_direction,
            })
        })
        .collect();
    let metrics = runner.metrics();
    // TASK-677: `instances` keeps its historical declared
    // meaning; `declared_instances` spells it out beside
    // the materialized view.
    let declared_instances = session.initial_instances.clone();
    // TASK-203: product match state (score/outcome) from the
    // shared runtime, additive fields — positions-only snapshot
    // consumers are unaffected.
    let match_state = runner.match_state();
    let mut out = json!({
        "session_id": "",
        "session_kind": crate::runtime_inspect::SESSION_KIND_HEADLESS,
        "level": session.scene_path,
        "scene_path": session.scene_path,
        "tick_count": runner.tick_count(),
        "revision": session.revision,
        "paused": session.paused,
        "held_input": {
            "left": session.held.left,
            "right": session.held.right,
            "jump": session.held.jump,
        },
        "focus_entity": session.focus_entity,
        // TASK-628: saved revision (above) + call cost accrue
        // per session; the user-visible agent operation can be
        // priced after the fact from the snapshot alone.
        "call_cost": {
            "calls": session.confirmed_calls,
            "ticks_executed": session.ticks_executed_total,
        },
        "valid_actions": crate::runtime_inspect::valid_actions(session.paused),
        "initial_tick": {
            "tick_count": 0,
            "instances": declared_instances,
            "declared_instances": session.initial_instances,
            "materialized_instances": session.materialized_instances,
            "materialized_entities": session.materialized_entities,
            "instance_diagnostics": session.instance_diagnostics,
            "layers": session.initial_layers,
            "unmaterialized_layers": session.unmaterialized_layers,
            "logic_bindings": session.initial_logic_bindings,
        },
        "score": match_state.score,
        "total_pickups": match_state.total_pickups,
        "match_outcome": match_state.outcome.as_str(),
        "outcome_tick": match_state.outcome_tick,
        "run_id": runner.run_id(),
        "scene_revision": runner.scene_revision(),
        // TASK-197: snapshot states are observed directly;
        // the causal events derived from their diffs are
        // inferred and labelled as such by runtime.events.
        "snapshot_provenance": "observed",
        "artefact_id": current_artefact_id(),
        "runtime_version": RUNTIME_STACK_VERSION,
        "protocol_version": RUNTIME_PROTOCOL_VERSION,
        "tick_dt_secs": runner.tick_dt().as_secs_f32(),
        // TASK-670: the rules the session actually runs
        // under, declared by the scene at launch.
        "simulation_rules_version": session.simulation_rules_version.id(),
        "steps_per_token": session.simulation_rules_version.steps_per_100ms(),
        "total_events": metrics.total_events,
        "events_truncated": metrics.truncated,
        "entities": entities,
    });
    if summary {
        // TASK-654 (R24-05): the summary never computes the
        // fingerprint — it reports no visited entries and
        // never presents a hash (fresh, cached or otherwise)
        // as verified. Tick/revision/held state above stay
        // current; only the tape fingerprint is omitted.
        out["inputs_hash"] = Value::Null;
        out["inputs_hash_verified"] = json!(false);
        out["inputs_hash_entries_visited"] = json!(0);
    } else {
        out["inputs_hash"] = json!(inputs_hash(runner.inputs()));
        out["inputs_hash_verified"] = json!(true);
        out["inputs_hash_entries_visited"] = json!(runner.inputs().len());
    }
    out
}

pub(super) fn snapshot_for(id: &str, session: &RuntimeSession, summary: bool) -> Value {
    let mut out = snapshot_json(session, summary);
    out["session_id"] = json!(id);
    out
}

pub(super) fn event_json(event: &CausalEvent) -> Value {
    let (kind_name, detail) = match &event.kind {
        EventKind::InputApplied { left, right, jump } => (
            "input_applied",
            json!({ "left": left, "right": right, "jump": jump }),
        ),
        EventKind::Movement { delta_x } => ("movement", json!({ "delta_x": delta_x })),
        EventKind::JumpImpulse {
            delta_y,
            resulting_y,
        } => (
            "jump_impulse",
            json!({ "delta_y": delta_y, "resulting_y": resulting_y }),
        ),
        EventKind::PatrolStep { delta_x, direction } => (
            "patrol_step",
            json!({ "delta_x": delta_x, "direction": direction }),
        ),
        EventKind::PatrolReflected { new_direction } => (
            "patrol_reflected",
            json!({ "new_direction": new_direction }),
        ),
        EventKind::PickupCollected => ("pickup_collected", json!({})),
        EventKind::Grounded { y } => ("grounded", json!({ "y": y })),
        EventKind::Airborne { y } => ("airborne", json!({ "y": y })),
    };
    json!({
        "seq": event.seq,
        "tick": event.tick,
        "run_id": event.run_id,
        "scene_revision": event.scene_revision,
        "entity": event.entity,
        "kind": kind_name,
        "provenance": event.provenance().name(),
        "detail": detail,
    })
}
