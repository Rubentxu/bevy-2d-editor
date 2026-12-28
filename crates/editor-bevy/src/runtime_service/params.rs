//! Edge decode seam of the runtime service (TASK-739): JSON
//! params into typed values. Change reason: wire param shapes,
//! defaults and caps (TASK-652/654/670). Pure — no session state.

use serde_json::{Map, Value, json};

use editor_model::SceneDocument;
use examples_bevy_harness::TickInput;
use gameplay_runtime::SimulationRulesVersion;

use super::{MAX_RUN_TICKS, MAX_STEP_TICKS, err};

/// TASK-670: the simulation rules version a scene document
/// declares, read from the preserved extension data (the
/// scene JSON top-level `simulation_rules_version` lands
/// there, ADR-0046 rule 2) — the runtime-service mirror of
/// play-scene's `declared_rules_version` over the raw JSON:
/// absent reads as the historical version, a string parses
/// through [`SimulationRulesVersion::parse`], an unknown id
/// or a non-string value refuses the launch before any
/// session exists.
pub(super) fn declared_rules_version(
    doc: &SceneDocument,
    path: &str,
) -> Result<SimulationRulesVersion, Value> {
    match doc.extension_data.get("simulation_rules_version") {
        None => Ok(SimulationRulesVersion::Historical10Hz),
        Some(Value::String(id)) => SimulationRulesVersion::parse(id)
            .map_err(|diagnostic| err("invalid_input", format!("scene {path}: {diagnostic}"))),
        Some(other) => Err(err(
            "invalid_input",
            format!("scene {path}: simulation_rules_version must be a string id, found {other}"),
        )),
    }
}

pub(super) fn arg_string(params: &Map<String, Value>, key: &str) -> Result<String, Value> {
    match params.get(key) {
        Some(Value::String(text)) if !text.is_empty() => Ok(text.clone()),
        _ => Err(err(
            "invalid_input",
            format!("argument `{key}` must be a non-empty string"),
        )),
    }
}

pub(super) fn arg_opt_string(params: &Map<String, Value>, key: &str) -> Option<String> {
    match params.get(key) {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

pub(super) fn arg_u64(params: &Map<String, Value>, key: &str) -> Result<Option<u64>, Value> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => match n.as_u64() {
            Some(v) => Ok(Some(v)),
            None => Err(err(
                "invalid_input",
                format!("argument `{key}` must be a non-negative integer"),
            )),
        },
        _ => Err(err(
            "invalid_input",
            format!("argument `{key}` must be a non-negative integer"),
        )),
    }
}

/// TASK-654 (R24-05): opt-in summarized snapshot. Absent or
/// null keeps the full response (the historical default);
/// only an explicit boolean selects the mode, anything else
/// is `invalid_input` before any mutation.
pub(super) fn arg_summary(params: &Map<String, Value>) -> Result<bool, Value> {
    match params.get("summary") {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(summary)) => Ok(*summary),
        _ => Err(err(
            "invalid_input",
            "argument `summary` must be a boolean".to_string(),
        )),
    }
}

pub(super) fn arg_idempotency_key(params: &Map<String, Value>) -> Result<Option<String>, Value> {
    match params.get("idempotency_key") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if !text.is_empty() => Ok(Some(text.clone())),
        _ => Err(err(
            "invalid_input",
            "argument `idempotency_key` must be a non-empty string".to_string(),
        )),
    }
}

/// One tick input from a JSON object (`{left, right, jump}` flags).
pub(super) fn tick_input_from(value: &Value) -> Result<TickInput, Value> {
    let obj = value.as_object().ok_or_else(|| {
        err(
            "invalid_input",
            "argument `input` must be an object".to_string(),
        )
    })?;
    let flag = |key: &str| -> Result<bool, Value> {
        match obj.get(key) {
            None | Some(Value::Null) => Ok(false),
            Some(Value::Bool(b)) => Ok(*b),
            _ => Err(err(
                "invalid_input",
                format!("argument `input.{key}` must be a boolean"),
            )),
        }
    };
    Ok(TickInput {
        left: flag("left")?,
        right: flag("right")?,
        jump: flag("jump")?,
    })
}

pub(super) fn parse_tick_input(params: &Map<String, Value>) -> Result<TickInput, Value> {
    match params.get("input") {
        None | Some(Value::Null) => Ok(TickInput::NONE),
        Some(value) => tick_input_from(value),
    }
}

/// TASK-648: semantic value of one tick input, always with all
/// three flags explicit (absent/null flags read as `false` by
/// [`tick_input_from`]).
pub(super) fn tick_input_value(input: &TickInput) -> Value {
    json!({ "left": input.left, "right": input.right, "jump": input.jump })
}

/// The `input` argument as a typed candidate: `None` when
/// absent/null ("keep the held input"), otherwise the
/// replacement to hold (an empty object decodes to
/// `Some(TickInput::NONE)`, releasing every key).
pub(super) fn decoded_optional_input(
    params: &Map<String, Value>,
) -> Result<Option<TickInput>, Value> {
    match params.get("input") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => tick_input_from(value).map(Some),
    }
}

/// TASK-648: the input argument of an advance as presented:
/// `None` when absent/null ("keep the held input"), otherwise
/// the normalized replacement input.
pub(super) fn semantic_optional_input(params: &Map<String, Value>) -> Result<Option<Value>, Value> {
    decoded_optional_input(params).map(|input| input.as_ref().map(tick_input_value))
}

/// TASK-652 (R24-16): the two bounded advances share one typed
/// edge decode; only the tick default/requirement and the cap
/// differ per operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AdvanceKind {
    Step,
    Run,
}

impl AdvanceKind {
    pub(super) fn action(self) -> &'static str {
        match self {
            Self::Step => "runtime.step",
            Self::Run => "runtime.run",
        }
    }

    fn tick_cap(self) -> u64 {
        match self {
            Self::Step => MAX_STEP_TICKS,
            Self::Run => MAX_RUN_TICKS,
        }
    }

    fn cap_noun(self) -> &'static str {
        match self {
            Self::Step => "step",
            Self::Run => "run",
        }
    }
}

/// TASK-652: one `runtime.step`/`runtime.run` request decoded
/// from JSON params at the handler edge. `ticks` is resolved
/// per operation (step defaults to 1, run requires it); the
/// input candidate keeps the absent-vs-neutral distinction
/// (`Ok(None)` keeps the held control, `Ok(Some(_))` replaces
/// it). An input rejection rides inside the request and is
/// surfaced by [`AdvanceRequest::candidate_for`] only after
/// the guard and the pause gate, preserving the TASK-647/648
/// precedence; the cap is validated separately
/// ([`AdvanceRequest::validate_cap`]) so the TASK-648
/// fingerprint below stays cap-free, exactly as before.
pub(super) struct AdvanceRequest {
    pub(super) ticks: u64,
    input: Result<Option<TickInput>, Value>,
    /// TASK-654: opt-in summarized snapshot for the result.
    pub(super) summary: bool,
}

impl AdvanceRequest {
    pub(super) fn decode(kind: AdvanceKind, params: &Map<String, Value>) -> Result<Self, Value> {
        let ticks = match kind {
            AdvanceKind::Step => arg_u64(params, "ticks")?.unwrap_or(1),
            AdvanceKind::Run => arg_u64(params, "ticks")?
                .ok_or_else(|| err("invalid_input", "argument `ticks` is required".to_string()))?,
        };
        Ok(Self {
            ticks,
            input: decoded_optional_input(params),
            summary: arg_summary(params)?,
        })
    }

    pub(super) fn validate_cap(&self, kind: AdvanceKind) -> Result<(), Value> {
        if self.ticks > kind.tick_cap() {
            return Err(err(
                "invalid_input",
                format!(
                    "argument `ticks` exceeds the {} cap of {}",
                    kind.cap_noun(),
                    kind.tick_cap()
                ),
            ));
        }
        Ok(())
    }

    /// The candidate replacement for the held input, or the
    /// deferred input rejection.
    fn candidate(&self) -> Result<Option<TickInput>, Value> {
        match &self.input {
            Ok(candidate) => Ok(*candidate),
            Err(error) => Err(error.clone()),
        }
    }

    /// The shared keep-vs-replace decision: the candidate to
    /// confirm afterwards and the effective input to tick with
    /// (the candidate, or the held input when none was given).
    pub(super) fn candidate_for(
        &self,
        held: TickInput,
    ) -> Result<(Option<TickInput>, TickInput), Value> {
        let candidate = self.candidate()?;
        Ok((candidate, candidate.unwrap_or(held)))
    }

    /// TASK-648: the normalized intention arguments — the same
    /// `{ticks, input}` the previous per-handler parsing fed
    /// the fingerprint. TASK-654: `summary` rides along
    /// because it shapes the confirmed result a key replays:
    /// a summary result must never replay as a full response
    /// (or the reverse) under the same key.
    pub(super) fn intention_args(&self) -> Result<Value, Value> {
        let input = self.input.as_ref().map_err(|error| error.clone())?;
        Ok(json!({
            "ticks": self.ticks,
            "input": input.as_ref().map(tick_input_value),
            "summary": self.summary,
        }))
    }
}

// TASK-739 (AC3): pure edge-decode cohort — no session needed.
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn map_of(value: Value) -> Map<String, Value> {
        value.as_object().expect("params object").clone()
    }

    #[test]
    fn absent_input_keeps_held_empty_object_releases() {
        assert_eq!(decoded_optional_input(&map_of(json!({}))).unwrap(), None);
        assert_eq!(
            decoded_optional_input(&map_of(json!({ "input": null }))).unwrap(),
            None
        );
        assert_eq!(
            decoded_optional_input(&map_of(json!({ "input": {} }))).unwrap(),
            Some(TickInput::NONE)
        );
        assert_eq!(
            decoded_optional_input(&map_of(json!({ "input": { "right": true } }))).unwrap(),
            Some(TickInput {
                left: false,
                right: true,
                jump: false,
            })
        );
    }

    #[test]
    fn tick_input_rejects_non_boolean_flag() {
        let error = tick_input_from(&json!({ "jump": "yes" })).unwrap_err();
        assert_eq!(error["code"], json!("invalid_input"));
    }

    #[test]
    fn summary_defaults_false_and_rejects_non_boolean() {
        assert!(!arg_summary(&map_of(json!({}))).unwrap());
        assert!(arg_summary(&map_of(json!({ "summary": true }))).unwrap());
        let error = arg_summary(&map_of(json!({ "summary": "yes" }))).unwrap_err();
        assert_eq!(error["code"], json!("invalid_input"));
    }

    #[test]
    fn step_defaults_to_one_tick_and_run_requires_ticks() {
        let step = AdvanceRequest::decode(AdvanceKind::Step, &map_of(json!({}))).unwrap();
        assert_eq!(step.ticks, 1);
        let error = AdvanceRequest::decode(AdvanceKind::Run, &map_of(json!({})))
            .err()
            .expect("run without ticks is rejected");
        assert_eq!(error["code"], json!("invalid_input"));
    }

    #[test]
    fn step_cap_rejects_over_max_but_accepts_at_max() {
        let over = AdvanceRequest::decode(
            AdvanceKind::Step,
            &map_of(json!({ "ticks": MAX_STEP_TICKS + 1 })),
        )
        .unwrap();
        assert!(over.validate_cap(AdvanceKind::Step).is_err());
        let at_max = AdvanceRequest::decode(
            AdvanceKind::Step,
            &map_of(json!({ "ticks": MAX_STEP_TICKS })),
        )
        .unwrap();
        assert!(at_max.validate_cap(AdvanceKind::Step).is_ok());
    }
}
