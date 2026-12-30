//! Playground workspace (TASK-256, PG10): one human +
//! agentic composition flow over the existing panels.
//!
//! ## Composition, not a second editor
//!
//! This module adds **no editing logic of its own**. It
//! composes the already-delivered shared cores behind one
//! explicit, data-shaped flow ([`PlaygroundFlow`]) executed
//! against one stored scene:
//!
//! - **Discovery/diagnosis context** —
//!   [`SceneService::discover_at`] (TASK-249) answers "what
//!   resolves around this context"; [`PlaygroundSession::snapshot`]
//!   is the workspace diagnostic view (scene summary, pending
//!   proposals, held experiments, annotations).
//! - **Variants** — [`ExperimentService::run_experiment`]
//!   (TASK-250) generates isolated, reproducible variants in
//!   memory; publishing the compared winner goes only through
//!   [`ExperimentService::publish_variant`] into the shared
//!   ChangeSet book, and preview/apply/reject stay the
//!   [`ChangeSetService`] lanes (TASK-248) — the same books the
//!   GUI ChangeWorkbench approval rides, no parallel panel.
//! - **Annotation** — [`SelectionService::annotate`]
//!   (TASK-247) over a fresh semantic ref built from the
//!   current document; annotations stay ephemeral session
//!   state and never enter the project bytes.
//! - **Playtest** — [`crate::playtest::verify_replay_text`]
//!   (TASK-254) over the shared replay core; a document-drift
//!   divergence may *stage* a correction proposal in the same
//!   ChangeSet book via [`crate::playtest::diagnose_divergence`]
//!   (TASK-268: only when document drift is sufficiently
//!   supported; otherwise the step reports the typed refusal),
//!   never apply it here.
//!
//! Because every step delegates to a shared core, the same
//! flow JSON run by a human-driven SDK session and by an
//! agent through the scene-CLI dispatch (and, through it, MCP
//! stdio and the Code Mode bridge allowlist) produces the same
//! canonical stored bytes — the integration tests prove the
//! byte-equality and that both results reopen and edit
//! identically. All behaviour lives in this Rust core; there
//! is deliberately no React-exclusive logic.
//!
//! ## Flow semantics (honest partiality)
//!
//! Steps run in order; each step re-reads the stored scene, so
//! CAS guards always see the truth. A step failure stops the
//! flow typed ([`StepOutcome::failure`]) and later steps do not
//! run. Writes from earlier successful steps persist — there
//! is no cross-step rollback to pretend at: each individual
//! operation keeps its own atomicity (preview discards,
//! reject writes nothing, apply is CAS-atomic), and the
//! report states `completed: false` with the named failure.
//!
//! ## Surfaces and NOT_RUN
//!
//! Reached through this session/SDK service,
//! `SceneService::playground_{run,snapshot}_at`, the
//! `playground-run` / `playground-snapshot` scene-CLI commands
//! and the derived MCP tools (passports declare
//! `[Gui, Cli, Sdk, Mcp, WebMcp, CodeMode]` since TASK-269).
//! The GUI panel and WebMCP tools run the same flow/snapshot
//! JSON over the open document through the graphic lane
//! ([`crate::playground_graphic`]: same cores, GUI-book
//! mirroring, no duplicated panel). **NOT_RUN**: the optional
//! AI assistant (no provider is depended on by
//! `editor-application` — `ai-proxy` stays a separate binary;
//! an agent acts through these same surfaces with `Agent`
//! ChangeSets instead) and, on the graphic lane only, the
//! steps whose cores are native-only (declared in the graphic
//! snapshot). Real-provider
//! OpenSandbox runs (Code Mode / sandbox generators) stay the
//! declared `#[ignore]` lane of TASK-189/TASK-250.

use std::sync::Arc;
use std::time::Duration;

use editor_model::PendingChangeSetSummary;
use editor_model::error_code::ErrorCode;
use editor_model::operation_log::ApplyCommandFn;
use editor_model::ids::StableId;
use editor_model::pending_change_set::ProposalError;
use editor_model::semantic_selection::{
    Annotation, NewAnnotation, Selection, SelectionError, SemanticRef,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::changeset_service::{ChangeSetService, ChangeSetStoreError};
use crate::discovery::DiscoveryQuery;
use crate::experiments::{ExperimentError, ExperimentService, ExperimentSpec};
// TASK-392: playback execution (`verify_replay*`) is gated behind
// `playtest-execution`; the playtest step below refuses typed
// `not_run` in the pure profile.
#[cfg(feature = "playtest-execution")]
use crate::playtest::verify_replay;
use crate::playtest::PlaytestError;
#[cfg(feature = "playtest-execution")]
use crate::playtest::{
    CorrectionOutcome, contrast_replay_text, diagnose_divergence, parse_replay_text,
    verify_replay_text,
};
use crate::scene_service::{SceneService, SemanticError};
use crate::selection_service::{SelectionService, SelectionStoreError};

/// Wall-clock bound for one flow's experiment steps (the
/// shared cooperative cancellation token). Per-step generator
/// budgets stay the generators' manifest budgets inside
/// `execute_candidate`.
const EXPERIMENT_TOKEN_TIMEOUT: Duration = Duration::from_secs(60);

/// Declared NOT_RUN surfaces of the playground composition,
/// carried verbatim in every snapshot so no caller can mistake
/// the headless core for an AI provider. Source of the status
/// word: `editor_protocol::EvidenceStatus::NotRun` (TASK-290);
/// the cause text stays literal because it names a dependency
/// fact no passport field carries. (GUI/WebMCP wiring
/// landed in TASK-269 via the graphic lane —
/// `crate::playground_graphic` over the open document — so
/// those surfaces are declared there, with the graphic lane's
/// own degraded entries, not here.)
pub const PLAYGROUND_NOT_RUN: &[&str] = &["assistant-provider: no AI provider is depended on by editor-application; agents act through the SDK/MCP/CodeMode surfaces with Agent ChangeSets instead"];

/// One step of a playground flow. Pure data: the same JSON a
/// human composes in a session is what an agent sends through
/// the CLI/MCP dispatch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum PlaygroundStep {
    /// Contextual discovery around a selection/intention
    /// (TASK-249 core, read-only).
    Discover {
        /// Discovery query to run against the stored scene.
        query: DiscoveryQuery,
    },
    /// Generate isolated experiment variants (TASK-250 core,
    /// in-memory only; nothing is published yet).
    RunExperiment {
        /// Experiment spec (variants, seeds, budget).
        spec: ExperimentSpec,
    },
    /// Publish one generated variant into the shared ChangeSet
    /// book (TASK-250 → TASK-248). Proposing writes nothing.
    PublishVariant {
        /// Held experiment to publish from.
        experiment_id: String,
        /// Variant chosen after comparing fingerprints.
        variant_id: String,
        /// ChangeSet origin (`"Human"`, `"Agent"`, …).
        origin: String,
        /// ChangeSet actor, principal-checked against `origin`.
        actor: String,
        /// Submission time (Unix ms, caller's clock).
        submitted_at_ms: u64,
    },
    /// Preview a pending proposal on a clone (TASK-248).
    /// Discarding the preview touches nothing.
    PreviewChange {
        /// Pending ChangeSet id in the session book.
        change_id: String,
    },
    /// Annotate one entity of the *current* stored document
    /// (TASK-247). The semantic ref is built from the document
    /// as observed at this step, so a stale context fails
    /// typed instead of annotating the wrong revision.
    AnnotateEntity {
        /// Entity to annotate (must exist when the step runs).
        entity_id: String,
        /// Annotation identity (unique in the session book
        /// usage; the book is append-only).
        annotation_id: String,
        /// Annotation author identity.
        author: String,
        /// Annotation body (non-empty).
        body: String,
        /// Creation time (Unix ms, caller's clock).
        created_at_ms: u64,
    },
    /// Approve and apply a pending proposal atomically to the
    /// stored scene (TASK-248 `apply_change_set_at`: model CAS
    /// + stored-bytes CAS + permission gates). On success the
    /// proposal leaves the session book; on any failure the
    /// stored scene and the book are untouched.
    ApplyChange {
        /// Pending ChangeSet id in the session book.
        change_id: String,
    },
    /// Reject a pending proposal: book-only removal, never a
    /// write to the stored scene.
    RejectChange {
        /// Pending ChangeSet id in the session book.
        change_id: String,
    },
    /// Playtest a recorded replay (TASK-254): verify playback
    /// over the shared replay core and, when
    /// `propose_correction` is set and the divergence is
    /// document translation drift, stage the copilot
    /// correction proposal in the book (never applied here).
    Playtest {
        /// Replay JSON document text.
        replay: String,
        /// Inspection window radius (`None` = default).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window_radius: Option<u64>,
        /// Stage a correction proposal on drift divergence.
        #[serde(default)]
        propose_correction: bool,
        /// Correction stamp time (Unix ms, caller's clock).
        #[serde(default)]
        now_ms: u64,
    },
    /// Workspace diagnosis: scene summary, pending proposals,
    /// held experiments and annotations at this point.
    Snapshot,
}

impl PlaygroundStep {
    /// Stable machine-readable kind name used in reports.
    pub fn kind(&self) -> &'static str {
        match self {
            PlaygroundStep::Discover { .. } => "discover",
            PlaygroundStep::RunExperiment { .. } => "run_experiment",
            PlaygroundStep::PublishVariant { .. } => "publish_variant",
            PlaygroundStep::PreviewChange { .. } => "preview_change",
            PlaygroundStep::AnnotateEntity { .. } => "annotate_entity",
            PlaygroundStep::ApplyChange { .. } => "apply_change",
            PlaygroundStep::RejectChange { .. } => "reject_change",
            PlaygroundStep::Playtest { .. } => "playtest",
            PlaygroundStep::Snapshot => "snapshot",
        }
    }
}

/// A complete playground flow: an id plus the ordered steps a
/// human or an agent composes. Pure data — validating the
/// shape executes nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaygroundFlow {
    /// Flow identifier, echoed in every report.
    pub flow_id: String,
    /// Steps, executed in order.
    pub steps: Vec<PlaygroundStep>,
}

/// Typed failure of one flow step, capturing the exact error
/// object of the core that rejected it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepFailure {
    /// Zero-based step index in the flow.
    pub index: usize,
    /// Step kind that failed.
    pub kind: String,
    /// The shared `error` object (`code`, `message`, typed
    /// fields) forwarded verbatim from the rejecting core.
    pub error: Value,
}

/// Outcome of one executed step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepOutcome {
    /// Zero-based step index in the flow.
    pub index: usize,
    /// Step kind.
    pub kind: String,
    /// `"ok"` or `"failed"`.
    pub status: String,
    /// Step payload on success (the delegated core's own
    /// summary shape); `null` on failure.
    pub detail: Value,
    /// Typed failure when `status == "failed"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<StepFailure>,
}

/// Report of one [`PlaygroundFlow`] execution: per-step
/// outcomes plus the honest completion verdict. `completed`
/// is false iff a step failed (later steps did not run;
/// earlier writes persist and are named in their details).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaygroundReport {
    /// Flow identifier from the request.
    pub flow_id: String,
    /// Stored scene the flow ran against.
    pub scene_path: String,
    /// Executed step outcomes, in flow order.
    pub steps: Vec<StepOutcome>,
    /// True when every step succeeded.
    pub completed: bool,
    /// The failure that stopped the flow, when incomplete.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<StepFailure>,
}

/// Workspace diagnosis at one point in a session: the stored
/// scene summary/revision plus the three shared books. This
/// is the data behind the diagnostic panel; rendering it is
/// the surface's concern.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaygroundSnapshot {
    /// Stored scene summary as the shared `SceneInfo` JSON
    /// object (path, content revision, counts).
    pub scene: Value,
    /// Model revision (`document_revision`) of the stored
    /// document as parsed now.
    pub document_revision: String,
    /// Pending ChangeSet proposals in the session book.
    pub pending_changes: Vec<PendingChangeSetSummary>,
    /// Experiments currently held (candidates in memory).
    pub experiments: Vec<crate::experiments::ExperimentSummary>,
    /// Annotations created through this session (ephemeral).
    pub annotations: Vec<Annotation>,
    /// Declared NOT_RUN surfaces ([`PLAYGROUND_NOT_RUN`]).
    pub not_run: Vec<String>,
}

/// Failure of one playground operation *before* per-step
/// capture (malformed flow shape) or from the store/clients
/// the session delegates to. Step failures inside a flow are
/// reported in [`PlaygroundReport`] instead of failing this
/// call, so callers always see which steps did commit.
#[derive(Debug)]
pub enum PlaygroundError {
    /// Scene/store failure (`not_found`, `revision_conflict`, …).
    Semantic(SemanticError),
    /// ChangeSet proposal rejection, verbatim.
    Proposal(ProposalError),
    /// Experiment rejection, verbatim.
    Experiment(ExperimentError),
    /// Selection resolution rejection, verbatim.
    Selection(SelectionError),
    /// Playtest rejection, verbatim.
    Playtest(PlaytestError),
    /// Generator registry hydration failure, verbatim.
    Generator(crate::extension::generator::GeneratorError),
    /// Malformed flow shape (empty id / zero steps).
    InvalidFlow(String),
}

impl PlaygroundError {
    /// Stable machine-readable code shared by every surface.
    pub fn code(&self) -> ErrorCode {
        match self {
            PlaygroundError::Semantic(e) => e.code(),
            PlaygroundError::Proposal(e) => e.code(),
            PlaygroundError::Experiment(e) => e.code(),
            PlaygroundError::Selection(e) => e.code(),
            PlaygroundError::Playtest(e) => e.code,
            PlaygroundError::Generator(e) => e.code(),
            PlaygroundError::InvalidFlow(_) => ErrorCode::InvalidFlow,
        }
    }

    /// Human-readable message, identical on every surface.
    pub fn message(&self) -> String {
        match self {
            PlaygroundError::Semantic(e) => e.message(),
            PlaygroundError::Proposal(e) => e.message(),
            PlaygroundError::Experiment(e) => e.message(),
            PlaygroundError::Selection(e) => e.message(),
            PlaygroundError::Playtest(e) => e.message.clone(),
            PlaygroundError::Generator(e) => e.to_string(),
            PlaygroundError::InvalidFlow(message) => message.clone(),
        }
    }

    /// The shared `error` object, forwarded verbatim from the
    /// inner error (typed fields preserved).
    pub fn error_object(&self) -> Value {
        match self {
            PlaygroundError::Semantic(e) => e.error_object(),
            PlaygroundError::Proposal(e) => e.error_object(),
            PlaygroundError::Experiment(e) => e.error_object(),
            PlaygroundError::Selection(e) => e.error_object(),
            PlaygroundError::Playtest(e) => e.error_object(),
            PlaygroundError::Generator(e) => {
                json!({ "code": self.code().as_str(), "message": e.to_string() })
            }
            PlaygroundError::InvalidFlow(message) => {
                json!({ "code": self.code().as_str(), "message": message })
            }
        }
    }
}

impl From<SemanticError> for PlaygroundError {
    fn from(error: SemanticError) -> Self {
        PlaygroundError::Semantic(error)
    }
}

impl From<ProposalError> for PlaygroundError {
    fn from(error: ProposalError) -> Self {
        PlaygroundError::Proposal(error)
    }
}

impl From<ExperimentError> for PlaygroundError {
    fn from(error: ExperimentError) -> Self {
        PlaygroundError::Experiment(error)
    }
}

impl From<SelectionError> for PlaygroundError {
    fn from(error: SelectionError) -> Self {
        PlaygroundError::Selection(error)
    }
}

impl From<PlaytestError> for PlaygroundError {
    fn from(error: PlaytestError) -> Self {
        PlaygroundError::Playtest(error)
    }
}

impl From<crate::extension::generator::GeneratorError> for PlaygroundError {
    fn from(error: crate::extension::generator::GeneratorError) -> Self {
        PlaygroundError::Generator(error)
    }
}

impl From<SelectionStoreError> for PlaygroundError {
    fn from(error: SelectionStoreError) -> Self {
        match error {
            SelectionStoreError::Semantic(e) => PlaygroundError::Semantic(e),
            SelectionStoreError::Selection(e) => PlaygroundError::Selection(e),
        }
    }
}

impl From<ChangeSetStoreError> for PlaygroundError {
    fn from(error: ChangeSetStoreError) -> Self {
        match error {
            ChangeSetStoreError::Semantic(e) => PlaygroundError::Semantic(e),
            ChangeSetStoreError::Proposal(e) => PlaygroundError::Proposal(e),
        }
    }
}

fn validate_flow(flow: &PlaygroundFlow) -> Result<(), PlaygroundError> {
    if flow.flow_id.is_empty() {
        return Err(PlaygroundError::InvalidFlow(
            "flow id must be non-empty".to_string(),
        ));
    }
    if flow.steps.is_empty() {
        return Err(PlaygroundError::InvalidFlow(format!(
            "flow '{}' must declare at least one step",
            flow.flow_id
        )));
    }
    Ok(())
}

/// Hydrate the installed-generator registry from the project
/// store (builtins plus the store's installed records) — the
/// same hydration the generator CLI/Gallery lanes run, so an
/// experiment step sees exactly the project's generators.
fn hydrated_registry(
    service: &SceneService,
) -> Result<crate::extension::generator::GeneratorRegistry, PlaygroundError> {
    use crate::extension::generator::{GeneratorRegistry, hydrate_generators};
    let mut registry = GeneratorRegistry::with_builtins();
    let mut extensions = crate::extension::ExtensionRegistry::with_builtins();
    let store: &dyn crate::ports::project_store::ProjectStore = service.store().as_ref();
    hydrate_generators(store, &mut registry, &mut extensions)?;
    Ok(registry)
}

/// One playground workspace session: the three shared books
/// (ChangeSet proposals, experiments, annotations) behind the
/// composition flow. A long-lived holder (SDK persistent
/// server, future GUI session) keeps one session across calls;
/// one-shot surfaces build one per invocation and carry the
/// flow through in a single run. The experiments service
/// publishes into this session's ChangeSet book, so preview,
/// apply, reject and undo all ride the one TASK-248 lane.
#[derive(Debug)]
pub struct PlaygroundSession {
    change_sets: Arc<ChangeSetService>,
    experiments: ExperimentService,
    selections: SelectionService,
}

impl Default for PlaygroundSession {
    fn default() -> Self {
        Self::new()
    }
}

impl PlaygroundSession {
    /// A session with empty books.
    pub fn new() -> Self {
        let change_sets = Arc::new(ChangeSetService::new());
        Self {
            experiments: ExperimentService::with_change_sets(Arc::clone(&change_sets)),
            change_sets,
            selections: SelectionService::new(),
        }
    }

    /// The shared ChangeSet book (preview/apply/reject/undo are
    /// this book's existing operations).
    pub fn change_sets(&self) -> &ChangeSetService {
        &self.change_sets
    }

    /// The held-experiments service publishing into
    /// [`Self::change_sets`]' book.
    pub fn experiments(&self) -> &ExperimentService {
        &self.experiments
    }

    /// The ephemeral annotation book.
    pub fn selections(&self) -> &SelectionService {
        &self.selections
    }

    /// Workspace diagnosis over the stored scene at `path` and
    /// this session's books (read-only).
    pub fn snapshot_at(
        &self,
        service: &SceneService,
        path: &str,
    ) -> Result<PlaygroundSnapshot, PlaygroundError> {
        let (info, doc) = service.open(path)?;
        Ok(PlaygroundSnapshot {
            scene: info.to_json(),
            document_revision: editor_model::semantic_selection::document_revision(&doc),
            pending_changes: self.change_sets.list(),
            experiments: self.experiments.list(),
            annotations: self.selections.annotations(),
            not_run: PLAYGROUND_NOT_RUN.iter().map(|s| s.to_string()).collect(),
        })
    }

    /// Execute `flow` against the stored scene at `path`,
    /// delegating every step to its existing shared core (see
    /// module docs). Fresh document reads per step keep the
    /// CAS guards honest; a failed step stops the flow typed
    /// in the returned report.
    pub fn run_flow(
        &self,
        service: &SceneService,
        path: &str,
        flow: &PlaygroundFlow,
        apply: &dyn ApplyCommandFn,
    ) -> Result<PlaygroundReport, PlaygroundError> {
        validate_flow(flow)?;
        // The scene must exist before any step runs; step-time
        // reads give the precise typed failure otherwise.
        service.open(path)?;
        let mut outcomes: Vec<StepOutcome> = Vec::with_capacity(flow.steps.len());
        let mut failure: Option<StepFailure> = None;
        let mut registry: Option<crate::extension::generator::GeneratorRegistry> = None;
        for (index, step) in flow.steps.iter().enumerate() {
            match self.run_step(service, path, step, &mut registry, apply) {
                Ok(detail) => outcomes.push(StepOutcome {
                    index,
                    kind: step.kind().to_string(),
                    status: "ok".to_string(),
                    detail,
                    failure: None,
                }),
                Err(error) => {
                    let step_failure = StepFailure {
                        index,
                        kind: step.kind().to_string(),
                        error: error.error_object(),
                    };
                    outcomes.push(StepOutcome {
                        index,
                        kind: step.kind().to_string(),
                        status: "failed".to_string(),
                        detail: Value::Null,
                        failure: Some(step_failure.clone()),
                    });
                    failure = Some(step_failure);
                    break;
                }
            }
        }
        Ok(PlaygroundReport {
            flow_id: flow.flow_id.clone(),
            scene_path: path.to_string(),
            completed: failure.is_none(),
            steps: outcomes,
            failure,
        })
    }

    /// Execute one step, delegating to its shared core and
    /// returning the step's JSON detail. Every error keeps its
    /// core's exact vocabulary via [`PlaygroundError`].
    #[allow(clippy::too_many_arguments)]
    fn run_step(
        &self,
        service: &SceneService,
        path: &str,
        step: &PlaygroundStep,
        registry: &mut Option<crate::extension::generator::GeneratorRegistry>,
        apply: &dyn ApplyCommandFn,
    ) -> Result<Value, PlaygroundError> {
        match step {
            PlaygroundStep::Discover { query } => {
                let result = service.discover_at(path, query)?;
                Ok(serde_json::to_value(&result).expect("discovery result serializes"))
            }
            PlaygroundStep::RunExperiment { spec } => {
                if registry.is_none() {
                    *registry = Some(hydrated_registry(service)?);
                }
                let (_, doc) = service.open(path)?;
                let token = crate::extension::generator::CancellationToken::with_timeout(
                    EXPERIMENT_TOKEN_TIMEOUT,
                );
                let summary = self.experiments.run_experiment(
                    registry.as_ref().expect("registry hydrated above"),
                    &doc,
                    spec,
                    &token,
                )?;
                Ok(serde_json::to_value(&summary).expect("experiment summary serializes"))
            }
            PlaygroundStep::PublishVariant {
                experiment_id,
                variant_id,
                origin,
                actor,
                submitted_at_ms,
            } => {
                let (_, doc) = service.open(path)?;
                let catalog = service.load_catalog()?;
                let summary = self.experiments.publish_variant(
                    &doc,
                    catalog.as_ref(),
                    experiment_id,
                    variant_id,
                    origin,
                    actor,
                    *submitted_at_ms,
                )?;
                Ok(serde_json::to_value(&summary).expect("change-set summary serializes"))
            }
            PlaygroundStep::PreviewChange { change_id } => {
                let (_, doc) = service.open(path)?;
                let catalog = service.load_catalog()?;
                // TASK-786 AC4: the proposal's declared scope rides the
                // receipt beside the capability route that produced it.
                let scope = self
                    .change_sets
                    .inspect(change_id)
                    .and_then(|cs| cs.declared_scope().ok())
                    .map(|s| serde_json::to_value(&s).expect("scope serializes"))
                    .unwrap_or(serde_json::Value::Null);
                let preview =
                    self.change_sets
                        .preview(&doc, catalog.as_ref(), change_id, apply)?;
                Ok(json!({
                    "change_id": preview.change_id,
                    "base_revision": preview.base_revision,
                    "preview_revision": preview.preview_revision,
                    "diff": serde_json::to_value(&preview.diff).expect("diff serializes"),
                    "op_count": preview.inverses.len(),
                    "scope": scope,
                    "capability": "change_set.preview",
                }))
            }
            PlaygroundStep::AnnotateEntity {
                entity_id,
                annotation_id,
                author,
                body,
                created_at_ms,
            } => {
                let (_, doc) = service.open(path)?;
                let catalog = service.load_catalog()?;
                let new_annotation = NewAnnotation {
                    id: StableId::new(annotation_id.as_str()),
                    intent: None,
                    selection: Selection::single(SemanticRef::for_entity(
                        &doc,
                        StableId::new(entity_id.as_str()),
                    )),
                    author: author.clone(),
                    body: body.clone(),
                    created_at_ms: *created_at_ms,
                };
                let annotation =
                    self.selections
                        .annotate(&doc, catalog.as_ref(), &new_annotation)?;
                Ok(serde_json::to_value(&annotation).expect("annotation serializes"))
            }
            PlaygroundStep::ApplyChange { change_id } => {
                let cs = self.change_sets.inspect(change_id).ok_or_else(|| {
                    PlaygroundError::Proposal(ProposalError::UnknownChangeSet(change_id.clone()))
                })?;
                // The one production apply lane (TASK-248):
                // model CAS + permissions + stored-bytes CAS.
                let (info, applied) = service.apply_change_set_at(path, &cs, apply)?;
                // Consume the proposal from the session book:
                // it is applied, so it must not apply twice.
                // (Book removal cannot write the scene.)
                self.change_sets.reject(change_id);
                // TASK-786 AC4: declared scope + authorized route.
                let scope = cs
                    .declared_scope()
                    .map(|s| serde_json::to_value(&s).expect("scope serializes"))
                    .unwrap_or(serde_json::Value::Null);
                Ok(json!({
                    "change_id": applied.change_id,
                    "base_revision": applied.base_revision,
                    "new_revision": applied.new_revision,
                    "diff": serde_json::to_value(&applied.diff).expect("diff serializes"),
                    "op_count": applied.ops.len(),
                    "scene": info.to_json(),
                    "scope": scope,
                    "capability": "change_set.apply",
                }))
            }
            PlaygroundStep::RejectChange { change_id } => {
                let rejected = self.change_sets.reject(change_id);
                Ok(json!({ "change_id": change_id, "rejected": rejected }))
            }
            PlaygroundStep::Playtest {
                replay,
                window_radius,
                propose_correction,
                now_ms,
            } => self.run_playtest_step(
                service,
                path,
                replay,
                *window_radius,
                *propose_correction,
                *now_ms,
            ),
            PlaygroundStep::Snapshot => {
                let snapshot = self.snapshot_at(service, path)?;
                Ok(serde_json::to_value(&snapshot).expect("snapshot serializes"))
            }
        }
    }

    /// TASK-392 pure profile (`--no-default-features`): playback
    /// execution needs the Bevy runtime (`playtest-execution`
    /// feature); the step refuses typed `not_run` instead of
    /// inventing a result — recorded-side inspection/diagnosis
    /// stay available via `crate::playtest`.
    #[cfg(not(feature = "playtest-execution"))]
    #[allow(clippy::too_many_arguments)]
    fn run_playtest_step(
        &self,
        _service: &SceneService,
        _path: &str,
        _replay_text: &str,
        _window_radius: Option<u64>,
        _propose_correction: bool,
        _now_ms: u64,
    ) -> Result<Value, PlaygroundError> {
        Err(PlaytestError::new(
            ErrorCode::NotRun,
            "playtest playback execution requires the `playtest-execution` feature \
             (Bevy gameplay runtime); recorded-side inspection remains available",
        )
        .into())
    }

    /// The playtest step: verify the replay through the shared
    /// TASK-254 surface, then optionally stage (never apply) a
    /// copilot correction proposal for document drift.
    #[cfg(feature = "playtest-execution")]
    #[allow(clippy::too_many_arguments)]
    fn run_playtest_step(
        &self,
        service: &SceneService,
        path: &str,
        replay_text: &str,
        window_radius: Option<u64>,
        propose_correction: bool,
        now_ms: u64,
    ) -> Result<Value, PlaygroundError> {
        let radius = window_radius.unwrap_or_else(crate::playtest::default_window_radius);
        // TASK-634: a package-layer incompatibility (revision/
        // fingerprint) is a contrast outcome with its own
        // window, not a bare step error — the Game Inspector
        // opens the same envelope the Rust API returns.
        let mut detail = match verify_replay_text(replay_text, radius) {
            Ok(detail) => detail,
            Err(error) => match contrast_replay_text(replay_text, radius) {
                Ok(envelope) if envelope["outcome"] == json!("incompatible") => envelope,
                _ => return Err(PlaygroundError::from(error)),
            },
        };
        if !propose_correction || detail["outcome"] == json!("incompatible") {
            return Ok(detail);
        }
        // Typed playback for the copilot half (same core, same
        // deterministic result as the envelope above).
        let replay = parse_replay_text(replay_text)?;
        let outcome = verify_replay(&replay, radius)?;
        match outcome {
            gameplay_runtime::InspectionOutcome::Verified(_) => {
                detail["correction"] = json!({ "status": "not_needed" });
            }
            gameplay_runtime::InspectionOutcome::Diverged(report) => {
                let (_, doc) = service.open(path)?;
                let diagnosis = diagnose_divergence(&doc, &report, now_ms)?;
                detail["diagnosis"] = diagnosis.to_value();
                match &diagnosis.correction {
                    CorrectionOutcome::Proposed(cs) => {
                        let change_id = cs.id.clone();
                        if self.change_sets.inspect(&change_id).is_some() {
                            detail["correction"] = json!({
                                "status": "already_staged",
                                "change_id": change_id,
                            });
                        } else {
                            let catalog = service.load_catalog()?;
                            self.change_sets.propose(&doc, catalog.as_ref(), &cs)?;
                            detail["correction"] = json!({
                                "status": "staged",
                                "change_id": change_id,
                            });
                        }
                    }
                    CorrectionOutcome::Refused(refusal) => {
                        detail["correction"] = json!({
                            "status": "refused",
                            "code": refusal.code(),
                            "reason": refusal.reason,
                            "candidate_entity_ids": refusal.candidate_ids
                                .iter().map(|id| id.as_str()).collect::<Vec<_>>(),
                        });
                    }
                }
            }
        }
        Ok(detail)
    }
}

impl SceneService {
    /// Run a playground flow against the scene stored at
    /// `path` through `session`'s shared books (TASK-256 SDK
    /// surface). Step failures are reported in the
    /// [`PlaygroundReport`], never hidden.
    pub fn playground_run_at(
        &self,
        path: &str,
        flow: &PlaygroundFlow,
        session: &PlaygroundSession,
        apply: &dyn ApplyCommandFn,
    ) -> Result<PlaygroundReport, PlaygroundError> {
        session.run_flow(self, path, flow, apply)
    }

    /// Workspace diagnosis for the scene stored at `path`
    /// through `session`'s books (TASK-256 SDK surface).
    pub fn playground_snapshot_at(
        &self,
        path: &str,
        session: &PlaygroundSession,
    ) -> Result<PlaygroundSnapshot, PlaygroundError> {
        session.snapshot_at(self, path)
    }
}
