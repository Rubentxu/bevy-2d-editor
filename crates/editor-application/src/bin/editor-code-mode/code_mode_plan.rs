//! Pure data-plan preparation for Code Mode (TASK-661, R24-09c;
//! antecedent TASK-625).
//!
//! This module owns ONLY the static preparation of a Rust data
//! plan: parsing/validating the plan document and the `$step.path`
//! reference rules (collecting, statically checking and resolving
//! references against earlier step results). It spawns nothing,
//! opens no socket and enforces no permission policy: execution,
//! transport, deadlines and the tool allowlist/path confinement
//! stay with their owner in `editor-code-mode.rs`, which calls
//! [`parse_data_plan`] before any transport exists and
//! [`resolve_step_refs`] per step at execution time. Because the
//! preparation is pure, a two-step plan can be validated and its
//! reference to the first step resolved without lifting the MCP
//! server or any transport (TASK-661 AC1), and a forward
//! reference is diagnosed here, before the caller invokes any
//! transport (TASK-661 AC2).

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

/// One validated data-plan step (TASK-625).
#[derive(Debug, Clone)]
pub(crate) struct PlanStep {
    pub(crate) id: String,
    pub(crate) tool: String,
    pub(crate) args: Value,
}

/// Hard cap on steps in one data plan (the 1 MiB file cap is the
/// other bound; the call budget stops execution regardless).
pub(crate) const MAX_PLAN_STEPS: usize = 1024;

/// Parse one `$step.path` reference into segments. `None` when
/// malformed (no step id, or an empty segment). A bare `$` or a
/// string not starting with `$` is a literal, never a reference.
fn parse_ref(text: &str) -> Option<Vec<String>> {
    let rest = text.strip_prefix('$')?;
    if rest.is_empty() {
        return None;
    }
    let segments: Vec<String> = rest.split('.').map(str::to_string).collect();
    if segments.iter().any(|s| s.is_empty()) {
        return None;
    }
    Some(segments)
}

/// Collect every exact-`$ref` string occurring in a JSON value.
fn collect_ref_strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) if text.starts_with('$') && text.len() > 1 => {
            out.push(text.clone());
        }
        Value::Array(items) => {
            for item in items {
                collect_ref_strings(item, out);
            }
        }
        Value::Object(map) => {
            for item in map.values() {
                collect_ref_strings(item, out);
            }
        }
        _ => {}
    }
}

/// Parse and statically validate a data plan: version 1, 1..=
/// [`MAX_PLAN_STEPS`] steps, unique ids (explicit, or `step<N>`
/// 1-based when omitted), non-empty tool names, object args, and
/// every `$ref` naming a strictly earlier step. `Err` is the
/// exact `setup_error` message; nothing has executed yet.
pub(crate) fn parse_data_plan(bytes: &[u8]) -> Result<Vec<PlanStep>, String> {
    let root: Value =
        serde_json::from_slice(bytes).map_err(|e| format!("data plan is not valid JSON: {e}"))?;
    let obj = root
        .as_object()
        .ok_or_else(|| "data plan root must be a JSON object".to_string())?;
    if obj.get("version").and_then(Value::as_u64) != Some(1) {
        return Err(format!(
            "data plan `version` must be 1, got {}",
            obj.get("version").cloned().unwrap_or(Value::Null)
        ));
    }
    let raw_steps = obj
        .get("steps")
        .and_then(Value::as_array)
        .ok_or_else(|| "data plan `steps` must be an array".to_string())?;
    if raw_steps.is_empty() {
        return Err("data plan `steps` must not be empty".to_string());
    }
    if raw_steps.len() > MAX_PLAN_STEPS {
        return Err(format!(
            "data plan has {} steps, over the {MAX_PLAN_STEPS} step limit",
            raw_steps.len()
        ));
    }
    let mut steps: Vec<PlanStep> = Vec::with_capacity(raw_steps.len());
    let mut seen_ids: HashSet<String> = HashSet::new();
    for (index, raw) in raw_steps.iter().enumerate() {
        let step_obj = raw
            .as_object()
            .ok_or_else(|| format!("plan step {} must be an object", index + 1))?;
        let tool = step_obj
            .get("tool")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| format!("plan step {} needs a non-empty `tool` string", index + 1))?
            .to_string();
        let id = match step_obj.get("id") {
            Some(Value::String(text)) if !text.is_empty() => text.clone(),
            Some(_) => {
                return Err(format!(
                    "plan step {} `id` must be a non-empty string",
                    index + 1
                ));
            }
            None => format!("step{}", index + 1),
        };
        if !seen_ids.insert(id.clone()) {
            return Err(format!("duplicate plan step id `{id}`"));
        }
        let args = match step_obj.get("args") {
            Some(value @ Value::Object(_)) => value.clone(),
            Some(_) => return Err(format!("plan step `{id}` `args` must be a JSON object")),
            None => json!({}),
        };
        steps.push(PlanStep { id, tool, args });
    }
    // Static reference check: `$ref` ids must name earlier steps
    // (a forward or unknown reference is a setup error, so a
    // malformed plan never executes a single step).
    for (index, step) in steps.iter().enumerate() {
        let mut refs = Vec::new();
        collect_ref_strings(&step.args, &mut refs);
        for reference in refs {
            let segments = parse_ref(&reference).ok_or_else(|| {
                format!(
                    "plan step `{}` has malformed reference `{reference}`",
                    step.id
                )
            })?;
            let target = &segments[0];
            let earlier = steps[..index].iter().any(|s| &s.id == target);
            if !earlier {
                return Err(format!(
                    "plan step `{}` references `{reference}`, but `{target}` \
                     is not an earlier step id",
                    step.id
                ));
            }
        }
    }
    Ok(steps)
}

/// Resolve every exact-`$ref` string in one step's args against
/// earlier step results. Dotted segments traverse objects by key
/// and arrays by numeric index. `Err` names the failing
/// reference; the caller stops the plan without executing it.
pub(crate) fn resolve_step_refs(
    args: &Value,
    results: &HashMap<String, Value>,
) -> Result<Value, String> {
    match args {
        Value::String(text) if text.starts_with('$') && text.len() > 1 => {
            let segments =
                parse_ref(text).ok_or_else(|| format!("malformed reference `{text}`"))?;
            let mut current = results.get(&segments[0]).ok_or_else(|| {
                format!("reference `{text}` names unknown step `{}`", segments[0])
            })?;
            for segment in &segments[1..] {
                current = match current {
                    Value::Object(map) => map
                        .get(segment)
                        .ok_or_else(|| format!("reference `{text}` has no field `{segment}`"))?,
                    Value::Array(items) => {
                        let index: usize = segment.parse().map_err(|_| {
                            format!(
                                "reference `{text}` segment `{segment}` is not \
                                 an array index"
                            )
                        })?;
                        items.get(index).ok_or_else(|| {
                            format!("reference `{text}` index {index} is out of range")
                        })?
                    }
                    other => {
                        return Err(format!(
                            "reference `{text}` cannot descend into {} at \
                             `{segment}`",
                            match other {
                                Value::Null => "null",
                                Value::Bool(_) => "a boolean",
                                Value::Number(_) => "a number",
                                Value::String(_) => "a string",
                                _ => "a value",
                            }
                        ));
                    }
                };
            }
            Ok(current.clone())
        }
        Value::String(_) | Value::Number(_) | Value::Bool(_) | Value::Null => Ok(args.clone()),
        Value::Array(items) => items
            .iter()
            .map(|item| resolve_step_refs(item, results))
            .collect::<Result<Vec<Value>, String>>()
            .map(Value::Array),
        Value::Object(map) => {
            let mut out = serde_json::Map::with_capacity(map.len());
            for (key, value) in map {
                out.insert(key.clone(), resolve_step_refs(value, results)?);
            }
            Ok(Value::Object(out))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TASK-661 AC1: a two-step plan validates and its second
    /// step's reference to the first step resolves — entirely in
    /// this pure module, with no MCP server or transport lifted
    /// (the first step's result is supplied as plain data).
    #[test]
    fn ac1_two_step_plan_resolves_first_step_reference_without_server() {
        let plan = br#"{"version":1,"steps":[
            {"id":"plan","tool":"game.plan","args":{"template":"tpl/player"}},
            {"id":"build","tool":"game.build",
             "args":{"expected_revision":"$plan.identity.revision"}}
        ]}"#;
        let steps = parse_data_plan(plan).unwrap();
        assert_eq!(steps.len(), 2);

        let mut results: HashMap<String, Value> = HashMap::new();
        results.insert(
            steps[0].id.clone(),
            json!({ "identity": { "revision": "rev-42" } }),
        );
        let resolved = resolve_step_refs(&steps[1].args, &results).unwrap();
        assert_eq!(resolved["expected_revision"], json!("rev-42"));
    }

    /// TASK-661 AC2: a forward reference is diagnosed by the pure
    /// parse itself. The binary calls `parse_data_plan` before
    /// spawning the MCP client or touching any transport, so this
    /// `Err` is the diagnostic produced before transport is ever
    /// invoked — there is no transport in this module to invoke.
    #[test]
    fn ac2_forward_reference_is_diagnosed_at_parse_time() {
        let plan = br#"{"version":1,"steps":[
            {"id":"a","tool":"x.a","args":{"v":"$b.rev"}},
            {"id":"b","tool":"x.b"}]}"#;
        let message = parse_data_plan(plan).unwrap_err();
        assert!(
            message.contains("is not an earlier step id"),
            "forward ref must be diagnosed as not-earlier, got: {message}"
        );
        assert!(message.contains("`b`"), "got: {message}");
    }

    /// TASK-625: plan parsing assigns positional ids, rejects
    /// duplicates and statically rejects forward/unknown refs —
    /// a malformed plan fails before anything executes.
    #[test]
    fn data_plan_parse_validates_ids_and_refs() {
        let ok = br#"{"version":1,"steps":[
            {"tool":"game.plan","args":{"template":"tpl/player"}},
            {"id":"build","tool":"game.build",
             "args":{"expected_revision":"$step1.identity.revision"}}
        ]}"#;
        let steps = parse_data_plan(ok).unwrap();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].id, "step1", "omitted id gets positional id");
        assert_eq!(steps[1].id, "build");

        for (name, bad) in [
            (
                "duplicate id",
                br#"{"version":1,"steps":[
                    {"id":"a","tool":"x.a"},
                    {"id":"a","tool":"x.b"}]}"#
                    .as_slice(),
            ),
            (
                "forward ref",
                br#"{"version":1,"steps":[
                    {"id":"a","tool":"x.a","args":{"v":"$b.rev"}},
                    {"id":"b","tool":"x.b"}]}"#
                    .as_slice(),
            ),
            (
                "unknown ref",
                br#"{"version":1,"steps":[
                    {"id":"a","tool":"x.a","args":{"v":"$nope.rev"}}]}"#
                    .as_slice(),
            ),
            (
                "malformed ref",
                br#"{"version":1,"steps":[
                    {"id":"a","tool":"x.a","args":{"v":"$a..rev"}}]}"#
                    .as_slice(),
            ),
            (
                "wrong version",
                br#"{"version":2,"steps":[{"tool":"x.a"}]}"#.as_slice(),
            ),
            ("empty steps", br#"{"version":1,"steps":[]}"#.as_slice()),
            (
                "non-object args",
                br#"{"version":1,"steps":[{"tool":"x.a","args":[1]}]}"#.as_slice(),
            ),
        ] {
            assert!(
                parse_data_plan(bad).is_err(),
                "{name} plan must be rejected"
            );
        }
    }

    /// TASK-625: `$ref` resolution traverses objects and arrays,
    /// substitutes exact strings only, and fails loudly on a
    /// missing path (never a silent literal).
    #[test]
    fn data_plan_ref_resolution() {
        let mut results: HashMap<String, Value> = HashMap::new();
        results.insert(
            "plan".to_string(),
            json!({ "identity": { "revision": "rev-1" }, "items": ["a", "b"] }),
        );
        let args = json!({
            "expected_revision": "$plan.identity.revision",
            "second": "$plan.items.1",
            "literal": "plain $not-a-ref-at-start",
            "bare_dollar": "$",
            "nested": [{ "deep": "$plan.identity" }],
        });
        let resolved = resolve_step_refs(&args, &results).unwrap();
        assert_eq!(resolved["expected_revision"], json!("rev-1"));
        assert_eq!(resolved["second"], json!("b"));
        assert_eq!(resolved["literal"], json!("plain $not-a-ref-at-start"));
        assert_eq!(resolved["bare_dollar"], json!("$"));
        assert_eq!(
            resolved["nested"][0]["deep"],
            json!({ "revision": "rev-1" })
        );
        assert!(
            resolve_step_refs(&json!({ "v": "$plan.identity.missing" }), &results).is_err(),
            "missing field must fail resolution"
        );
        assert!(
            resolve_step_refs(&json!({ "v": "$plan.items.9" }), &results).is_err(),
            "out-of-range index must fail resolution"
        );
    }
}
