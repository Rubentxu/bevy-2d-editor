//! Receipt evidence seam (TASK-645/674; scoped by TASK-739):
//! declared-outcome parsing, derived validation and receipt
//! JSON. Change reason: evidence binding/derivation semantics.
//! Pure projection of runner state plus the presented receipt.

use serde_json::{Map, Value, json};

use examples_bevy_harness::{HeadlessRunner, ReceiptOutcome, ValidationReceipt};
use gameplay_runtime::SimulationRulesVersion;

/// TASK-645: parse the declared outcome exactly as presented
/// in a receipt (`"passed"` or `{"failed": detail}` — the
/// historical wire forms issued by [`receipt_json`]).
/// Anything else (including a pre-TASK-645 receipt without
/// the field) yields `None`: the declaration is preserved
/// verbatim for publication, never reconstructed.
pub(super) fn parse_declared_outcome(value: &Value) -> Option<ReceiptOutcome> {
    match value {
        Value::String(text) if text == "passed" => Some(ReceiptOutcome::Passed),
        Value::Object(map) => map
            .get("failed")
            .and_then(Value::as_str)
            .map(|detail| ReceiptOutcome::Failed(detail.to_string())),
        _ => None,
    }
}

/// TASK-645: validation derived from assertions observed on
/// the live runner — published separately from both the
/// binding verdict (`valid`) and the declared outcome.
/// `accredited` requires an observed victory (match outcome
/// `win`) with at least one executed tick under a current
/// binding; a terminal lose is `refuted`; anything else
/// (still playing, zero ticks, stale binding) is
/// `unverified`. Client-presented derivations are never
/// trusted: this is always recomputed from the session.
pub(super) fn derived_validation(runner: &HeadlessRunner, binding_valid: bool) -> Value {
    let outcome = runner.match_outcome();
    let observed_outcome = outcome.as_str();
    let ticks_executed = runner.tick_count();
    let assertions = json!([
        {
            "name": "ticks_executed_positive",
            "satisfied": ticks_executed > 0,
            "observed": ticks_executed,
        },
        {
            "name": "observed_victory",
            "satisfied": observed_outcome == "win",
            "observed": observed_outcome,
        },
    ]);
    let (status, reason) = if !binding_valid {
        (
            "unverified",
            "receipt binding is stale; a non-current receipt accredits nothing".to_string(),
        )
    } else if ticks_executed == 0 {
        (
            "unverified",
            "zero ticks executed; nothing was observed".to_string(),
        )
    } else if observed_outcome == "win" {
        (
            "accredited",
            "observed victory (match outcome win) with ticks executed".to_string(),
        )
    } else if outcome.is_terminal() {
        (
            "refuted",
            format!("observed terminal outcome {observed_outcome} contradicts victory"),
        )
    } else {
        (
            "unverified",
            "no observed victory assertion satisfied (match still playing)".to_string(),
        )
    };
    json!({
        "status": status,
        "observed_outcome": observed_outcome,
        "ticks_executed": ticks_executed,
        "assertions": assertions,
        "reason": reason,
    })
}

pub(super) fn receipt_json(
    session_id: &str,
    receipt: &ValidationReceipt,
    runner: &HeadlessRunner,
    simulation_rules_version: SimulationRulesVersion,
) -> Value {
    let outcome = match &receipt.outcome {
        ReceiptOutcome::Passed => json!("passed"),
        ReceiptOutcome::Failed(detail) => json!({ "failed": detail }),
    };
    let by_kind: Map<String, Value> = receipt
        .metrics
        .events_by_kind
        .iter()
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect();
    json!({
        "session_id": session_id,
        "run_id": receipt.run_id,
        "scene_revision": receipt.scene_revision,
        "inputs_hash": receipt.inputs_hash,
        "artefact_id": receipt.artefact_id,
        "runtime_version": receipt.runtime_version,
        "protocol_version": receipt.protocol_version,
        "tick_dt_secs": receipt.tick_dt_secs,
        // TASK-674: the rules version whose canonical
        // duration `tick_dt_secs` is, bound beside it so a
        // receipt cannot drift to another cadence silently.
        "simulation_rules_version": simulation_rules_version.id(),
        "tolerances": {
            "position": receipt.tolerances.position,
            "analytic": receipt.tolerances.analytic,
        },
        "ticks_executed": receipt.ticks_executed,
        "outcome": outcome,
        "declared_outcome": outcome.clone(),
        "derived_validation": derived_validation(runner, true),
        "metrics": {
            "ticks_executed": receipt.metrics.ticks_executed,
            "inputs_applied": receipt.metrics.inputs_applied,
            "total_events": receipt.metrics.total_events,
            "events_by_kind": by_kind,
            "entities_despawned": receipt.metrics.entities_despawned,
            "truncated": receipt.metrics.truncated,
        },
        "binding": "scene_revision + artefact_id + runtime_version + protocol_version + simulation_rules_version + tick_dt_secs + tolerances + inputs_hash + inputs_counter",
    })
}
