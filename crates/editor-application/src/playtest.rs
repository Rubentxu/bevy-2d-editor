//! Playtest service (TASK-254, TASK-267): record/verify/inspect
//! the shared gameplay replay core over native surfaces.
//!
//! One core, every surface: playback runs through
//! `gameplay_runtime::inspect_replay_with_window` over a freshly
//! built world — [`build_reference_lab_app`] by default, or a
//! document world built by the [`DocumentPlayback`] port the
//! caller supplies (TASK-283: the Bevy adapter implements it;
//! this crate names no `App`) — the same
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
//! Causal diagnosis (TASK-268, successor of the TASK-254
//! copilot): a divergence is reported in three explicit layers
//! via [`diagnose_divergence`] — (1) *observation*: the first
//! divergent tick, field and expected/actual values, with the
//! entity resolved to its document `StableId` (never by name
//! alone: duplicate names resolve by an explicit id or by the
//! single authored value bit-matching the playback value, or
//! stay unresolved and named); (2) *hypotheses*: document
//! translation drift, recorded-input difference, motion timing
//! (player speed / patrol speed+range), Lab event sequence and
//! world-construction differences, each ranked supported /
//! compatible / contradicted against the evidence the runtime
//! actually carries — a position divergence is a symptom, never
//! by itself proof of an authoring drift; (3) *correction*: a
//! staged TASK-248 [`PendingChangeSet`] is proposed only when
//! the document-drift hypothesis is supported (divergence at
//! tick 0 whose playback value the document's authored value
//! explains bit-exactly); otherwise the proposal is refused
//! typed, with the reason. Nothing is ever applied here —
//! applying stays the explicit, authorized `change-set-apply`
//! lane. [`correction_for`] remains as the TASK-254-shaped
//! wrapper (proposed change set or `None`).
//!
//! Determinism: every payload this service emits carries the
//! digest algorithm id and the declared
//! [`REPLAY_DETERMINISM_LIMITS`] verbatim, so no surface can
//! over-promise cross-platform bit-exactness.

use editor_model::SceneDocument;
use editor_model::command::Command;
use editor_model::document::Entity;
use editor_model::error_code::ErrorCode;
use editor_model::ids::StableId;
use editor_model::pending_change_set::PendingChangeSet;
use editor_model::semantic_selection::{ObservedRevision, document_revision};
// TASK-392: interpretation (parse/validate/inspect/diagnose over
// recorded payloads, document fingerprints, envelopes, the
// `DocumentPlayback` port) is always compiled and needs no Bevy;
// reference-Lab playback *execution* (building a Bevy `App` and
// running the shared systems over it) sits behind
// `playtest-execution` (`gameplay-runtime/bevy2d`). Document-
// backed verification stays port-based in both profiles: the
// adapter supplies execution, this crate supplies interpretation.
use gameplay_runtime::{
    DEFAULT_DIVERGENCE_WINDOW_RADIUS, DivergenceReport, FirstDifference, InspectionOutcome,
    POSITION_TOLERANCE, REPLAY_DETERMINISM_LIMITS, REPLAY_DIGEST_ALGO, Replay, ReplayError,
    TickInput, is_enemy_entity_name, render_window,
};
#[cfg(feature = "playtest-execution")]
use gameplay_runtime::{
    REFERENCE_LAB_FINGERPRINT, build_reference_lab_app, inspect_replay_with_window,
};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

/// Failure of one playtest operation: stable machine-readable
/// `code` + human `message`, the shared error object every
/// surface wraps in its own envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaytestError {
    /// Stable machine-readable code (`invalid_format`,
    /// `world_mismatch`, `revision_conflict`, …).
    pub code: ErrorCode,
    /// Human-readable message (the core error's own text).
    pub message: String,
}

impl PlaytestError {
    /// Build from a stable code and message.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// Malformed caller input (bad JSON, bad arguments).
    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidInput, message)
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
            ReplayError::UnsupportedVersion { .. } => ErrorCode::UnsupportedVersion,
            ReplayError::WorldMismatch { .. } => ErrorCode::WorldMismatch,
            ReplayError::Divergence { .. } => ErrorCode::Divergence,
            ReplayError::Truncated { .. } => ErrorCode::Truncated,
            ReplayError::InvalidFormat(_) => ErrorCode::InvalidFormat,
            ReplayError::UnrecordedShots { .. } => ErrorCode::UnrecordedShots,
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
#[cfg(feature = "playtest-execution")]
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
    envelope["coordinate_tolerance"] = coordinate_tolerance_declaration();
    envelope["verification_layers"] = verification_layers(replay, Some(outcome), None);
    match outcome {
        InspectionOutcome::Verified(verdict) => {
            envelope["outcome"] = json!("verified");
            envelope["verdict"] = serde_json::to_value(verdict).expect("verdict always serializes");
            envelope["ticks_verified"] = json!(verdict.ticks_verified);
            envelope["final_digest"] = json!(verdict.final_digest);
            envelope["contrast"] = Value::Null;
            let last = replay.ticks.len().saturating_sub(1) as u64;
            envelope["temporal_window"] = json!(
                render_window(replay, last, window_radius)
                    .ticks
                    .iter()
                    .map(|tick| json!({
                        "tick": tick.tick,
                        "status": "verified",
                        "expected_digest": tick.expected_digest,
                    }))
                    .collect::<Vec<_>>()
            );
        }
        InspectionOutcome::Diverged(report) => {
            envelope["outcome"] = json!("diverged");
            envelope["report"] = serde_json::to_value(report).expect("report always serializes");
            envelope["first_divergent_tick"] = json!(report.tick);
            envelope["contrast"] = simulation_contrast(report);
            envelope["temporal_window"] =
                serde_json::to_value(&report.window).expect("window always serializes");
            envelope["render_window"] =
                serde_json::to_value(render_window(replay, report.tick, window_radius))
                    .expect("render window always serializes");
        }
    }
    envelope
}

/// Coordinate/event comparison contract (TASK-634, AC3),
/// carried by every contrast envelope: coordinates compare
/// under [`POSITION_TOLERANCE`] for run-equivalence checks,
/// Lab events and the match result always compare exactly,
/// and cross-platform playback is never required to
/// reproduce the recording digest bit-for-bit.
fn coordinate_tolerance_declaration() -> Value {
    json!({
        "position_tolerance": POSITION_TOLERANCE,
        "scope": "SceneSnapshot::compare coordinate axes (world units per axis)",
        "events": "exact",
        "result": "exact",
        "cross_platform_binary_equality": false,
        "digest": "bit-exact only on the recording platform and binary (see determinism_limits)",
    })
}

/// The three verification layers, kept explicitly separate
/// (TASK-634): `package` (header fingerprint/versions — no
/// tick runs), `simulation` (tick-by-tick playback over the
/// shared core) and `interactive` (a live play session —
/// a replay contrast never opens one and transfers none).
fn verification_layers(
    replay: &Replay,
    outcome: Option<&InspectionOutcome>,
    package_failure: Option<Value>,
) -> Value {
    let package = match package_failure {
        Some(failure) => failure,
        None => json!({
            "status": "passed",
            "world_fingerprint": replay.header.world_fingerprint,
            "simulation_rules_version": replay.header.simulation_rules_version,
            "runtime_version": replay.header.runtime_version,
            "format_version": replay.header.format_version,
            "digest_algo": replay.header.digest_algo,
        }),
    };
    let simulation = match outcome {
        Some(InspectionOutcome::Verified(verdict)) => json!({
            "status": "verified",
            "ticks_verified": verdict.ticks_verified,
            "final_digest": verdict.final_digest,
        }),
        Some(InspectionOutcome::Diverged(report)) => json!({
            "status": "diverged",
            "first_divergent_tick": report.tick,
            "ticks_verified_before": report.ticks_verified_before,
        }),
        None => json!({
            "status": "not_run",
            "reason": "package contrast failed before any tick ran",
        }),
    };
    json!({
        "package": package,
        "simulation": simulation,
        "interactive": {
            "status": "not_run",
            "reason": "a replay contrast opens only the bounded temporal \
                       window around the first divergent tick; no live \
                       interactive session is opened or transferred",
        },
    })
}

/// Unified simulation contrast (TASK-634): layer, kind, first
/// divergent tick, entity, field and expected-vs-actual values
/// — the exact object the Game Inspector renders, so GUI and
/// Rust API explain a divergence identically. Names the
/// observed field only; causal hypotheses stay the diagnosis
/// layer's job (TASK-268).
fn simulation_contrast(report: &DivergenceReport) -> Value {
    let (expected, actual) = match &report.first_difference {
        FirstDifference::EntityAxis {
            expected, actual, ..
        } => (json!(expected), json!(actual)),
        FirstDifference::EnemyDirection {
            expected, actual, ..
        } => (json!(expected), json!(actual)),
        FirstDifference::EntityMissingInPlayback { .. } => (json!(true), json!(false)),
        FirstDifference::EntityExtraInPlayback { .. } => (json!(false), json!(true)),
        FirstDifference::LabEvents {
            expected_count,
            actual_count,
        } => (json!(expected_count), json!(actual_count)),
        FirstDifference::StateSummary => (
            json!(report.expected_tick.state_summary),
            json!(report.actual_summary),
        ),
        FirstDifference::EncodingDrift => {
            (json!(report.expected_digest), json!(report.actual_digest))
        }
    };
    json!({
        "layer": "simulation",
        "kind": report.contrast_kind(),
        "tick": report.tick,
        "entity_name": report.entity_name(),
        "field": report.field_label(),
        "expected": expected,
        "actual": actual,
        "detail": report.detail,
    })
}

/// Package contrast for a replay that playback refused before
/// any tick (TASK-634): header incompatibility first (unknown
/// or contradicted simulation-rules revision, unsupported
/// format/runtime/digest), else the world-fingerprint gate.
/// Tick is 0 by construction — the failure precedes the run.
fn package_contrast_value(replay: &Replay, actual_fingerprint: &str) -> Option<Value> {
    if let Some(incompatibility) = replay.header.package_incompatibility() {
        let kind = match incompatibility.field {
            "header.world_fingerprint" => "world_fingerprint",
            "header.simulation_rules_version" | "header.tick_dt_nanos" => "simulation_rules",
            "header.format_version" | "header.runtime_version" | "header.digest_algo" => {
                "package_version"
            }
            _ => "invalid_header",
        };
        return Some(json!({
            "layer": "package",
            "kind": kind,
            "tick": 0,
            "entity_name": null,
            "field": incompatibility.field,
            "expected": incompatibility.expected,
            "actual": incompatibility.actual,
        }));
    }
    if replay.header.world_fingerprint != actual_fingerprint {
        return Some(json!({
            "layer": "package",
            "kind": "world_fingerprint",
            "tick": 0,
            "entity_name": null,
            "field": "header.world_fingerprint",
            "expected": replay.header.world_fingerprint,
            "actual": actual_fingerprint,
        }));
    }
    None
}

/// Envelope for a package-layer incompatibility: same shape
/// as a simulation divergence (contrast + bounded temporal
/// window + separated layers), with every window tick
/// `not_reached` — playback never ran. The window carries at
/// most `2 * radius + 1` recorded ticks; the whole session
/// is never transferred by default.
fn package_incompatible_envelope(
    replay: &Replay,
    window_radius: u64,
    world: Value,
    contrast: Value,
) -> Value {
    let mut envelope = determinism_declaration();
    envelope["ok"] = json!(true);
    envelope["outcome"] = json!("incompatible");
    envelope["world"] = world;
    envelope["coordinate_tolerance"] = coordinate_tolerance_declaration();
    let package_layer = json!({
        "status": "failed",
        "field": contrast["field"],
        "expected": contrast["expected"],
        "actual": contrast["actual"],
    });
    envelope["verification_layers"] = verification_layers(replay, None, Some(package_layer));
    envelope["contrast"] = contrast;
    envelope["first_divergent_tick"] = json!(0);
    envelope["temporal_window"] = json!(
        replay
            .ticks
            .iter()
            .filter(|tick| tick.tick <= window_radius)
            .map(|tick| json!({
                "tick": tick.tick,
                "status": "not_reached",
                "expected_digest": tick.digest,
                "snapshot": serde_json::to_value(&tick.snapshot)
                    .expect("snapshot always serializes"),
            }))
            .collect::<Vec<_>>()
    );
    envelope["render_window"] = serde_json::to_value(render_window(replay, 0, window_radius))
        .expect("render window always serializes");
    envelope
}

/// The `world` object of the reference-Lab envelopes.
#[cfg(feature = "playtest-execution")]
fn reference_lab_world() -> Value {
    json!({
        "kind": "reference_lab",
        "fingerprint": REFERENCE_LAB_FINGERPRINT,
    })
}

/// [`verify_replay`] over replay JSON text, rendered as the
/// shared success envelope: outcome, verdict or divergence
/// report, plus the determinism declaration.
#[cfg(feature = "playtest-execution")]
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

/// Contrast a replay against the reference Lab (TASK-634):
/// the [`verify_replay_text`] envelope, except that a
/// package-layer incompatibility (unknown/contradicted
/// simulation-rules revision, unsupported version, foreign
/// world fingerprint) returns the same envelope shape with
/// `outcome: "incompatible"`, a package `contrast` at tick 0
/// and a bounded `temporal_window` of `not_reached` ticks —
/// instead of a bare typed error with no tick, entity or
/// field. Malformed JSON and non-package failures keep the
/// typed errors of [`verify_replay_text`]. This is the
/// envelope the GUI Game Inspector opens; it transfers only
/// the bounded window, never the whole session by default.
#[cfg(feature = "playtest-execution")]
pub fn contrast_replay_text(text: &str, window_radius: u64) -> Result<Value, PlaytestError> {
    let replay = parse_replay_text(text)?;
    match verify_replay(&replay, window_radius) {
        Ok(outcome) => Ok(outcome_envelope(
            &outcome,
            &replay,
            window_radius,
            reference_lab_world(),
        )),
        Err(error) => match package_contrast_value(&replay, REFERENCE_LAB_FINGERPRINT) {
            Some(contrast) => Ok(package_incompatible_envelope(
                &replay,
                window_radius,
                reference_lab_world(),
                contrast,
            )),
            None => Err(error),
        },
    }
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

/// Port for document-backed playback worlds (TASK-283): the
/// caller (a binary or the Bevy adapter) supplies the
/// implementation that builds the playback `App` for a user
/// scene document and runs the shared replay core over it.
/// This crate defines the port and the data it transports
/// ([`Replay`], [`InspectionOutcome`], [`TickInput`]); it never
/// names the `App` itself. The production implementation lives
/// in the Bevy adapter (`editor-bevy`): the manual update stack
/// under the shared systems bundle, warm-up on the empty world,
/// the harness loader spawn (`spawn_scene_asset` over the flat
/// editor-scene conversion — the exact construction
/// `HeadlessRunner` and `play-scene` run a user project with),
/// then the match-state reset. No second simulator: recording
/// and verification both run that construction through the one
/// `gameplay-runtime` core.
///
/// Supported document subset (declared, loader-defined):
/// `editor.Name`, `editor.Transform2D`, `editor.Sprite2D`,
/// `editor.Visible`, `game.PlayerController`, `game.EnemyPatrol`
/// plus the name-implied markers (`Pickup`, `Hazard*`, `Goal`,
/// `Enemy`). Other components spawn no simulation behaviour —
/// they still enter [`document_world_fingerprint`], so an
/// unexpected component can never share a fingerprint silently.
pub trait DocumentPlayback {
    /// Record `inputs` against `doc`'s world, stamped with
    /// [`document_world_fingerprint`].
    fn record_document(
        &self,
        doc: &SceneDocument,
        inputs: &[TickInput],
    ) -> Result<Replay, PlaytestError>;

    /// Play `replay` back over the world built from `doc` and
    /// inspect the outcome against the document fingerprint
    /// (the one playback operation behind both the verify and
    /// the inspect document surfaces).
    fn inspect_document(
        &self,
        replay: &Replay,
        doc: &SceneDocument,
        window_radius: u64,
    ) -> Result<InspectionOutcome, PlaytestError>;
}

/// Record `inputs` against `doc`'s world (TASK-267): the
/// recorder half of the document contract, built through the
/// supplied [`DocumentPlayback`] port and stamped with
/// [`document_world_fingerprint`]. This helper covers the
/// input-only recording every document-backed surface needs.
pub fn record_document_replay(
    doc: &SceneDocument,
    inputs: &[TickInput],
    playback: &dyn DocumentPlayback,
) -> Result<Replay, PlaytestError> {
    playback.record_document(doc, inputs)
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
    playback: &dyn DocumentPlayback,
) -> Result<InspectionOutcome, PlaytestError> {
    playback.inspect_document(replay, doc, window_radius)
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
    playback: &dyn DocumentPlayback,
) -> Result<Value, PlaytestError> {
    let replay = parse_replay_text(text)?;
    let outcome = verify_replay_document(&replay, doc, window_radius, playback)?;
    Ok(outcome_envelope(
        &outcome,
        &replay,
        window_radius,
        document_world(doc),
    ))
}

/// [`contrast_replay_text`] over a document world (TASK-634):
/// same envelope and package-failure shape, with `world`
/// naming the document and the fingerprint gate derived
/// from it. Non-package failures keep their typed errors.
pub fn contrast_replay_document_text(
    text: &str,
    doc: &SceneDocument,
    window_radius: u64,
    playback: &dyn DocumentPlayback,
) -> Result<Value, PlaytestError> {
    let replay = parse_replay_text(text)?;
    let fingerprint = document_world_fingerprint(doc);
    match verify_replay_document(&replay, doc, window_radius, playback) {
        Ok(outcome) => Ok(outcome_envelope(
            &outcome,
            &replay,
            window_radius,
            document_world(doc),
        )),
        Err(error) => match package_contrast_value(&replay, &fingerprint) {
            Some(contrast) => Ok(package_incompatible_envelope(
                &replay,
                window_radius,
                document_world(doc),
                contrast,
            )),
            None => Err(error),
        },
    }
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
/// the recording back over the document world built by the
/// supplied [`DocumentPlayback`] port —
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
    playback: &dyn DocumentPlayback,
) -> Result<Value, PlaytestError> {
    let replay = parse_replay_text(text)?;
    let fingerprint = document_world_fingerprint(doc);
    let outcome = playback.inspect_document(&replay, doc, radius)?;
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

// ─────────────────────────────────────────────────────────────────────────
// Causal diagnosis (TASK-268): observation → hypotheses → correction
// ─────────────────────────────────────────────────────────────────────────

/// Layer 1 — what playback observed: the first divergence, with
/// the entity resolved to its document [`StableId`] whenever the
/// document allows it. The runtime snapshot keys entities by
/// name (duplicates collapse there), so `entity_id` is resolved
/// here against the document: a unique name, an explicit
/// caller-supplied id, or — for a translation axis — the single
/// candidate whose authored value bit-matches the observed
/// playback value. `None` means unresolved (ambiguous or
/// absent); layer 3 then refuses typed, naming the candidates.
/// `expected`/`actual` are the recorded vs playback values of
/// the divergent field (numbers for axes, directions and event
/// counts; booleans for entity presence).
#[derive(Debug, Clone, PartialEq)]
pub struct DivergenceObservation {
    /// 0-based tick of the first divergence.
    pub tick: u64,
    /// Ticks verified cleanly before `tick`.
    pub ticks_verified_before: u64,
    /// Runtime detail string for the divergence (verbatim).
    pub detail: String,
    /// `entity_axis`, `enemy_direction`,
    /// `entity_missing_in_playback`, `entity_extra_in_playback`,
    /// `lab_events`, `state_summary` or `encoding_drift`.
    pub difference_kind: &'static str,
    /// Entity name as recorded in the runtime snapshot, if the
    /// divergence names an entity. Display only — never identity.
    pub entity_name: Option<String>,
    /// Document `StableId` the observation resolved to, if any.
    pub entity_id: Option<StableId>,
    /// Divergent translation axis (0=x, 1=y, 2=z), if applicable.
    pub axis: Option<usize>,
    /// Recorded (expected) value of the divergent field.
    pub expected: Value,
    /// Playback (actual) value of the divergent field.
    pub actual: Value,
}

/// Layer 2 kinds: only mechanisms the registered runtime systems
/// can actually distinguish from a divergence report plus the
/// document. There is deliberately no collision-pushback
/// hypothesis: no contact-resolution system is registered (the
/// pickup collision system only despawns, which surfaces as a
/// presence difference), so the runtime cannot distinguish it
/// and this diagnosis does not invent it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HypothesisKind {
    /// The document's authored translation for the entity
    /// differs from the recording's world (authoring drift).
    DocumentTranslationDrift,
    /// The recorded inputs differ from the inputs that produced
    /// the recorded snapshots (only `PlayerController` entities
    /// are input-driven).
    RecordedInputDifference,
    /// Motion integration differs: player speed, patrol
    /// speed/range/origin, or jump timing.
    MotionTimingDifference,
    /// The Lab event sequence fired on the divergent tick
    /// differs.
    LabEventSequenceDifference,
    /// The two worlds were constructed with different entity
    /// sets or behaviours.
    WorldConstructionDifference,
    /// Digests differ while every compared payload field is
    /// equal (encoding/digest drift).
    EncodingDrift,
}

impl HypothesisKind {
    /// Stable snake_case code for surfaces.
    pub fn code(&self) -> &'static str {
        match self {
            Self::DocumentTranslationDrift => "document_translation_drift",
            Self::RecordedInputDifference => "recorded_input_difference",
            Self::MotionTimingDifference => "motion_timing_difference",
            Self::LabEventSequenceDifference => "lab_event_sequence_difference",
            Self::WorldConstructionDifference => "world_construction_difference",
            Self::EncodingDrift => "encoding_drift",
        }
    }
}

/// How the available evidence treats a hypothesis. Only
/// `Supported` may ground a correction proposal; `Compatible`
/// names a cause the evidence does not exclude (never asserted
/// as the cause); `Contradicted` names one the evidence rules
/// out, kept so the ordering is auditable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HypothesisSupport {
    /// The evidence positively supports this hypothesis.
    Supported,
    /// The evidence is consistent with this hypothesis.
    Compatible,
    /// The evidence rules this hypothesis out.
    Contradicted,
}

impl HypothesisSupport {
    /// Stable snake_case code for surfaces.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Supported => "supported",
            Self::Compatible => "compatible",
            Self::Contradicted => "contradicted",
        }
    }

    fn rank(&self) -> u8 {
        match self {
            Self::Supported => 0,
            Self::Compatible => 1,
            Self::Contradicted => 2,
        }
    }
}

/// One ranked causal hypothesis with its evidence, in plain
/// terms a reviewer can falsify from the report and document.
#[derive(Debug, Clone, PartialEq)]
pub struct CausalHypothesis {
    /// Which distinguishable mechanism this hypothesis names.
    pub kind: HypothesisKind,
    /// Supported / compatible / contradicted by the evidence.
    pub support: HypothesisSupport,
    /// The concrete evidence (ticks, values, components) behind
    /// the support level. Never states an unproven cause as fact.
    pub evidence: String,
}

/// Why a correction proposal was refused: a stable kind plus a
/// human reason naming the concrete values involved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CorrectionRefusalKind {
    /// The first difference is not a document translation axis.
    NotDocumentTranslationAxis,
    /// No document entity carries the observed name.
    EntityNotInDocument,
    /// Several document entities carry the observed name and
    /// neither an explicit id nor the authored values resolve
    /// which one diverged.
    AmbiguousEntityName,
    /// The caller-supplied StableId is not in the document.
    StableIdNotFound,
    /// The caller-supplied StableId names a different entity
    /// than the observation.
    StableIdNameMismatch,
    /// The resolved entity has no authored numeric translation
    /// on the divergent axis to align.
    MissingTransformComponent,
    /// Document translation drift is not sufficiently supported
    /// by the evidence (e.g. divergence after a verified prefix,
    /// or the authored value does not explain the playback one).
    InsufficientEvidence,
}

impl CorrectionRefusalKind {
    /// Stable snake_case code for surfaces.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotDocumentTranslationAxis => "not_document_translation_axis",
            Self::EntityNotInDocument => "entity_not_in_document",
            Self::AmbiguousEntityName => "ambiguous_entity_name",
            Self::StableIdNotFound => "stable_id_not_found",
            Self::StableIdNameMismatch => "stable_id_name_mismatch",
            Self::MissingTransformComponent => "missing_transform_component",
            Self::InsufficientEvidence => "insufficient_evidence",
        }
    }
}

/// Typed refusal of a correction proposal (layer 3 negative).
#[derive(Debug, Clone, PartialEq)]
pub struct CorrectionRefusal {
    /// Stable refusal kind.
    pub kind: CorrectionRefusalKind,
    /// Human-readable reason naming the concrete evidence.
    pub reason: String,
    /// Observed entity name, if the divergence named one.
    pub entity_name: Option<String>,
    /// Candidate StableIds when identity itself is the problem
    /// (duplicate names); empty otherwise.
    pub candidate_ids: Vec<StableId>,
}

impl CorrectionRefusal {
    /// Stable snake_case code for surfaces.
    pub fn code(&self) -> &'static str {
        self.kind.code()
    }
}

/// Layer 3 outcome: a staged proposal, or a typed refusal.
/// A proposal is a TASK-248 [`PendingChangeSet`] only — this
/// service never applies it.
#[derive(Debug, Clone)]
pub enum CorrectionOutcome {
    /// Document drift is sufficiently supported; the change set
    /// targets the resolved `StableId` and is staged, unapplied.
    Proposed(PendingChangeSet),
    /// No proposal: the evidence does not support one.
    Refused(CorrectionRefusal),
}

impl CorrectionOutcome {
    /// The proposed change set, if any.
    pub fn change_set(&self) -> Option<&PendingChangeSet> {
        match self {
            Self::Proposed(cs) => Some(cs),
            Self::Refused(_) => None,
        }
    }

    /// The typed refusal, if any.
    pub fn refusal(&self) -> Option<&CorrectionRefusal> {
        match self {
            Self::Proposed(_) => None,
            Self::Refused(r) => Some(r),
        }
    }

    /// Whether a correction was proposed.
    pub fn is_proposed(&self) -> bool {
        matches!(self, Self::Proposed(_))
    }
}

/// The full three-layer causal diagnosis of one divergence:
/// observation, hypotheses ordered by compatibility, and the
/// correction outcome. Render with [`CausalDiagnosis::to_value`]
/// (the shape every CLI/SDK/MCP surface embeds as `diagnosis`).
#[derive(Debug, Clone)]
pub struct CausalDiagnosis {
    /// Layer 1: the first divergence, entity by `StableId`.
    pub observation: DivergenceObservation,
    /// Layer 2: hypotheses, most compatible first.
    pub hypotheses: Vec<CausalHypothesis>,
    /// Layer 3: staged proposal or typed refusal.
    pub correction: CorrectionOutcome,
}

impl CausalDiagnosis {
    /// The proposed change set, if the correction was proposed.
    pub fn proposed_change_set(&self) -> Option<&PendingChangeSet> {
        self.correction.change_set()
    }

    /// The diagnosis as the shared surface JSON object:
    /// `observation` / `hypotheses` / `correction`.
    pub fn to_value(&self) -> Value {
        let obs = &self.observation;
        let correction = match &self.correction {
            CorrectionOutcome::Proposed(cs) => json!({
                "status": "proposed",
                "entity_id": obs.entity_id.as_ref().map(|id| id.as_str()),
                "change_set": serde_json::to_value(cs).expect("change set always serializes"),
            }),
            CorrectionOutcome::Refused(r) => json!({
                "status": "refused",
                "code": r.code(),
                "reason": r.reason,
                "entity_name": r.entity_name,
                "candidate_entity_ids":
                    r.candidate_ids.iter().map(|id| id.as_str()).collect::<Vec<_>>(),
            }),
        };
        json!({
            "observation": {
                "tick": obs.tick,
                "ticks_verified_before": obs.ticks_verified_before,
                "detail": obs.detail,
                "difference_kind": obs.difference_kind,
                "entity_name": obs.entity_name,
                "entity_id": obs.entity_id.as_ref().map(|id| id.as_str()),
                "axis": obs.axis,
                "expected": obs.expected,
                "actual": obs.actual,
            },
            "hypotheses": self.hypotheses.iter().map(|h| json!({
                "kind": h.kind.code(),
                "support": h.support.code(),
                "evidence": h.evidence,
            })).collect::<Vec<_>>(),
            "correction": correction,
        })
    }
}

fn axis_letter(axis: usize) -> Option<&'static str> {
    match axis {
        0 => Some("x"),
        1 => Some("y"),
        2 => Some("z"),
        _ => None,
    }
}

/// The authored `translation.<axis>` of an entity's
/// `editor.Transform2D`, cast exactly as the harness loader
/// casts it (`f64 as f32`), so bit comparison against a
/// playback value is meaningful. `None` when the component, the
/// field or a numeric value is absent.
fn authored_axis_value(entity: &Entity, axis: usize) -> Option<f32> {
    let letter = axis_letter(axis)?;
    let component = entity
        .components
        .iter()
        .find(|c| c.type_id == "editor.Transform2D")?;
    component
        .values
        .get("translation")?
        .get(letter)?
        .as_f64()
        .map(|v| v as f32)
}

fn has_component(entity: &Entity, type_id: &str) -> bool {
    entity.components.iter().any(|c| c.type_id == type_id)
}

/// Motion-system membership as a document-built world would
/// spawn it: an authored `game.PlayerController` /
/// `game.EnemyPatrol`, or the name-implied enemy patrol marker
/// (the loader's `Enemy` rule) — never name-based identity.
fn is_player_driven(entity: &Entity) -> bool {
    has_component(entity, "game.PlayerController")
}

fn is_patrol_driven(entity: &Entity) -> bool {
    has_component(entity, "game.EnemyPatrol") || is_enemy_entity_name(&entity.name)
}

fn sanitize_id_part(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// How the observed name resolved against the document.
enum Resolution<'a> {
    /// Exactly one entity: by unique name, explicit id, or the
    /// single authored value bit-matching the playback axis.
    Resolved(&'a Entity),
    /// No document entity carries the observed name.
    NotInDocument,
    /// Duplicate names remain unresolved; ids listed.
    Ambiguous(Vec<StableId>),
    /// The caller-supplied id is absent from the document.
    HintNotFound(StableId),
    /// The caller-supplied id names a different entity.
    HintMismatch {
        /// The id the caller supplied.
        supplied: StableId,
        /// Name of the entity that id actually denotes.
        actual_name: String,
    },
}

fn resolve_entity<'a>(
    doc: &'a SceneDocument,
    entity_name: Option<&str>,
    hint: Option<&StableId>,
    axis_actual: Option<f32>,
    axis: usize,
) -> Resolution<'a> {
    if let Some(id) = hint {
        return match doc.entities.iter().find(|e| &e.id == id) {
            None => Resolution::HintNotFound(id.clone()),
            Some(entity) => match entity_name {
                Some(name) if entity.name == name => Resolution::Resolved(entity),
                _ => Resolution::HintMismatch {
                    supplied: id.clone(),
                    actual_name: entity.name.clone(),
                },
            },
        };
    }
    let Some(name) = entity_name else {
        return Resolution::NotInDocument;
    };
    let candidates: Vec<&Entity> = doc.entities.iter().filter(|e| e.name == name).collect();
    match candidates.len() {
        0 => Resolution::NotInDocument,
        1 => Resolution::Resolved(candidates[0]),
        _ => {
            // Duplicates: the runtime snapshot collapsed them by
            // name, so identity can only come from the evidence —
            // the one candidate whose authored axis bit-matches
            // the observed playback value, when exactly one does.
            let matches: Vec<&Entity> = match axis_actual {
                Some(actual) => candidates
                    .iter()
                    .copied()
                    .filter(|e| {
                        authored_axis_value(e, axis)
                            .is_some_and(|v| v.to_bits() == actual.to_bits())
                    })
                    .collect(),
                None => Vec::new(),
            };
            if matches.len() == 1 {
                Resolution::Resolved(matches[0])
            } else {
                Resolution::Ambiguous(candidates.iter().map(|e| e.id.clone()).collect())
            }
        }
    }
}

fn hypothesis(
    kind: HypothesisKind,
    support: HypothesisSupport,
    evidence: impl Into<String>,
) -> CausalHypothesis {
    CausalHypothesis {
        kind,
        support,
        evidence: evidence.into(),
    }
}

/// Whether the evidence supports document translation drift
/// strongly enough to ground a correction proposal: divergence
/// at tick 0 (no verified prefix), the single relevant entity's
/// authored axis bit-equals the playback value, and the
/// recording differs. Anything weaker stays a hypothesis.
fn drift_is_supported(report: &DivergenceReport, relevant: &[&Entity]) -> bool {
    let FirstDifference::EntityAxis {
        axis,
        expected,
        actual,
        ..
    } = &report.first_difference
    else {
        return false;
    };
    report.tick == 0
        && relevant.len() == 1
        && expected.to_bits() != actual.to_bits()
        && authored_axis_value(relevant[0], *axis).is_some_and(|v| v.to_bits() == actual.to_bits())
}

fn authored_summary(relevant: &[&Entity], axis: usize) -> String {
    let letter = axis_letter(axis).unwrap_or("?");
    if relevant.is_empty() {
        return "no document entity carries the name".to_string();
    }
    relevant
        .iter()
        .map(|e| match authored_axis_value(e, axis) {
            Some(v) => format!("{} authored translation.{letter}={v}", e.id),
            None => format!("{} authored translation.{letter}=<none>", e.id),
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Layer 2: hypotheses for one divergence, ordered supported →
/// compatible → contradicted (stable within a rank, in the
/// evidence-driven insertion order). `relevant` is the resolved
/// entity alone, or every name candidate when unresolved.
fn build_hypotheses(report: &DivergenceReport, relevant: &[&Entity]) -> Vec<CausalHypothesis> {
    use HypothesisKind as K;
    use HypothesisSupport as S;
    let tick = report.tick;
    let player_any = relevant.iter().any(|e| is_player_driven(e));
    let patrol_any = relevant.iter().any(|e| is_patrol_driven(e));
    let mut out: Vec<CausalHypothesis> = Vec::new();
    match &report.first_difference {
        FirstDifference::EntityAxis {
            name,
            axis,
            expected,
            actual,
        } => {
            let letter = axis_letter(*axis).unwrap_or("?");
            let authored = authored_summary(relevant, *axis);
            let matches_actual = relevant.iter().any(|e| {
                authored_axis_value(e, *axis).is_some_and(|v| v.to_bits() == actual.to_bits())
            });
            let matches_expected = relevant.iter().any(|e| {
                authored_axis_value(e, *axis).is_some_and(|v| v.to_bits() == expected.to_bits())
            });
            let supported = drift_is_supported(report, relevant);
            let drift = if supported {
                hypothesis(
                    K::DocumentTranslationDrift,
                    S::Supported,
                    format!(
                        "divergence at tick 0 with no verified prefix; {authored} equals the playback value {actual} bit-exactly and differs from the recording {expected} — the document as authored explains the observed playback position"
                    ),
                )
            } else if relevant.is_empty() {
                hypothesis(
                    K::DocumentTranslationDrift,
                    S::Contradicted,
                    format!(
                        "no document entity named '{name}'; a document translation cannot be aligned for an entity the document does not carry"
                    ),
                )
            } else if tick == 0 && matches_expected && !matches_actual {
                hypothesis(
                    K::DocumentTranslationDrift,
                    S::Contradicted,
                    format!(
                        "divergence at tick 0; {authored} equals the recording {expected}, not the playback value {actual} — authoring agrees with the recording, so playback departed during the first tick's systems"
                    ),
                )
            } else if tick > 0 {
                hypothesis(
                    K::DocumentTranslationDrift,
                    S::Compatible,
                    format!(
                        "divergence at tick {tick} after {} verified tick(s); {authored} vs recorded {expected} / playback {actual} — a drifted document is consistent with this, but so are input and motion differences accumulated over the verified prefix; the report alone does not distinguish them",
                        report.ticks_verified_before
                    ),
                )
            } else {
                hypothesis(
                    K::DocumentTranslationDrift,
                    S::Compatible,
                    format!(
                        "divergence at tick 0; {authored} vs recorded {expected} / playback {actual} — consistent with document drift, but the authored value does not explain the playback value bit-exactly, so drift is not supported over the alternatives"
                    ),
                )
            };
            let input = if player_any {
                let i = &report.expected_tick.input;
                hypothesis(
                    K::RecordedInputDifference,
                    S::Compatible,
                    format!(
                        "entity carries game.PlayerController; player_movement_system integrates the recorded input every tick (tick {tick} input: left={} right={} jump={}) — a recording whose inputs differ from the run that produced its snapshots is consistent with this observation and indistinguishable from motion timing here",
                        i.left, i.right, i.jump
                    ),
                )
            } else if relevant.is_empty() {
                hypothesis(
                    K::RecordedInputDifference,
                    S::Compatible,
                    format!(
                        "entity '{name}' is absent from the document, so its playback-world drivers are not visible here — an input difference cannot be excluded"
                    ),
                )
            } else {
                hypothesis(
                    K::RecordedInputDifference,
                    S::Contradicted,
                    "no candidate carries game.PlayerController; TickInput drives only PlayerController entities (player_movement_system), so an input difference cannot move this entity in a document-built world",
                )
            };
            let motion = if *axis == 2 {
                hypothesis(
                    K::MotionTimingDifference,
                    S::Contradicted,
                    "no registered system writes translation.z in document-built worlds (the loader spawns z=0; movement, patrol and jump write x/y only)",
                )
            } else if patrol_any && *axis == 0 {
                hypothesis(
                    K::MotionTimingDifference,
                    S::Compatible,
                    "entity patrols (game.EnemyPatrol or the name-implied Enemy marker); enemy_patrol_system integrates speed*dt within spawn-relative bounds — patrol speed/range/origin differences are consistent with this observation",
                )
            } else if player_any {
                hypothesis(
                    K::MotionTimingDifference,
                    S::Compatible,
                    format!(
                        "entity is player-driven and translation.{letter} is integrated from the authored controller speed (player_movement_system / jump) — a speed difference is consistent and indistinguishable from an input difference in the report alone"
                    ),
                )
            } else if relevant.is_empty() {
                hypothesis(
                    K::MotionTimingDifference,
                    S::Compatible,
                    format!(
                        "entity '{name}' is absent from the document; its playback motion systems are not visible here — cannot be excluded"
                    ),
                )
            } else {
                hypothesis(
                    K::MotionTimingDifference,
                    S::Contradicted,
                    "no candidate carries a motion component (game.PlayerController / game.EnemyPatrol) and no name-implied patrol marker applies; in a document-built world nothing integrates this entity's translation",
                )
            };
            // Evidence-driven order: a supported drift first; after
            // a verified prefix the accumulation-sensitive causes
            // (input, motion) before drift; at tick 0 otherwise
            // drift's own verdict first.
            if supported || tick == 0 {
                out.push(drift);
                out.push(input);
                out.push(motion);
            } else {
                out.push(input);
                out.push(motion);
                out.push(drift);
            }
        }
        FirstDifference::EnemyDirection {
            name,
            expected,
            actual,
        } => {
            let has_transform = relevant
                .iter()
                .any(|e| has_component(e, "editor.Transform2D"));
            out.push(if patrol_any {
                hypothesis(K::MotionTimingDifference, S::Compatible,
                    format!("patrol direction is flipped by enemy_patrol_system at the spawn-relative bounds (origin ± patrol_range); direction {actual:?} vs recorded {expected:?} at tick {tick} is consistent with speed/range/origin timing differences, which the report does not separate"))
            } else if relevant.is_empty() {
                hypothesis(K::MotionTimingDifference, S::Compatible,
                    format!("entity '{name}' is absent from the document; its playback patrol systems are not visible here — cannot be excluded"))
            } else {
                hypothesis(K::MotionTimingDifference, S::Contradicted,
                    "no patrol component or Enemy marker on the candidate(s); EnemyDirection is only seeded for patrolling enemies")
            });
            out.push(if relevant.is_empty() {
                hypothesis(K::DocumentTranslationDrift, S::Contradicted,
                    format!("no document entity named '{name}' whose spawn could seed the patrol origin"))
            } else if has_transform {
                hypothesis(K::DocumentTranslationDrift, S::Compatible,
                    "the document spawn x seeds EnemyOrigin, so a moved document could shift the flip timing — compatible, but indistinguishable from speed/range timing here, and no axis alignment is supported by a direction observation")
            } else {
                hypothesis(K::DocumentTranslationDrift, S::Contradicted,
                    "candidate(s) carry no editor.Transform2D spawn to seed a patrol origin")
            });
            out.push(hypothesis(K::RecordedInputDifference, S::Contradicted,
                "TickInput does not drive patrol direction (player_movement_system only); an input difference cannot flip EnemyDirection"));
            out.push(if relevant.is_empty() {
                hypothesis(K::WorldConstructionDifference, S::Compatible,
                    format!("the entity is in both snapshots but absent from the document — the worlds were not constructed from the same entity set"))
            } else {
                hypothesis(K::WorldConstructionDifference, S::Contradicted,
                    "entity present in both snapshots and in the document; the entity set matches — presence is not the divergence")
            });
        }
        FirstDifference::EntityMissingInPlayback { name }
        | FirstDifference::EntityExtraInPlayback { name } => {
            let missing = matches!(
                report.first_difference,
                FirstDifference::EntityMissingInPlayback { .. }
            );
            let ids = relevant
                .iter()
                .map(|e| e.id.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            out.push(if relevant.is_empty() {
                hypothesis(K::WorldConstructionDifference, S::Compatible,
                    format!("no entity named '{name}' in the document, but the recording and playback disagree on its presence — the worlds differ in entity set or behaviours"))
            } else if missing {
                hypothesis(K::WorldConstructionDifference, S::Compatible,
                    format!("document carries '{name}' ({ids}) but the playback snapshot does not — playback world construction (or a despawn such as pickup collection) removed it while the recording retained it"))
            } else {
                hypothesis(K::WorldConstructionDifference, S::Compatible,
                    format!("document carries '{name}' ({ids}) and playback has it, but the recording does not — the worlds differ in entity set or behaviours"))
            });
            out.push(hypothesis(K::DocumentTranslationDrift, S::Contradicted,
                "first difference is presence, not displacement; aligning a translation axis cannot create or remove the entity"));
            out.push(hypothesis(K::RecordedInputDifference, S::Contradicted,
                "presence/absence is not a displacement an input difference produces in this observation"));
            out.push(hypothesis(
                K::MotionTimingDifference,
                S::Contradicted,
                "presence/absence is not a motion-integration difference in this observation",
            ));
        }
        FirstDifference::LabEvents {
            expected_count,
            actual_count,
        } => {
            out.push(hypothesis(K::LabEventSequenceDifference, S::Compatible,
                format!("expected {expected_count} Lab event(s) on tick {tick}, playback fired {actual_count}; translations matched on this tick, so the event sequence itself is the first difference")));
            out.push(hypothesis(K::WorldConstructionDifference, S::Compatible,
                "different spawned Lab behaviours produce different event sequences; the report cannot separate behaviour-set differences from timing"));
            out.push(hypothesis(K::DocumentTranslationDrift, S::Contradicted,
                "translations matched on the divergent tick; the first difference is the event sequence, not a document axis"));
            out.push(hypothesis(K::RecordedInputDifference, S::Contradicted,
                "Lab events are fired by Lab systems, not by TickInput directly, and positions matched on this tick"));
            out.push(hypothesis(
                K::MotionTimingDifference,
                S::Contradicted,
                "translations matched on the divergent tick; no motion field differs",
            ));
        }
        FirstDifference::StateSummary => {
            out.push(hypothesis(K::WorldConstructionDifference, S::Compatible,
                "match/inventory summary differs while the snapshot matched — the worlds progressed the match differently (pickup collection, scoring), consistent with different entity/behaviour sets"));
            out.push(hypothesis(K::LabEventSequenceDifference, S::Compatible,
                "match progression is driven by the same tick systems that fire Lab events; a difference in those systems is consistent — the summary alone does not separate them"));
            out.push(hypothesis(K::DocumentTranslationDrift, S::Contradicted,
                "snapshot translations matched on the divergent tick; the first difference is the match/inventory summary, not a document axis"));
            out.push(hypothesis(K::RecordedInputDifference, S::Contradicted,
                "positions matched on this tick; the summary difference is not an input displacement in this observation"));
            out.push(hypothesis(
                K::MotionTimingDifference,
                S::Contradicted,
                "translations matched on the divergent tick; no motion field differs",
            ));
        }
        FirstDifference::EncodingDrift => {
            out.push(hypothesis(K::EncodingDrift, S::Compatible,
                "digests differ but every compared payload field (snapshot, Lab events, summary) compares equal — encoding/digest drift; no gameplay mechanism is distinguishable from this observation"));
        }
    }
    out.sort_by_key(|h| h.support.rank());
    out
}

fn diagnose_inner(
    doc: &SceneDocument,
    report: &DivergenceReport,
    hint: Option<&StableId>,
    now_ms: u64,
) -> Result<CausalDiagnosis, PlaytestError> {
    // Observation fields straight from the structured first
    // difference (the runtime's name-keyed layer); StableId
    // resolution happens below against the document.
    let (difference_kind, entity_name, axis, expected, actual, axis_actual): (
        &'static str,
        Option<String>,
        Option<usize>,
        Value,
        Value,
        Option<f32>,
    ) = match &report.first_difference {
        FirstDifference::EntityAxis {
            name,
            axis,
            expected,
            actual,
        } => (
            "entity_axis",
            Some(name.clone()),
            Some(*axis),
            json!(expected),
            json!(actual),
            Some(*actual),
        ),
        FirstDifference::EnemyDirection {
            name,
            expected,
            actual,
        } => (
            "enemy_direction",
            Some(name.clone()),
            None,
            json!(expected),
            json!(actual),
            None,
        ),
        FirstDifference::EntityMissingInPlayback { name } => (
            "entity_missing_in_playback",
            Some(name.clone()),
            None,
            json!(true),
            json!(false),
            None,
        ),
        FirstDifference::EntityExtraInPlayback { name } => (
            "entity_extra_in_playback",
            Some(name.clone()),
            None,
            json!(false),
            json!(true),
            None,
        ),
        FirstDifference::LabEvents {
            expected_count,
            actual_count,
        } => (
            "lab_events",
            None,
            None,
            json!(expected_count),
            json!(actual_count),
            None,
        ),
        FirstDifference::StateSummary => (
            "state_summary",
            None,
            None,
            json!(report.expected_tick.state_summary),
            json!(report.actual_summary),
            None,
        ),
        FirstDifference::EncodingDrift => (
            "encoding_drift",
            None,
            None,
            json!(report.expected_digest),
            json!(report.actual_digest),
            None,
        ),
    };

    let resolution = resolve_entity(
        doc,
        entity_name.as_deref(),
        hint,
        axis_actual,
        axis.unwrap_or(0),
    );
    let resolved: Option<&Entity> = match &resolution {
        Resolution::Resolved(entity) => Some(entity),
        _ => None,
    };
    let relevant: Vec<&Entity> = match resolved {
        Some(entity) => vec![entity],
        None => match entity_name.as_deref() {
            Some(name) => doc.entities.iter().filter(|e| e.name == name).collect(),
            None => Vec::new(),
        },
    };
    let hypotheses = build_hypotheses(report, &relevant);
    let supported = drift_is_supported(report, &relevant);

    let refuse = |kind: CorrectionRefusalKind,
                  reason: String,
                  candidate_ids: Vec<StableId>|
     -> CorrectionOutcome {
        CorrectionOutcome::Refused(CorrectionRefusal {
            kind,
            reason,
            entity_name: entity_name.clone(),
            candidate_ids,
        })
    };

    // Layer 3 gating. An invalid caller-supplied id refuses
    // first (it is the caller's explicit targeting error);
    // then only a translation-axis divergence on a resolved
    // entity whose authored value supports document drift may
    // propose — everything else refuses typed, with the reason.
    let correction = match &resolution {
        Resolution::HintNotFound(id) => refuse(
            CorrectionRefusalKind::StableIdNotFound,
            format!(
                "caller-supplied StableId '{id}' is not in the document; cannot target a correction by id"
            ),
            Vec::new(),
        ),
        Resolution::HintMismatch { supplied, actual_name } => refuse(
            CorrectionRefusalKind::StableIdNameMismatch,
            format!(
                "caller-supplied StableId '{supplied}' denotes entity '{actual_name}', not the observed '{}'; refusing to aim the correction at a different entity",
                entity_name.as_deref().unwrap_or("<none>")
            ),
            Vec::new(),
        ),
        _ => match &report.first_difference {
            FirstDifference::EntityAxis {
                name,
                axis,
                expected,
                actual,
            } => {
                let letter = axis_letter(*axis);
                match (&resolution, letter) {
                    (_, None) => refuse(
                        CorrectionRefusalKind::InsufficientEvidence,
                        format!("translation axis index {axis} is out of range (0..=2)"),
                        Vec::new(),
                    ),
                    (Resolution::NotInDocument, Some(_)) => refuse(
                        CorrectionRefusalKind::EntityNotInDocument,
                        format!(
                            "no document entity named '{name}'; there is no authored translation to align"
                        ),
                        Vec::new(),
                    ),
                    (Resolution::Ambiguous(ids), Some(_)) => refuse(
                        CorrectionRefusalKind::AmbiguousEntityName,
                        format!(
                            "entity name '{name}' is duplicated in the document (StableIds: {}); the runtime snapshot collapses duplicates by name and the authored values do not resolve which one diverged — supply the StableId explicitly",
                            ids.iter().map(|i| i.as_str()).collect::<Vec<_>>().join(", ")
                        ),
                        ids.clone(),
                    ),
                    (Resolution::Resolved(entity), Some(letter)) => {
                        match authored_axis_value(entity, *axis) {
                            None => {
                                let reason = if has_component(entity, "editor.Transform2D") {
                                    format!(
                                        "entity '{name}' ({}) carries editor.Transform2D without a numeric translation.{letter}; there is no authored value to align",
                                        entity.id
                                    )
                                } else {
                                    format!(
                                        "entity '{name}' ({}) carries no editor.Transform2D; there is no authored translation to align",
                                        entity.id
                                    )
                                };
                                refuse(CorrectionRefusalKind::MissingTransformComponent, reason, Vec::new())
                            }
                            Some(authored) if !supported => {
                                let reason = if report.tick == 0 {
                                    format!(
                                        "document authored translation.{letter}={authored} does not explain the playback value {actual} at tick 0 (recorded {expected}); document drift is not sufficiently supported — see hypotheses"
                                    )
                                } else {
                                    format!(
                                        "divergence at tick {} follows {} verified tick(s); a position symptom after a verified prefix does not by itself support an authoring correction (recorded {expected}, playback {actual}, authored {authored}) — see hypotheses; no cause is asserted",
                                        report.tick, report.ticks_verified_before
                                    )
                                };
                                refuse(CorrectionRefusalKind::InsufficientEvidence, reason, Vec::new())
                            }
                            Some(authored) => {
                                let op = Command::SetComponentField {
                                    entity_id: entity.id.clone(),
                                    type_id: editor_model::schema::ComponentTypeId::new("editor.Transform2D"),
                                    field_path: format!("translation.{letter}"),
                                    value: json!(expected),
                                };
                                let ops = vec![serde_json::to_value(op)
                                    .expect("typed op always serializes")];
                                let change_set = PendingChangeSet {
                                    id: format!(
                                        "playtest-correction-t{}-{}",
                                        report.tick,
                                        sanitize_id_part(entity.id.as_str())
                                    ),
                                    origin: editor_model::transaction::ChangeOrigin::Agent,
                                    actor: editor_model::Principal::Agent("playtest-copilot".to_string()),
                                    rationale: format!(
                                        "Playtest divergence at tick {}: entity '{name}' ({}) translation.{letter} recorded {expected}, playback {actual}; document authored {authored} equals the playback value at tick 0, supporting document translation drift. Align the document with the recording. Proposal only — never applied without authorization.",
                                        report.tick, entity.id
                                    ),
                                    ops,
                                    submitted_at_ms: now_ms,
                                    base_revision: Some(ObservedRevision::new(
                                        document_revision(doc),
                                    )),
                                    selection: None,
                                };
                                change_set.validate_shape().map_err(PlaytestError::from)?;
                                CorrectionOutcome::Proposed(change_set)
                            }
                        }
                    }
                    _ => refuse(
                        CorrectionRefusalKind::InsufficientEvidence,
                        "document translation drift is not sufficiently supported".to_string(),
                        Vec::new(),
                    ),
                }
            }
            FirstDifference::EnemyDirection { .. } => refuse(
                CorrectionRefusalKind::NotDocumentTranslationAxis,
                "first difference is enemy patrol direction, not a document translation axis; no document axis correction is proposed for a direction flip"
                    .to_string(),
                Vec::new(),
            ),
            FirstDifference::EntityMissingInPlayback { name } => refuse(
                CorrectionRefusalKind::NotDocumentTranslationAxis,
                format!(
                    "entity '{name}' is present in the recording but missing in playback; a presence difference is not a document translation drift"
                ),
                Vec::new(),
            ),
            FirstDifference::EntityExtraInPlayback { name } => refuse(
                CorrectionRefusalKind::NotDocumentTranslationAxis,
                format!(
                    "entity '{name}' is present in playback but missing in the recording; a presence difference is not a document translation drift"
                ),
                Vec::new(),
            ),
            FirstDifference::LabEvents {
                expected_count,
                actual_count,
            } => refuse(
                CorrectionRefusalKind::NotDocumentTranslationAxis,
                format!(
                    "first difference is the Lab event sequence on tick {} (expected {expected_count} event(s), playback {actual_count}), not a document translation axis",
                    report.tick
                ),
                Vec::new(),
            ),
            FirstDifference::StateSummary => refuse(
                CorrectionRefusalKind::NotDocumentTranslationAxis,
                "first difference is the match/inventory summary, not a document translation axis"
                    .to_string(),
                Vec::new(),
            ),
            FirstDifference::EncodingDrift => refuse(
                CorrectionRefusalKind::NotDocumentTranslationAxis,
                "digests differ while every compared payload field is equal (encoding drift); there is no document translation to align"
                    .to_string(),
                Vec::new(),
            ),
        },
    };

    Ok(CausalDiagnosis {
        observation: DivergenceObservation {
            tick: report.tick,
            ticks_verified_before: report.ticks_verified_before,
            detail: report.detail.clone(),
            difference_kind,
            entity_name,
            entity_id: resolved.map(|e| e.id.clone()),
            axis,
            expected,
            actual,
        },
        hypotheses,
        correction,
    })
}

/// Causal diagnosis of a divergence (TASK-268): observation
/// resolved by `StableId`, hypotheses ordered by compatibility,
/// and a correction proposed only when document translation
/// drift is sufficiently supported — otherwise a typed refusal.
/// Identity comes from the document alone: a unique name, or
/// (for a translation axis) the single duplicate whose authored
/// value bit-matches the playback value. Duplicates that do not
/// resolve refuse as `ambiguous_entity_name`, naming every
/// candidate StableId; pass [`diagnose_divergence_for_entity`]
/// to target one explicitly. Mutates nothing; a proposed
/// change set is staged by the caller, never applied here.
pub fn diagnose_divergence(
    doc: &SceneDocument,
    report: &DivergenceReport,
    now_ms: u64,
) -> Result<CausalDiagnosis, PlaytestError> {
    diagnose_inner(doc, report, None, now_ms)
}

/// [`diagnose_divergence`] with the divergent entity targeted
/// by an explicit `StableId` — the resolution path for
/// duplicate names. An id absent from the document, or naming
/// a different entity than the observation, refuses typed
/// (`stable_id_not_found` / `stable_id_name_mismatch`) instead
/// of aiming the correction at the wrong entity.
pub fn diagnose_divergence_for_entity(
    doc: &SceneDocument,
    report: &DivergenceReport,
    entity_id: &StableId,
    now_ms: u64,
) -> Result<CausalDiagnosis, PlaytestError> {
    diagnose_inner(doc, report, Some(entity_id), now_ms)
}

/// TASK-254-shaped wrapper over [`diagnose_divergence`]: the
/// staged correction proposal when document translation drift
/// is sufficiently supported for a uniquely resolved entity,
/// `None` otherwise (including every typed refusal — callers
/// that need the reason use [`diagnose_divergence`]). The
/// returned [`PendingChangeSet`] is stamped with the document
/// revision observed in `doc` (the TASK-248 CAS guard) and
/// authored `agent:playtest-copilot`; it mutates nothing and
/// is never applied by this service.
pub fn correction_for(
    doc: &SceneDocument,
    report: &DivergenceReport,
    now_ms: u64,
) -> Result<Option<PendingChangeSet>, PlaytestError> {
    Ok(diagnose_divergence(doc, report, now_ms)?
        .correction
        .change_set()
        .cloned())
}

// ─────────────────────────────────────────────────────────────────────────
// propose_correction core (TASK-280): the single algorithm behind the
// MCP `playtest.propose_correction` tool and the SDK
// `playtest.propose_correction` method. Transport decoding (replay /
// document byte caps and parsers, radius, `submitted_at_ms`) and wire
// encoding stay in the binaries; this core owns parse → verify →
// diagnose → stage and returns a typed outcome.
// ─────────────────────────────────────────────────────────────────────────

/// Caller-targeted entity for a correction proposal, decoded by the
/// surface wrapper from the `entity_id` argument. `InvalidType`
/// (present but not a string) is only reported when the replay
/// actually diverged: a verified replay never looks at the hint,
/// matching both servers' long-standing behaviour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntityIdHint {
    /// No `entity_id` argument (absent or null).
    Absent,
    /// A `StableId` string argument.
    StableId(StableId),
    /// The argument was present but not a string.
    InvalidType,
}

/// Failure of [`propose_correction`]: either a shared playback /
/// diagnosis / staging failure ([`PlaytestError`], each surface maps
/// it into its own envelope exactly as before), or the deferred
/// `entity_id` argument error, which surfaces only on divergence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProposeCorrectionError {
    /// Parse, playback, diagnosis or staging failure.
    Playtest(PlaytestError),
    /// `entity_id` was present but not a string (diverged replays
    /// only — see [`EntityIdHint`]).
    InvalidEntityIdArgument,
}

impl ProposeCorrectionError {
    /// The verbatim message both surfaces emit for
    /// [`ProposeCorrectionError::InvalidEntityIdArgument`].
    pub const INVALID_ENTITY_ID_MESSAGE: &'static str =
        "argument `entity_id` must be a StableId string";
}

impl From<PlaytestError> for ProposeCorrectionError {
    fn from(error: PlaytestError) -> Self {
        Self::Playtest(error)
    }
}

impl std::fmt::Display for ProposeCorrectionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Playtest(error) => write!(f, "{error}"),
            Self::InvalidEntityIdArgument => {
                write!(f, "invalid_input: {}", Self::INVALID_ENTITY_ID_MESSAGE)
            }
        }
    }
}

impl std::error::Error for ProposeCorrectionError {}

/// One diverged replay's correction attempt: the first divergent
/// tick, the full causal diagnosis, and — iff the diagnosis
/// proposed a correction — the summary of staging it through the
/// caller's [`crate::changeset_service::ChangeSetService`] (the
/// validation the MCP/SDK servers always ran; long-lived servers
/// stage into their session book, nothing is applied).
#[derive(Debug, Clone)]
pub struct DivergedCorrection {
    /// 0-based tick of the first divergence.
    pub first_divergent_tick: u64,
    /// Runtime detail string for the divergence (verbatim).
    pub detail: String,
    /// The three-layer causal diagnosis.
    pub diagnosis: CausalDiagnosis,
    /// Staged-proposal summary; `Some` iff
    /// `diagnosis.correction` is [`CorrectionOutcome::Proposed`].
    pub summary: Option<editor_model::PendingChangeSetSummary>,
}

impl DivergedCorrection {
    /// The proposed change set, if any.
    pub fn proposed_change_set(&self) -> Option<&PendingChangeSet> {
        self.diagnosis.correction.change_set()
    }

    /// The typed refusal, if any.
    pub fn refusal(&self) -> Option<&CorrectionRefusal> {
        self.diagnosis.correction.refusal()
    }

    /// Whether a correction was proposed (and staged).
    pub fn is_proposed(&self) -> bool {
        self.diagnosis.correction.is_proposed()
    }
}

/// Typed outcome of [`propose_correction`]: the replay verified
/// (nothing to correct), or it diverged and a correction was
/// proposed-and-staged or refused typed. Render with
/// [`ProposeCorrectionOutcome::to_value`].
#[derive(Debug, Clone)]
pub enum ProposeCorrectionOutcome {
    /// Playback verified against the reference world.
    Verified {
        /// Ticks verified cleanly.
        ticks_verified: u64,
        /// Final playback digest.
        final_digest: String,
    },
    /// Playback diverged; see [`DivergedCorrection`].
    Diverged(DivergedCorrection),
}

impl ProposeCorrectionOutcome {
    /// The shared surface JSON object. `label_key` is the one
    /// transport-owned field: MCP labels it `tool`, the SDK server
    /// labels it `method`; the value is always
    /// `playtest.propose_correction` and every other key is built
    /// here once, in the exact order both servers emitted.
    pub fn to_value(&self, label_key: &str) -> Value {
        let mut out = Map::new();
        out.insert("ok".to_string(), json!(true));
        out.insert(label_key.to_string(), json!("playtest.propose_correction"));
        match self {
            Self::Verified {
                ticks_verified,
                final_digest,
            } => {
                out.insert("outcome".to_string(), json!("verified"));
                out.insert("ticks_verified".to_string(), json!(ticks_verified));
                out.insert("final_digest".to_string(), json!(final_digest));
                out.insert("correction".to_string(), Value::Null);
                out.insert(
                    "reason".to_string(),
                    json!("replay verified against the reference world; no divergence to correct"),
                );
                out.insert("applied".to_string(), json!(false));
            }
            Self::Diverged(diverged) => {
                out.insert("outcome".to_string(), json!("diverged"));
                out.insert(
                    "first_divergent_tick".to_string(),
                    json!(diverged.first_divergent_tick),
                );
                out.insert("detail".to_string(), json!(diverged.detail));
                out.insert("diagnosis".to_string(), diverged.diagnosis.to_value());
                match &diverged.diagnosis.correction {
                    CorrectionOutcome::Proposed(change_set) => {
                        out.insert(
                            "correction".to_string(),
                            json!({
                                "change_set": serde_json::to_value(change_set)
                                    .expect("change set always serializes"),
                                "summary": serde_json::to_value(
                                    diverged.summary.as_ref().expect(
                                        "proposed correction carries its staged summary",
                                    ),
                                )
                                .expect("summary always serializes"),
                                "staged": true,
                            }),
                        );
                        out.insert("applied".to_string(), json!(false));
                        out.insert(
                            "apply_via".to_string(),
                            json!("editor-scene-cli change-set-apply --change-set <this PendingChangeSet>"),
                        );
                    }
                    CorrectionOutcome::Refused(refusal) => {
                        out.insert(
                            "correction".to_string(),
                            json!({
                                "status": "refused",
                                "code": refusal.code(),
                                "reason": refusal.reason,
                                "candidate_entity_ids": refusal.candidate_ids
                                    .iter().map(|id| id.as_str()).collect::<Vec<_>>(),
                            }),
                        );
                        out.insert("reason".to_string(), json!(refusal.reason));
                        out.insert("applied".to_string(), json!(false));
                    }
                }
            }
        }
        Value::Object(out)
    }
}

/// The single `playtest.propose_correction` algorithm (TASK-280),
/// staging into the caller's session service (TASK-288): parse
/// `replay_text`, play it back over the reference Lab world through
/// [`verify_replay`], and on divergence diagnose it causally against
/// `document` (targeted by `entity_id` when given), staging a
/// supported correction in `change_sets` — validation and summary
/// only, never applied. Long-lived surfaces (MCP/SDK servers) pass
/// their one session service, so staged corrections land in the
/// session book instead of a discarding throwaway. Correction ids
/// are deterministic (`playtest-correction-t{tick}-{entity}`), so
/// re-staging the same correction replaces its prior staging rather
/// than failing duplicate — repeated identical calls stay exactly as
/// successful as the former ephemeral service made them.
/// `window_radius` is the already-validated inspection radius;
/// `submitted_at_ms` stamps the proposal. Argument decoding and
/// byte caps stay with the calling surface.
// TASK-392: playback-driven (it verifies through `verify_replay`
// before diagnosing), so it follows the execution feature; the
// pure `diagnose_divergence`/`correction_for` path over an
// already-played report stays available in both profiles.
#[cfg(feature = "playtest-execution")]
pub fn propose_correction_with_service(
    replay_text: &str,
    document: &SceneDocument,
    window_radius: u64,
    entity_id: EntityIdHint,
    submitted_at_ms: u64,
    change_sets: &crate::changeset_service::ChangeSetService,
) -> Result<ProposeCorrectionOutcome, ProposeCorrectionError> {
    let replay = parse_replay_text(replay_text)?;
    match verify_replay(&replay, window_radius)? {
        InspectionOutcome::Verified(verdict) => Ok(ProposeCorrectionOutcome::Verified {
            ticks_verified: verdict.ticks_verified,
            final_digest: verdict.final_digest,
        }),
        InspectionOutcome::Diverged(report) => {
            let hint = match entity_id {
                EntityIdHint::Absent => None,
                EntityIdHint::StableId(id) => Some(id),
                EntityIdHint::InvalidType => {
                    return Err(ProposeCorrectionError::InvalidEntityIdArgument);
                }
            };
            let diagnosis = match &hint {
                Some(id) => diagnose_divergence_for_entity(document, &report, id, submitted_at_ms),
                None => diagnose_divergence(document, &report, submitted_at_ms),
            }?;
            let summary = match &diagnosis.correction {
                CorrectionOutcome::Proposed(change_set) => {
                    // Replace any prior staging of this deterministic
                    // correction id (TASK-288): the book keeps one
                    // staging per correction, never a duplicate error
                    // for a repeated identical call.
                    change_sets.reject(&change_set.id);
                    Some(
                        change_sets
                            .propose(document, None, change_set)
                            .map_err(PlaytestError::from)?,
                    )
                }
                CorrectionOutcome::Refused(_) => None,
            };
            Ok(ProposeCorrectionOutcome::Diverged(DivergedCorrection {
                first_divergent_tick: report.tick,
                detail: report.detail,
                diagnosis,
                summary,
            }))
        }
    }
}

/// One-shot form of [`propose_correction_with_service`] (TASK-288):
/// stages through a fresh ephemeral service whose book is discarded
/// with the call — for tests and genuinely one-shot callers only.
/// Long-lived surfaces pass their session service to
/// [`propose_correction_with_service`] instead.
#[cfg(feature = "playtest-execution")]
pub fn propose_correction(
    replay_text: &str,
    document: &SceneDocument,
    window_radius: u64,
    entity_id: EntityIdHint,
    submitted_at_ms: u64,
) -> Result<ProposeCorrectionOutcome, ProposeCorrectionError> {
    propose_correction_with_service(
        replay_text,
        document,
        window_radius,
        entity_id,
        submitted_at_ms,
        &crate::changeset_service::ChangeSetService::new(),
    )
}

/// Default inspection window radius when a surface passes none.
pub fn default_window_radius() -> u64 {
    DEFAULT_DIVERGENCE_WINDOW_RADIUS
}
