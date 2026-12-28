//! Intention identity seam (TASK-648; scoped by TASK-739):
//! normalized intention arguments and the canonical operation
//! fingerprint behind idempotent replay. Change reason: replay
//! identity semantics. Pure — no session state.

use serde_json::{Map, Value, json};

use examples_bevy_harness::TickInput;

use super::err;
use super::params::{
    AdvanceKind, AdvanceRequest, arg_opt_string, arg_u64, semantic_optional_input, tick_input_from,
    tick_input_value,
};

/// TASK-648: canonical JSON with every object's keys sorted, so
/// field reordering cannot change an operation's identity.
pub(super) fn canonicalize_value(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            let mut out = Map::new();
            for (key, entry) in entries {
                out.insert(key.clone(), canonicalize_value(entry));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonicalize_value).collect()),
        other => other.clone(),
    }
}

/// TASK-648: raw arguments minus the session and the guards,
/// with null-valued keys dropped — the fallback identity for
/// operations this service only reaches inside a batch.
pub(super) fn raw_intention_args(params: &Map<String, Value>) -> Value {
    let mut out = Map::new();
    for (key, value) in params {
        if matches!(
            key.as_str(),
            "session_id" | "idempotency_key" | "expected_revision"
        ) {
            continue;
        }
        if value.is_null() {
            continue;
        }
        out.insert(key.clone(), value.clone());
    }
    Value::Object(out)
}

/// TASK-648: the normalized intention arguments of one command:
/// the semantic arguments its handler executes (defaults
/// resolved, tick inputs expanded to all three flags) and
/// nothing else — in particular not `session_id` (the cache is
/// per-session) and not the revision precondition
/// (`expected_revision`) or the key itself, which are guards,
/// not intention.
pub(super) fn intention_args(action: &str, params: &Map<String, Value>) -> Result<Value, Value> {
    match action {
        // TASK-652: the fingerprint intention for both advances
        // is the shared typed request's — same normalized
        // `{ticks, input}` as the handlers execute.
        "runtime.step" => AdvanceRequest::decode(AdvanceKind::Step, params)?.intention_args(),
        "runtime.run" => AdvanceRequest::decode(AdvanceKind::Run, params)?.intention_args(),
        "runtime.input" => Ok(json!({
            "input": semantic_optional_input(params)?
                .unwrap_or_else(|| tick_input_value(&TickInput::NONE)),
        })),
        "runtime.pause" => match params.get("paused") {
            Some(Value::Bool(paused)) => Ok(json!({ "paused": paused })),
            _ => Err(err(
                "invalid_input",
                "argument `paused` must be a boolean".to_string(),
            )),
        },
        "runtime.step_once" => Ok(json!({})),
        "runtime.tape" => {
            let tape = params
                .get("tape")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    err(
                        "invalid_input",
                        "argument `tape` must be an array of input objects".to_string(),
                    )
                })?;
            let inputs: Vec<Value> = tape
                .iter()
                .map(|entry| tick_input_from(entry).map(|input| tick_input_value(&input)))
                .collect::<Result<Vec<_>, Value>>()?;
            Ok(json!({
                "tape": inputs,
                "max_ticks": arg_u64(params, "max_ticks")?.unwrap_or(tape.len() as u64),
                "wait_for_kind": arg_opt_string(params, "wait_for_kind"),
            }))
        }
        "runtime.batch" => {
            let raw_ops = params.get("ops").and_then(Value::as_array).ok_or_else(|| {
                err(
                    "invalid_input",
                    "argument `ops` must be an array of {method, params} objects".to_string(),
                )
            })?;
            let mut ops = Vec::with_capacity(raw_ops.len());
            for raw in raw_ops {
                let object = raw.as_object().ok_or_else(|| {
                    err("invalid_input", "batch op must be an object".to_string())
                })?;
                let method = object
                    .get("method")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        err("invalid_input", "batch op must name a `method`".to_string())
                    })?;
                let sub = match object.get("params") {
                    None | Some(Value::Null) => Map::new(),
                    Some(Value::Object(map)) => map.clone(),
                    Some(_) => {
                        return Err(err(
                            "invalid_input",
                            "batch op `params` must be an object".to_string(),
                        ));
                    }
                };
                ops.push(json!({
                    "method": method,
                    "args": intention_args(method, &sub)?,
                }));
            }
            Ok(json!({ "ops": ops }))
        }
        _ => Ok(raw_intention_args(params)),
    }
}

/// TASK-648: stable identity of one intended command (action +
/// normalized intention arguments, canonicalized), as stored
/// beside its confirmed result in the per-session cache.
pub(super) fn operation_fingerprint(
    action: &str,
    params: &Map<String, Value>,
) -> Result<String, Value> {
    let identity = json!({
        "action": action,
        "args": intention_args(action, params)?,
    });
    serde_json::to_string(&canonicalize_value(&identity)).map_err(|error| {
        err(
            "invalid_input",
            format!("operation is not serializable: {error}"),
        )
    })
}

// TASK-739 (AC3): pure intention-identity cohort — no session.
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn map_of(value: Value) -> Map<String, Value> {
        value.as_object().expect("params object").clone()
    }

    #[test]
    fn canonicalize_sorts_keys_recursively() {
        let value = canonicalize_value(&json!({ "b": { "d": 1, "c": 2 }, "a": 3 }));
        assert_eq!(
            serde_json::to_string(&value).unwrap(),
            "{\"a\":3,\"b\":{\"c\":2,\"d\":1}}"
        );
    }

    #[test]
    fn fingerprint_is_invariant_under_param_key_order() {
        let first = operation_fingerprint(
            "runtime.step",
            &map_of(json!({ "session_id": "s", "ticks": 2, "input": { "right": true } })),
        )
        .unwrap();
        let reordered = operation_fingerprint(
            "runtime.step",
            &map_of(json!({ "input": { "right": true }, "ticks": 2, "session_id": "s" })),
        )
        .unwrap();
        assert_eq!(first, reordered);
    }

    #[test]
    fn fingerprint_distinguishes_ticks_and_summary() {
        let base = operation_fingerprint(
            "runtime.step",
            &map_of(json!({ "ticks": 2, "input": { "right": true } })),
        )
        .unwrap();
        let other_ticks = operation_fingerprint(
            "runtime.step",
            &map_of(json!({ "ticks": 3, "input": { "right": true } })),
        )
        .unwrap();
        let summarized = operation_fingerprint(
            "runtime.step",
            &map_of(json!({ "ticks": 2, "input": { "right": true }, "summary": true })),
        )
        .unwrap();
        assert_ne!(base, other_ticks);
        assert_ne!(base, summarized);
    }

    #[test]
    fn raw_args_drop_guards_and_nulls() {
        let raw = raw_intention_args(&map_of(json!({
            "session_id": "s",
            "idempotency_key": "k",
            "expected_revision": 4,
            "jump_enabled": false,
            "output_path": null,
        })));
        assert_eq!(raw, json!({ "jump_enabled": false }));
    }
}
