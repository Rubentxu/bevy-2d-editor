//! Playtest service (TASK-254, TASK-267): record/verify/inspect
//! the shared gameplay replay core over native surfaces.
//!
//! One core, every surface: playback runs through
//! `gameplay_runtime::inspect_replay_with_window` over a freshly
//! built world — [`build_reference_lab_app`] by default, or
//! [`build_document_app`] for a user scene document — the same
//! systems bundle, manual clock and tick inputs as the editor
//! preview and the headless harness. There is deliberately no
//! second simulator and no parallel registry: the CLI
//! (`editor-playtest-cli`), the persistent SDK server
//! (`playtest.*` methods) and the MCP server (`playtest.*` tools)
//! all call this service.
//!
//! TASK-267 (user projects): a replay recorded against any scene
//! document verifies against that same document. The world
//! fingerprint is derived from the document itself
//! ([`document_world_fingerprint`]) instead of being fixed to
//! the reference Lab, and the document world is built through
//! the harness loader (`spawn_scene_asset`) — the exact
//! construction `HeadlessRunner`/`play-scene` run a user project
//! with. A replay whose header fingerprint differs from the
//! document's derived fingerprint fails typed (`world_mismatch`)
//! before any tick runs; it never yields an empty PASS. The
//! reference Lab remains the default world when no document is
//! supplied, so existing recordings and surfaces are unchanged.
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

use bevy::prelude::App;
use editor_model::SceneDocument;
use editor_model::command::Command;
use editor_model::pending_change_set::PendingChangeSet;
use editor_model::semantic_selection::{ObservedRevision, document_revision};
use gameplay_runtime::{
    DEFAULT_DIVERGENCE_WINDOW_RADIUS, DivergenceReport, FirstDifference, InspectionOutcome,
    REFERENCE_LAB_FINGERPRINT, REPLAY_DETERMINISM_LIMITS, REPLAY_DIGEST_ALGO, Replay, ReplayError,
    ReplayRecorder, TickInput, add_manual_update_stack, build_reference_lab_app,
    inspect_replay_with_window, reference_tick_dt, render_window, reset_match_state,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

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
/// before any tick runs — for user projects use
/// [`verify_replay_document`], which derives the fingerprint
/// from the scene document being verified (TASK-267).
pub fn verify_replay(
    replay: &Replay,
    window_radius: u64,
) -> Result<InspectionOutcome, PlaytestError> {
    let mut app = build_reference_lab_app();
    inspect_replay_with_window(&mut app, replay, REFERENCE_LAB_FINGERPRINT, window_radius)
        .map_err(PlaytestError::from)
}

/// Shared success envelope for a playback outcome: outcome,
/// verdict or divergence report, the world the replay was
/// verified against, plus the determinism declaration. Both the
/// reference-Lab and document-backed verifications render
/// through this one shape (TASK-267: same contract, any world).
fn outcome_envelope(
    outcome: &InspectionOutcome,
    replay: &Replay,
    window_radius: u64,
    world: Value,
) -> Value {
    let mut envelope = determinism_declaration();
    envelope["ok"] = json!(true);
    envelope["world"] = world;
    match outcome {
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
                serde_json::to_value(render_window(replay, report.tick, window_radius))
                    .expect("render window always serializes");
        }
    }
    envelope
}

/// The `world` object of the reference-Lab envelopes.
fn reference_lab_world() -> Value {
    json!({
        "kind": "reference_lab",
        "fingerprint": REFERENCE_LAB_FINGERPRINT,
    })
}

/// [`verify_replay`] over replay JSON text, rendered as the
/// shared success envelope: outcome, verdict or divergence
/// report, plus the determinism declaration.
pub fn verify_replay_text(text: &str, window_radius: u64) -> Result<Value, PlaytestError> {
    let replay = parse_replay_text(text)?;
    let outcome = verify_replay(&replay, window_radius)?;
    Ok(outcome_envelope(
        &outcome,
        &replay,
        window_radius,
        reference_lab_world(),
    ))
}

// ─────────────────────────────────────────────────────────────────────────
// Document-backed worlds (TASK-267): any user project, not only the Lab
// ─────────────────────────────────────────────────────────────────────────

/// Canonical JSON with object keys sorted recursively, so the
/// document fingerprint does not depend on `serde_json` map
/// ordering features or authoring key order.
fn canonical_json(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => serde_json::to_string(s).expect("string always serializes"),
        Value::Array(items) => {
            let inner: Vec<String> = items.iter().map(canonical_json).collect();
            format!("[{}]", inner.join(","))
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let inner: Vec<String> = keys
                .iter()
                .map(|k| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(*k).expect("string always serializes"),
                        canonical_json(&map[*k])
                    )
                })
                .collect();
            format!("{{{}}}", inner.join(","))
        }
    }
}

/// World fingerprint derived from a scene document (TASK-267):
/// `doc-world-v1:` + SHA-256 hex over the canonical projection
/// of everything world construction consumes — the scene id and,
/// in document (spawn) order, each entity's name and every
/// component's `type_id` + canonical values. Entity order is
/// part of the identity because the shared snapshot keys
/// entities by name, so spawn order decides duplicate-name
/// collapse. Two documents that spawn the same simulation world
/// fingerprint identically; any simulation-relevant edit
/// (spawn transform, controller/patrol fields, entity set)
/// changes the fingerprint fail-closed, and a replay recorded
/// against a different projection then fails typed
/// `world_mismatch` instead of verifying against the wrong
/// world. The digest/tick determinism limits are unchanged
/// ([`REPLAY_DETERMINISM_LIMITS`]); this derives *which* world a
/// replay belongs to, never a stronger determinism promise.
pub fn document_world_fingerprint(doc: &SceneDocument) -> String {
    let mut payload = String::from("doc-world-v1\n");
    payload.push_str(&format!("scene={}\n", doc.scene_id));
    for entity in &doc.entities {
        payload.push_str(&format!("entity {}\n", entity.name));
        for component in &entity.components {
            payload.push_str(&format!(
                "comp {} {}\n",
                component.type_id,
                canonical_json(&component.values)
            ));
        }
    }
    let digest = Sha256::digest(payload.as_bytes());
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    format!("doc-world-v1:{hex}")
}

/// The `world` object of document-backed envelopes.
fn document_world(doc: &SceneDocument) -> Value {
    json!({
        "kind": "document",
        "scene_id": doc.scene_id,
        "fingerprint": document_world_fingerprint(doc),
    })
}

/// Build the playback `App` for a user scene document (TASK-267):
/// the manual update stack under the shared systems bundle,
/// warm-up on the empty world, then the harness loader spawn
/// (`spawn_scene_asset` over the flat editor-scene conversion —
/// the exact construction `HeadlessRunner` and `play-scene` run
/// a user project with), then the match-state reset. No second
/// simulator: recording and verification both run this
/// construction through the one `gameplay-runtime` core.
///
/// Supported document subset (declared, loader-defined):
/// `editor.Name`, `editor.Transform2D`, `editor.Sprite2D`,
/// `editor.Visible`, `game.PlayerController`, `game.EnemyPatrol`
/// plus the name-implied markers (`Pickup`, `Hazard*`, `Goal`,
/// `Enemy`). Other components spawn no simulation behaviour —
/// they still enter [`document_world_fingerprint`], so an
/// unexpected component can never share a fingerprint silently.
pub fn build_document_app(doc: &SceneDocument) -> Result<App, PlaytestError> {
    let value = serde_json::to_value(doc).map_err(|e| {
        PlaytestError::invalid_input(format!("scene document does not serialize: {e}"))
    })?;
    let asset = examples_bevy_harness::scene_asset_from_editor_scene_json(
        &value,
        &format!("scenes/{}", doc.scene_id),
    );
    let mut app = App::new();
    add_manual_update_stack(&mut app, reference_tick_dt(), true);
    app.update(); // warm-up on the empty world (HeadlessRunner order)
    examples_bevy_harness::loader::spawn_scene_asset(app.world_mut(), &asset);
    reset_match_state(app.world_mut());
    Ok(app)
}

/// Record `inputs` against `doc`'s world (TASK-267): the
/// recorder half of the document contract, built through the
/// same [`build_document_app`] construction playback uses and
/// stamped with [`document_world_fingerprint`]. Shots queued
/// between ticks stay available to Rust callers through
/// `ReplayRecorder` over [`build_document_app`] directly; this
/// helper covers the input-only recording every document-backed
/// surface needs.
pub fn record_document_replay(
    doc: &SceneDocument,
    inputs: &[TickInput],
) -> Result<Replay, PlaytestError> {
    let mut app = build_document_app(doc)?;
    let mut recorder = ReplayRecorder::new(document_world_fingerprint(doc), reference_tick_dt());
    for input in inputs {
        recorder.record_tick(&mut app, *input);
    }
    recorder.finish_with_app(&app).map_err(PlaytestError::from)
}

/// Play a replay back over the world built from `doc` and
/// inspect the outcome. The replay's header fingerprint must
/// equal [`document_world_fingerprint`] of `doc`; otherwise the
/// typed `world_mismatch` error returns before any tick runs —
/// a foreign replay never produces a verified outcome here.
pub fn verify_replay_document(
    replay: &Replay,
    doc: &SceneDocument,
    window_radius: u64,
) -> Result<InspectionOutcome, PlaytestError> {
    let mut app = build_document_app(doc)?;
    let fingerprint = document_world_fingerprint(doc);
    inspect_replay_with_window(&mut app, replay, &fingerprint, window_radius)
        .map_err(PlaytestError::from)
}

/// [`verify_replay_document`] over replay JSON text, rendered
/// as the same success envelope [`verify_replay_text`] produces
/// (outcome/verdict/report/render window + determinism
/// declaration), with `world` naming the document verified
/// against.
pub fn verify_replay_document_text(
    text: &str,
    doc: &SceneDocument,
    window_radius: u64,
) -> Result<Value, PlaytestError> {
    let replay = parse_replay_text(text)?;
    let outcome = verify_replay_document(&replay, doc, window_radius)?;
    Ok(outcome_envelope(
        &outcome,
        &replay,
        window_radius,
        document_world(doc),
    ))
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
        "reason": "recorded-side inspection only; run verify for playback \
                   (against the reference Lab world, or the document world \
                   with --document / a `document` argument)"
    });
    Ok(envelope)
}

/// Recorded-side inspection *plus* document playback (TASK-267):
/// the [`inspect_replay_text`] envelope, with `world` naming the
/// document and `playback` carrying the real outcome of playing
/// the recording back over [`build_document_app`]'s world —
/// `verified` (ticks + final digest) or `diverged` (first
/// divergent tick + detail). A replay whose fingerprint is not
/// this document's returns the typed `world_mismatch` error
/// instead of an envelope: inspection never reports a foreign
/// recording as checked.
pub fn inspect_replay_document_text(
    text: &str,
    doc: &SceneDocument,
    center: Option<u64>,
    radius: u64,
) -> Result<Value, PlaytestError> {
    let replay = parse_replay_text(text)?;
    let fingerprint = document_world_fingerprint(doc);
    let mut app = build_document_app(doc)?;
    let outcome = inspect_replay_with_window(&mut app, &replay, &fingerprint, radius)
        .map_err(PlaytestError::from)?;
    let mut envelope = inspect_replay_text(text, center, radius)?;
    envelope["world"] = document_world(doc);
    envelope["playback"] = match &outcome {
        InspectionOutcome::Verified(verdict) => json!({
            "status": "verified",
            "fingerprint": fingerprint,
            "ticks_verified": verdict.ticks_verified,
            "final_digest": verdict.final_digest,
        }),
        InspectionOutcome::Diverged(report) => json!({
            "status": "diverged",
            "fingerprint": fingerprint,
            "first_divergent_tick": report.tick,
            "detail": report.detail,
            "first_difference": serde_json::to_value(&report.first_difference)
                .expect("first difference always serializes"),
        }),
    };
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
