//! Playtest service (TASK-254): record/verify/inspect the shared
//! gameplay replay core over native surfaces.
//!
//! One core, every surface: playback runs through
//! `gameplay_runtime::inspect_replay_with_window` over a freshly
//! built [`build_reference_lab_app`] — the same systems bundle,
//! manual clock and tick inputs as the editor preview and the
//! headless harness. There is deliberately no second simulator
//! and no parallel registry: the CLI (`editor-playtest-cli`),
//! the persistent SDK server (`playtest.*` methods) and the MCP
//! server (`playtest.*` tools) all call this service.
//!
//! Correction proposals (the copilot half): when playback
//! diverges on an entity translation axis and the scene document
//! carries that entity with an `editor.Transform2D` component,
//! [`correction_for`] builds a TASK-248 [`PendingChangeSet`]
//! aligning that axis with the recording. The proposal is
//! *staged* ([`ChangeSetService::propose`]) and returned to the
//! caller; this service never applies it — applying stays the
//! explicit, authorized `change-set-apply` lane. Non-axis
//! divergences (tampered inputs, Lab events, missing entities)
//! propose nothing, and say so.
//!
//! Determinism: every payload this service emits carries the
//! digest algorithm id and the declared
//! [`REPLAY_DETERMINISM_LIMITS`] verbatim, so no surface can
//! over-promise cross-platform bit-exactness.

use editor_model::SceneDocument;
use editor_model::command::Command;
use editor_model::pending_change_set::PendingChangeSet;
use editor_model::semantic_selection::{ObservedRevision, document_revision};
use gameplay_runtime::{
    DEFAULT_DIVERGENCE_WINDOW_RADIUS, DivergenceReport, FirstDifference, InspectionOutcome,
    REFERENCE_LAB_FINGERPRINT, REPLAY_DETERMINISM_LIMITS, REPLAY_DIGEST_ALGO, Replay, ReplayError,
    build_reference_lab_app, inspect_replay_with_window, render_window,
};
use serde_json::{Value, json};

/// Failure of one playtest operation: stable machine-readable
/// `code` + human `message`, the shared error object every
/// surface wraps in its own envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaytestError {
    /// Stable machine-readable code (`invalid_format`,
    /// `world_mismatch`, `revision_conflict`, …).
    pub code: &'static str,
    /// Human-readable message (the core error's own text).
    pub message: String,
}

impl PlaytestError {
    /// Build from a stable code and message.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// Malformed caller input (bad JSON, bad arguments).
    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::new("invalid_input", message)
    }

    /// The shared `error` object: `{code, message}`.
    pub fn error_object(&self) -> Value {
        json!({ "code": self.code, "message": self.message })
    }
}

impl std::fmt::Display for PlaytestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for PlaytestError {}

impl From<ReplayError> for PlaytestError {
    fn from(error: ReplayError) -> Self {
        let code = match &error {
            ReplayError::UnsupportedVersion { .. } => "unsupported_version",
            ReplayError::WorldMismatch { .. } => "world_mismatch",
            ReplayError::Divergence { .. } => "divergence",
            ReplayError::Truncated { .. } => "truncated",
            ReplayError::InvalidFormat(_) => "invalid_format",
            ReplayError::UnrecordedShots { .. } => "unrecorded_shots",
        };
        Self::new(code, error.to_string())
    }
}

impl From<editor_model::ProposalError> for PlaytestError {
    fn from(error: editor_model::ProposalError) -> Self {
        Self::new(error.code(), error.message())
    }
}

/// The determinism declaration every payload carries next to the
/// digest algorithm id (TASK-254: declared, never implied).
pub fn determinism_declaration() -> Value {
    json!({
        "digest_algo": REPLAY_DIGEST_ALGO,
        "determinism_limits": REPLAY_DETERMINISM_LIMITS,
    })
}

/// Parse a replay JSON document, failing typed (never panicking)
/// on malformed input. Structural validation happens in
/// `Replay::validate` during playback/inspection.
pub fn parse_replay_text(text: &str) -> Result<Replay, PlaytestError> {
    Replay::from_json(text).map_err(PlaytestError::from)
}

/// Play a replay back over the canonical reference Lab world and
/// inspect the outcome: verified, or the first divergence with
/// its ±`window_radius` window. Replays recorded against a
/// different world fingerprint fail typed (`world_mismatch`)
/// before any tick runs — document-backed worlds are verified
/// from Rust through `inspect_replay` directly.
pub fn verify_replay(
    replay: &Replay,
    window_radius: u64,
) -> Result<InspectionOutcome, PlaytestError> {
    let mut app = build_reference_lab_app();
    inspect_replay_with_window(&mut app, replay, REFERENCE_LAB_FINGERPRINT, window_radius)
        .map_err(PlaytestError::from)
}

/// [`verify_replay`] over replay JSON text, rendered as the
/// shared success envelope: outcome, verdict or divergence
/// report, plus the determinism declaration.
pub fn verify_replay_text(text: &str, window_radius: u64) -> Result<Value, PlaytestError> {
    let replay = parse_replay_text(text)?;
    let outcome = verify_replay(&replay, window_radius)?;
    let mut envelope = determinism_declaration();
    envelope["ok"] = json!(true);
    match &outcome {
        InspectionOutcome::Verified(verdict) => {
            envelope["outcome"] = json!("verified");
            envelope["verdict"] = serde_json::to_value(verdict).expect("verdict always serializes");
            envelope["ticks_verified"] = json!(verdict.ticks_verified);
            envelope["final_digest"] = json!(verdict.final_digest);
        }
        InspectionOutcome::Diverged(report) => {
            envelope["outcome"] = json!("diverged");
            envelope["report"] = serde_json::to_value(report).expect("report always serializes");
            envelope["first_divergent_tick"] = json!(report.tick);
            envelope["render_window"] =
                serde_json::to_value(render_window(&replay, report.tick, window_radius))
                    .expect("render window always serializes");
        }
    }
    Ok(envelope)
}

/// Recorded-side inspection of a replay document (no playback):
/// header summary, the recorded tick at `center` (default: the
/// last tick) and the render-window plan around it. Works for
/// replays of any world — playback is [`verify_replay_text`]'s
/// job; this answers "what did the recording say here?".
pub fn inspect_replay_text(
    text: &str,
    center: Option<u64>,
    radius: u64,
) -> Result<Value, PlaytestError> {
    let replay = parse_replay_text(text)?;
    replay.validate().map_err(PlaytestError::from)?;
    let center = center.unwrap_or_else(|| replay.ticks.len() as u64 - 1);
    let recorded = replay.ticks.iter().find(|t| t.tick == center);
    let mut envelope = determinism_declaration();
    envelope["ok"] = json!(true);
    envelope["header"] = serde_json::to_value(&replay.header).expect("header always serializes");
    envelope["tick_count"] = json!(replay.ticks.len());
    envelope["recorded_tick"] = match recorded {
        Some(tick) => json!({
            "tick": tick.tick,
            "input": { "left": tick.input.left, "right": tick.input.right, "jump": tick.input.jump },
            "shot_count": tick.shots.len(),
            "lab_event_count": tick.lab_events.len(),
            "digest": tick.digest,
            "snapshot": serde_json::to_value(&tick.snapshot).expect("snapshot always serializes"),
            "state_summary": tick.state_summary,
        }),
        None => Value::Null,
    };
    envelope["render_window"] = serde_json::to_value(render_window(&replay, center, radius))
        .expect("render window always serializes");
    envelope["playback"] = json!({
        "status": "not_run",
        "reason": "recorded-side inspection only; run verify for playback against the reference world"
    });
    Ok(envelope)
}

/// Render-window plan over replay JSON text, with the capture
/// status declared honestly (TASK-254): the plan is computed
/// here; GPU pixel capture is NOT_RUN because the offscreen
/// harness renders worlds built from scene assets, while a
/// replay's world is the one it was recorded against — wiring
/// capture to that construction is the harness's lane, not a
/// second renderer invented here.
pub fn render_window_text(
    text: &str,
    center: Option<u64>,
    radius: u64,
) -> Result<Value, PlaytestError> {
    let replay = parse_replay_text(text)?;
    replay.validate().map_err(PlaytestError::from)?;
    let center = center.unwrap_or_else(|| replay.ticks.len() as u64 - 1);
    let mut envelope = determinism_declaration();
    envelope["ok"] = json!(true);
    envelope["render_window"] = serde_json::to_value(render_window(&replay, center, radius))
        .expect("render window always serializes");
    envelope["capture"] = json!({
        "status": "NOT_RUN",
        "reason": "offscreen GPU capture renders asset-built worlds; this replay's world \
                   construction is not an asset document, and no second renderer is \
                   introduced here — the plan above lists the exact ticks/digests to capture"
    });
    Ok(envelope)
}

/// Build the copilot correction proposal for a divergence, if
/// the divergence is a document-translation drift (TASK-254).
///
/// Only [`FirstDifference::EntityAxis`] proposes: the named
/// entity must exist in `doc` with an `editor.Transform2D`
/// component; the op sets that axis to the recorded expected
/// value. The returned [`PendingChangeSet`] is stamped with the
/// document revision observed in `doc` (the TASK-248 CAS guard)
/// and authored `agent:playtest-copilot`. It is a proposal
/// only — staging/applying is the caller's explicit decision
/// (`ChangeSetService::propose`, then the authorized apply
/// lane); this function mutates nothing. Any other first
/// difference returns `Ok(None)`: the copilot does not invent
/// document edits for input-side or simulation-side faults.
pub fn correction_for(
    doc: &SceneDocument,
    report: &DivergenceReport,
    now_ms: u64,
) -> Result<Option<PendingChangeSet>, PlaytestError> {
    let FirstDifference::EntityAxis {
        name,
        axis,
        expected,
        actual,
    } = &report.first_difference
    else {
        return Ok(None);
    };
    let Some(entity) = doc.entities.iter().find(|e| &e.name == name) else {
        return Ok(None);
    };
    let Some(component) = entity
        .components
        .iter()
        .find(|c| c.type_id == "editor.Transform2D")
    else {
        return Ok(None);
    };
    let _ = component;
    let axis_letter = match axis {
        0 => "x",
        1 => "y",
        2 => "z",
        _ => return Ok(None),
    };
    let op = Command::SetComponentField {
        entity_id: entity.id.clone(),
        type_id: "editor.Transform2D".to_string(),
        field_path: format!("translation.{axis_letter}"),
        value: json!(expected),
    };
    let ops = vec![serde_json::to_value(op).expect("typed op always serializes")];
    let id = format!(
        "playtest-correction-t{}-{}",
        report.tick,
        name.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>()
    );
    let change_set = PendingChangeSet {
        id,
        origin: "Agent".to_string(),
        actor: "agent:playtest-copilot".to_string(),
        rationale: format!(
            "Playtest divergence at tick {}: entity '{name}' translation.{axis_letter} \
             recorded {expected}, playback {actual}. Align the document with the \
             recording. Proposal only — never applied without authorization.",
            report.tick
        ),
        ops,
        submitted_at_ms: now_ms,
        base_revision: Some(ObservedRevision::new(document_revision(doc))),
        selection: None,
    };
    change_set.validate_shape().map_err(PlaytestError::from)?;
    Ok(Some(change_set))
}

/// Default inspection window radius when a surface passes none.
pub fn default_window_radius() -> u64 {
    DEFAULT_DIVERGENCE_WINDOW_RADIUS
}
