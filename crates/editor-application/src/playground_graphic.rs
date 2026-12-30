//! Playground workspace over the graphic session (TASK-269).
//!
//! ## One contract, two document sources
//!
//! [`crate::playground::PlaygroundSession`] composes the
//! shared cores over a scene *stored* in a project store
//! (SDK/CLI/MCP/Code Mode lane). This module is the same
//! composition for the document the GUI has open: every step
//! delegates to the identical shared core functions —
//! [`crate::discovery::discover`] (TASK-249),
//! [`ExperimentService`](crate::experiments::ExperimentService)
//! (TASK-250) publishing into the shared ChangeSet book
//! (TASK-248/263), [`ChangeSetService`] preview/apply/reject
//! (TASK-248), [`SelectionService`] annotation (TASK-247) and
//! the playtest verify core (TASK-254) — over the live
//! `&mut SceneDocument` instead of stored bytes.
//!
//! The flow/step/report *JSON* shapes are identical to the
//! native lane (integration test
//! `tests/playground_graphic.rs` pins the parity by
//! round-tripping native flow JSON through these types), so
//! a flow composed in the GUI panel is the same data an
//! agent sends through the CLI/MCP dispatch; only the
//! document source and the apply lane differ, both declared
//! in the reports:
//!
//! - The native flow types live in the `playground` module,
//!   which is `#[cfg(not(target_arch = "wasm32"))]` because
//!   its session is store-bound (`SceneService`). The
//!   graphic types below therefore mirror the native serde
//!   shapes instead of importing them — the JSON contract is
//!   shared, the Rust types are lane-local. (If the native
//!   module is ever ungated, these aliases collapse into
//!   re-exports; the parity test guards the shapes until
//!   then.)
//! - **Discovery context is degraded, honestly.** The native
//!   `discover_at` builds kits/GDD/world/locale context from
//!   the project store. The graphic lane builds the context
//!   from the open document alone (rig state and animation
//!   clips from the doc, installed generator ids from the
//!   hydrated registry) and prepends a note naming what is
//!   NOT_RUN. No context is invented.
//! - **Apply is the atomic port core on the live document**:
//!   [`ChangeSetService::apply`] (permission gates + trial-clone
//!   apply + TASK-263 recording) mutates the open document
//!   directly. There is no stored-bytes CAS because there are
//!   no stored bytes on this lane — the GUI save flow persists
//!   the document as it does for dispatcher edits. The step
//!   detail carries `"apply_lane": "graphic-port-apply"` so no
//!   caller mistakes it for the native CAS lane.
//! - **Published proposals mirror into the GUI book.** The
//!   native lane's book is this session's `ChangeSetService`;
//!   the ChangeWorkbench reads the `EditorSession` pending
//!   map. Steps that stage a proposal (publish, playtest
//!   correction) queue the full `PendingChangeSet` for the
//!   bridge to drain into that map (see `take_staged`), and
//!   applied/rejected ids queue for removal (`take_consumed`),
//!   so the workbench shows exactly what the flow staged —
//!   composition, not a parallel panel.
//!
//! Flow semantics mirror the native session: steps run in
//! order over the live document, a failed step stops the flow
//! typed in the report, and earlier steps' effects (staged
//! proposals, applied changes) persist and are named — no
//! cross-step rollback is pretended at.

use std::sync::Arc;

use editor_model::PendingChangeSet;
use editor_model::error_code::ErrorCode;
use editor_model::ids::StableId;
use editor_model::pending_change_set::ProposalError;
use editor_model::operation_log::ApplyCommandFn;
use editor_model::semantic_selection::{SelectionError, document_revision};
use editor_protocol::EvidenceStatus;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::changeset_service::ChangeSetService;
use crate::discovery::DiscoveryQuery;
use crate::experiments::{ExperimentError, ExperimentService, ExperimentSpec};
use crate::selection_service::SelectionService;

// ─── Flow types (serde shapes mirror `crate::playground`) ───────────────────

/// One step of a graphic playground flow. Serde mirror of
/// the native `PlaygroundStep` (same tags, same field names):
/// the same JSON a human composes in the GUI panel is what an
/// agent sends through the CLI/MCP dispatch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum GraphicPlaygroundStep {
    /// Contextual discovery around a selection/intention
    /// (TASK-249 core, read-only).
    Discover {
        /// Discovery query to run against the open document.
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
    /// Annotate one entity of the *current* open document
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
    /// open document (TASK-248 port core). On success the
    /// proposal leaves the session book; on any failure the
    /// document and the book are untouched.
    ApplyChange {
        /// Pending ChangeSet id in the session book.
        change_id: String,
    },
    /// Reject a pending proposal: book-only removal, never a
    /// write to the document.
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

impl GraphicPlaygroundStep {
    /// Stable machine-readable kind name used in reports
    /// (same strings as the native lane).
    pub fn kind(&self) -> &'static str {
        match self {
            GraphicPlaygroundStep::Discover { .. } => "discover",
            GraphicPlaygroundStep::RunExperiment { .. } => "run_experiment",
            GraphicPlaygroundStep::PublishVariant { .. } => "publish_variant",
            GraphicPlaygroundStep::PreviewChange { .. } => "preview_change",
            GraphicPlaygroundStep::AnnotateEntity { .. } => "annotate_entity",
            GraphicPlaygroundStep::ApplyChange { .. } => "apply_change",
            GraphicPlaygroundStep::RejectChange { .. } => "reject_change",
            GraphicPlaygroundStep::Playtest { .. } => "playtest",
            GraphicPlaygroundStep::Snapshot => "snapshot",
        }
    }
}

/// A complete graphic playground flow: an id plus the ordered
/// steps composed in the GUI panel. Pure data — validating
/// the shape executes nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphicPlaygroundFlow {
    /// Flow identifier, echoed in every report.
    pub flow_id: String,
    /// Steps, executed in order.
    pub steps: Vec<GraphicPlaygroundStep>,
}

/// Typed failure of one flow step, capturing the exact error
/// object of the core that rejected it (native shape).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphicStepFailure {
    /// Zero-based step index in the flow.
    pub index: usize,
    /// Step kind that failed.
    pub kind: String,
    /// The shared `error` object (`code`, `message`, typed
    /// fields) forwarded verbatim from the rejecting core.
    pub error: Value,
}

/// Outcome of one executed step (native shape).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphicStepOutcome {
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
    pub failure: Option<GraphicStepFailure>,
}

/// Report of one [`GraphicPlaygroundFlow`] execution: per-step
/// outcomes plus the honest completion verdict (native shape;
/// `scene_path` carries the graphic scene label instead of a
/// stored path).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphicPlaygroundReport {
    /// Flow identifier from the request.
    pub flow_id: String,
    /// Graphic scene label the flow ran against.
    pub scene_path: String,
    /// Executed step outcomes, in flow order.
    pub steps: Vec<GraphicStepOutcome>,
    /// True when every step succeeded.
    pub completed: bool,
    /// The failure that stopped the flow, when incomplete.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<GraphicStepFailure>,
}

/// Failure of one graphic playground operation *before*
/// per-step capture (malformed flow shape) or from the cores
/// the session delegates to. Codes/messages mirror the
/// native `PlaygroundError` mapping for the shared variants.
#[derive(Debug)]
pub enum GraphicPlaygroundError {
    /// ChangeSet proposal rejection, verbatim.
    Proposal(ProposalError),
    /// Experiment rejection, verbatim.
    Experiment(ExperimentError),
    /// Selection resolution rejection, verbatim.
    Selection(SelectionError),
    /// Playtest rejection, verbatim.
    Playtest(crate::playtest::PlaytestError),
    /// Lane declared NOT_RUN on this target (wasm32 experiment
    /// steps): machine code `not_run`.
    NotRun(String),
    /// Generator registry hydration failure, verbatim.
    Generator(crate::extension::generator::GeneratorError),
    /// Malformed flow shape (empty id / zero steps).
    InvalidFlow(String),
}

impl GraphicPlaygroundError {
    /// Stable machine-readable code shared by every surface.
    pub fn code(&self) -> ErrorCode {
        match self {
            GraphicPlaygroundError::Proposal(e) => e.code(),
            GraphicPlaygroundError::Experiment(e) => e.code(),
            GraphicPlaygroundError::Selection(e) => e.code(),
            GraphicPlaygroundError::Playtest(e) => e.code,
            // TASK-290/TASK-336: `not_run` is the
            // `EvidenceStatus::NotRun` machine code from the
            // single protocol vocabulary, now named by the shared
            // error-code enum (same stable string).
            GraphicPlaygroundError::NotRun(_) => ErrorCode::NotRun,
            GraphicPlaygroundError::Generator(e) => e.code(),
            GraphicPlaygroundError::InvalidFlow(_) => ErrorCode::InvalidFlow,
        }
    }

    /// Human-readable message, identical on every surface.
    pub fn message(&self) -> String {
        match self {
            GraphicPlaygroundError::Proposal(e) => e.message(),
            GraphicPlaygroundError::Experiment(e) => e.message(),
            GraphicPlaygroundError::Selection(e) => e.message(),
            GraphicPlaygroundError::Playtest(e) => e.message.clone(),
            GraphicPlaygroundError::NotRun(message) => message.clone(),
            GraphicPlaygroundError::Generator(e) => e.to_string(),
            GraphicPlaygroundError::InvalidFlow(message) => message.clone(),
        }
    }

    /// The shared `error` object, forwarded verbatim from the
    /// inner error (typed fields preserved).
    pub fn error_object(&self) -> Value {
        match self {
            GraphicPlaygroundError::Proposal(e) => e.error_object(),
            GraphicPlaygroundError::Experiment(e) => e.error_object(),
            GraphicPlaygroundError::Selection(e) => e.error_object(),
            GraphicPlaygroundError::Playtest(e) => e.error_object(),
            GraphicPlaygroundError::NotRun(message) => {
                json!({ "code": self.code().as_str(), "message": message })
            }
            GraphicPlaygroundError::Generator(e) => {
                json!({ "code": self.code().as_str(), "message": e.to_string() })
            }
            GraphicPlaygroundError::InvalidFlow(message) => {
                json!({ "code": self.code().as_str(), "message": message })
            }
        }
    }
}

impl From<ProposalError> for GraphicPlaygroundError {
    fn from(error: ProposalError) -> Self {
        GraphicPlaygroundError::Proposal(error)
    }
}

impl From<ExperimentError> for GraphicPlaygroundError {
    fn from(error: ExperimentError) -> Self {
        GraphicPlaygroundError::Experiment(error)
    }
}

impl From<SelectionError> for GraphicPlaygroundError {
    fn from(error: SelectionError) -> Self {
        GraphicPlaygroundError::Selection(error)
    }
}

impl From<crate::playtest::PlaytestError> for GraphicPlaygroundError {
    fn from(error: crate::playtest::PlaytestError) -> Self {
        GraphicPlaygroundError::Playtest(error)
    }
}

impl From<crate::extension::generator::GeneratorError> for GraphicPlaygroundError {
    fn from(error: crate::extension::generator::GeneratorError) -> Self {
        GraphicPlaygroundError::Generator(error)
    }
}

// ─── Snapshot ────────────────────────────────────────────────────────────────

/// Wall-clock bound for one flow's experiment steps (same
/// cooperative token bound the native session uses).
const EXPERIMENT_TOKEN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Declared NOT_RUN/degraded surfaces of the graphic lane,
/// carried verbatim in every graphic snapshot. Source of the
/// status word: `editor_protocol::EvidenceStatus::NotRun`
/// (TASK-290); the cause texts stay literal here because they
/// name lane facts (wasm32-only gaps) no passport field carries.
pub const GRAPHIC_PLAYGROUND_NOT_RUN: &[&str] = &[
    "graphic-discovery-context: kits/GDD/world/locale design-lens sources are not built on the graphic lane (document-local context only: rig state, animation clips, installed generator ids)",
    "assistant-provider: no AI provider is depended on by editor-application; agents act through the SDK/MCP/CodeMode/WebMCP surfaces with Agent ChangeSets instead",
];

/// Workspace diagnosis over the open document and this
/// session's books. Same shape as the native playground
/// snapshot except `scene` is the live-document summary
/// (there is no stored path or content revision here).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphicPlaygroundSnapshot {
    /// Live document summary: scene id/name/version, entity
    /// count and model revision. No stored path exists here.
    pub scene: Value,
    /// Model revision (`document_revision`) of the open doc.
    pub document_revision: String,
    /// Pending ChangeSet proposals in the session book.
    pub pending_changes: Vec<editor_model::PendingChangeSetSummary>,
    /// Experiments currently held (candidates in memory).
    pub experiments: Vec<crate::experiments::ExperimentSummary>,
    /// Annotations created through this session (ephemeral).
    pub annotations: Vec<editor_model::semantic_selection::Annotation>,
    /// Declared NOT_RUN/degraded surfaces
    /// ([`GRAPHIC_PLAYGROUND_NOT_RUN`]).
    pub not_run: Vec<String>,
}

fn scene_summary(doc: &editor_model::SceneDocument) -> Value {
    json!({
        "scene_id": doc.scene_id.as_str(),
        "name": doc.name.as_str(),
        "version": doc.version.as_str(),
        "entity_count": doc.entities.len(),
        "document_revision": document_revision(doc),
    })
}

fn validate_flow(flow: &GraphicPlaygroundFlow) -> Result<(), GraphicPlaygroundError> {
    // Same shape rules and messages as the native session.
    if flow.flow_id.is_empty() {
        return Err(GraphicPlaygroundError::InvalidFlow(
            "flow id must be non-empty".to_string(),
        ));
    }
    if flow.steps.is_empty() {
        return Err(GraphicPlaygroundError::InvalidFlow(format!(
            "flow '{}' must declare at least one step",
            flow.flow_id
        )));
    }
    Ok(())
}

/// One graphic-session playground session: the same three
/// shared books as the native session (ChangeSet proposals,
/// experiments, annotations), executed over the open
/// document. Held by the WASM composition root across calls
/// (GUI panel and WebMCP tools share one session, like the
/// native SDK persistent server shares one native session).
pub struct GraphicPlaygroundSession {
    change_sets: Arc<ChangeSetService>,
    experiments: ExperimentService,
    selections: SelectionService,
    store: Option<Arc<dyn crate::ports::project_store::ProjectStore>>,
    registry: Option<Arc<crate::extension::generator::GeneratorRegistry>>,
    #[allow(dead_code)]
    extensions: Option<crate::extension::ExtensionRegistry>,
    staged: Vec<PendingChangeSet>,
    consumed: Vec<String>,
}

impl std::fmt::Debug for GraphicPlaygroundSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GraphicPlaygroundSession")
            .field("pending_changes", &self.change_sets.list().len())
            .field("experiments", &self.experiments.list().len())
            .field("registry_hydrated", &self.registry.is_some())
            .field("staged", &self.staged.len())
            .field("consumed", &self.consumed.len())
            .finish_non_exhaustive()
    }
}

impl Default for GraphicPlaygroundSession {
    fn default() -> Self {
        Self::new()
    }
}

impl GraphicPlaygroundSession {
    /// A session with empty books and builtins-only generator
    /// hydration (no project store to install records from).
    pub fn new() -> Self {
        Self::with_store(None)
    }

    /// A session whose generator registry hydrates from
    /// `store` (the project's installed generators), exactly
    /// like the native session hydrates from its service
    /// store on the first experiment step.
    pub fn with_store(
        store: Option<Arc<dyn crate::ports::project_store::ProjectStore>>,
    ) -> Self {
        let change_sets = Arc::new(ChangeSetService::new());
        Self {
            experiments: ExperimentService::with_change_sets(Arc::clone(&change_sets)),
            change_sets,
            selections: SelectionService::new(),
            store,
            registry: None,
            extensions: None,
            staged: Vec::new(),
            consumed: Vec::new(),
        }
    }

    /// The shared ChangeSet book (preview/apply/reject ride
    /// these existing operations).
    pub fn change_sets(&self) -> &ChangeSetService {
        &self.change_sets
    }

    /// Drain proposals staged by publish/correction steps
    /// since the last drain. The bridge inserts each into the
    /// GUI pending book so the ChangeWorkbench shows them.
    pub fn take_staged(&mut self) -> Vec<PendingChangeSet> {
        std::mem::take(&mut self.staged)
    }

    /// Drain change-set ids applied/rejected by flow steps
    /// since the last drain. The bridge removes each from the
    /// GUI pending book.
    pub fn take_consumed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.consumed)
    }

    fn ensure_registry(
        &mut self,
    ) -> Result<Arc<crate::extension::generator::GeneratorRegistry>, GraphicPlaygroundError> {
        if self.registry.is_none() {
            self.refresh_registry()?;
        }
        Ok(Arc::clone(
            self.registry.as_ref().expect("registry hydrated above"),
        ))
    }

    /// Rebuild the registry from the project store (TASK-378):
    /// builtin native implementors plus every installed record
    /// currently persisted under `generators/`, replacing the
    /// cached registry. Discovery (`list_generators` /
    /// `describe_generator`) refreshes on every call — mirroring
    /// the native free functions, which hydrate per call — so a
    /// generator installed into the store after this session's
    /// first hydration becomes visible instead of the GUI
    /// "Reload generators" re-reading a stale empty cache.
    /// Builtins alone contribute no installed records: an
    /// implementor becomes listable only when its manifest is
    /// installed in the project store, on this lane exactly
    /// like the native `generator.list` lane.
    fn refresh_registry(
        &mut self,
    ) -> Result<Arc<crate::extension::generator::GeneratorRegistry>, GraphicPlaygroundError> {
        use crate::extension::generator::{GeneratorRegistry, hydrate_generators};
        let mut registry = GeneratorRegistry::with_builtins();
        let mut extensions = crate::extension::ExtensionRegistry::with_builtins();
        if let Some(store) = self.store.as_ref() {
            hydrate_generators(store.as_ref(), &mut registry, &mut extensions)?;
        }
        self.extensions = Some(extensions);
        self.registry = Some(Arc::new(registry));
        Ok(Arc::clone(
            self.registry.as_ref().expect("registry hydrated above"),
        ))
    }

    /// List the installed generators (TASK-368): summaries over
    /// the same registry [`Self::ensure_registry`] hydrates
    /// for experiment steps — one registry per session, never
    /// a second one. Mirrors the native
    /// `crate::extension::generator::list_generators` payload
    /// (`GeneratorSummary` verbatim); the core carries no
    /// human-readable description text, so none is invented
    /// here. Read-only discovery: on wasm32 the experiment
    /// *execution* stays typed `not_run` (see the snapshot's
    /// `graphic-experiment` entry), which does not affect
    /// listing/describing installed packages.
    pub fn list_generators(
        &mut self,
    ) -> Result<Vec<crate::extension::generator::GeneratorSummary>, GraphicPlaygroundError> {
        let registry = self.refresh_registry()?;
        Ok(registry
            .ids()
            .into_iter()
            .filter_map(|id| registry.get(&id))
            .map(|record| crate::extension::generator::GeneratorSummary::from(&record.manifest))
            .collect())
    }

    /// Describe one installed generator (TASK-368): the
    /// summary plus grants and the verbatim serializable
    /// `parameters_schema` (JSON Schema for the parameters
    /// object — `properties` carry each parameter's
    /// type/default, `required` its mandatory names), built
    /// through the same single `GeneratorDescription`
    /// projection of the installed record the native
    /// `describe_generator` uses (TASK-707). Absent ids are
    /// the typed `generator_not_found` error, never a phantom
    /// resolve.
    pub fn describe_generator(
        &mut self,
        id: &str,
    ) -> Result<crate::extension::generator::GeneratorDescription, GraphicPlaygroundError> {
        let registry = self.refresh_registry()?;
        let record = registry.get(id).cloned().ok_or_else(|| {
            GraphicPlaygroundError::Generator(
                crate::extension::generator::GeneratorError::NotFound(id.to_string()),
            )
        })?;
        Ok(crate::extension::generator::GeneratorDescription::from(
            &record,
        ))
    }

    /// Workspace diagnosis over the open `doc` and this
    /// session's books (read-only).
    pub fn snapshot_at(&self, doc: &editor_model::SceneDocument) -> GraphicPlaygroundSnapshot {
        let mut not_run: Vec<String> = GRAPHIC_PLAYGROUND_NOT_RUN
            .iter()
            .map(|s| s.to_string())
            .collect();
        #[cfg(target_arch = "wasm32")]
        not_run.push(
            "graphic-experiment: native generator execution (run_native watchdog thread + Instant deadlines in extension::generator) is unavailable on wasm32-unknown-unknown; run_experiment steps stop typed not_run on this lane — generation runs on the SDK/CLI/MCP native lane, proposals can be staged via the GUI ChangeWorkbench book instead"
                .to_string(),
        );
        GraphicPlaygroundSnapshot {
            scene: scene_summary(doc),
            document_revision: document_revision(doc),
            pending_changes: self.change_sets.list(),
            experiments: self.experiments.list(),
            annotations: self.selections.annotations(),
            not_run,
        }
    }

    /// Execute `flow` against the open document, delegating
    /// every step to its existing shared core (see module
    /// docs). A failed step stops the flow typed in the
    /// returned report; staged proposals stay queued for
    /// [`Self::take_staged`] either way.
    pub fn run_flow(
        &mut self,
        doc: &mut editor_model::SceneDocument,
        scene_label: &str,
        flow: &GraphicPlaygroundFlow,
        apply: &dyn ApplyCommandFn,
    ) -> Result<GraphicPlaygroundReport, GraphicPlaygroundError> {
        validate_flow(flow)?;
        let mut outcomes: Vec<GraphicStepOutcome> = Vec::with_capacity(flow.steps.len());
        let mut failure: Option<GraphicStepFailure> = None;
        for (index, step) in flow.steps.iter().enumerate() {
            match self.run_step(doc, step, apply) {
                Ok(detail) => outcomes.push(GraphicStepOutcome {
                    index,
                    kind: step.kind().to_string(),
                    status: "ok".to_string(),
                    detail,
                    failure: None,
                }),
                Err(error) => {
                    let step_failure = GraphicStepFailure {
                        index,
                        kind: step.kind().to_string(),
                        error: error.error_object(),
                    };
                    outcomes.push(GraphicStepOutcome {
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
        Ok(GraphicPlaygroundReport {
            flow_id: flow.flow_id.clone(),
            scene_path: scene_label.to_string(),
            completed: failure.is_none(),
            steps: outcomes,
            failure,
        })
    }

    fn run_step(
        &mut self,
        doc: &mut editor_model::SceneDocument,
        step: &GraphicPlaygroundStep,
        apply: &dyn ApplyCommandFn,
    ) -> Result<Value, GraphicPlaygroundError> {
        match step {
            GraphicPlaygroundStep::Discover { query } => self.run_discover(doc, query),
            GraphicPlaygroundStep::RunExperiment { spec } => self.run_experiment(doc, spec),
            GraphicPlaygroundStep::PublishVariant {
                experiment_id,
                variant_id,
                origin,
                actor,
                submitted_at_ms,
            } => self.run_publish(doc, experiment_id, variant_id, origin, actor, *submitted_at_ms),
            GraphicPlaygroundStep::PreviewChange { change_id } => {
                // TASK-786 AC4: declared scope + authorized route.
                let scope = self
                    .change_sets
                    .inspect(change_id)
                    .and_then(|cs| cs.declared_scope().ok())
                    .map(|s| serde_json::to_value(&s).expect("scope serializes"))
                    .unwrap_or(serde_json::Value::Null);
                let preview = self.change_sets.preview(doc, None, change_id, apply)?;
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
            GraphicPlaygroundStep::AnnotateEntity {
                entity_id,
                annotation_id,
                author,
                body,
                created_at_ms,
            } => {
                use editor_model::semantic_selection::{NewAnnotation, Selection, SemanticRef};
                let new_annotation = NewAnnotation {
                    id: StableId::new(annotation_id.as_str()),
                    intent: None,
                    selection: Selection::single(SemanticRef::for_entity(
                        doc,
                        StableId::new(entity_id.as_str()),
                    )),
                    author: author.clone(),
                    body: body.clone(),
                    created_at_ms: *created_at_ms,
                };
                let annotation = self.selections.annotate(doc, None, &new_annotation)?;
                Ok(serde_json::to_value(&annotation).expect("annotation serializes"))
            }
            GraphicPlaygroundStep::ApplyChange { change_id } => {
                // TASK-786 AC4: declared scope + authorized route.
                let scope = self
                    .change_sets
                    .inspect(change_id)
                    .and_then(|cs| cs.declared_scope().ok())
                    .map(|s| serde_json::to_value(&s).expect("scope serializes"))
                    .unwrap_or(serde_json::Value::Null);
                let applied = self.change_sets.apply(doc, None, change_id, apply)?;
                self.consumed.push(change_id.clone());
                Ok(json!({
                    "change_id": applied.change_id,
                    "base_revision": applied.base_revision,
                    "new_revision": applied.new_revision,
                    "diff": serde_json::to_value(&applied.diff).expect("diff serializes"),
                    "op_count": applied.ops.len(),
                    "apply_lane": "graphic-port-apply",
                    "scene": scene_summary(doc),
                    "scope": scope,
                    "capability": "change_set.apply",
                }))
            }
            GraphicPlaygroundStep::RejectChange { change_id } => {
                let rejected = self.change_sets.reject(change_id);
                if rejected {
                    self.consumed.push(change_id.clone());
                }
                Ok(json!({ "change_id": change_id, "rejected": rejected }))
            }
            GraphicPlaygroundStep::Playtest {
                replay,
                window_radius,
                propose_correction,
                now_ms,
            } => self.run_playtest(doc, replay, *window_radius, *propose_correction, *now_ms),
            GraphicPlaygroundStep::Snapshot => {
                let snapshot = self.snapshot_at(doc);
                Ok(serde_json::to_value(&snapshot).expect("snapshot serializes"))
            }
        }
    }

    fn run_discover(
        &mut self,
        doc: &editor_model::SceneDocument,
        query: &DiscoveryQuery,
    ) -> Result<Value, GraphicPlaygroundError> {
        use crate::design_lens::DesignLensContext;
        use crate::discovery::discover;
        // Hydrate so installed generator ids scope the
        // `assets` design lens honestly; builtins-only when
        // no store is attached.
        let generator_ids = self.ensure_registry()?.ids();
        let rig_state = doc.rig_studio();
        let scene_clips = doc.animation_clips();
        let empty_kits: Vec<crate::extension::kit::KitManifest> = Vec::new();
        let design_ctx = DesignLensContext {
            gdd_index: None,
            lab: None,
            rig: rig_state.as_ref(),
            scene_clips: &scene_clips,
            kits: &empty_kits,
            generator_ids: &generator_ids,
            world: None,
            locales: None,
        };
        let passports = editor_protocol::passports();
        let mut result = discover(doc, None, &design_ctx, query, &passports)?;
        result.notes.insert(
            0,
            "graphic discovery context: kits/GDD/world/locale design-lens sources NOT_RUN on the graphic lane (document-local context only)".to_string(),
        );
        Ok(serde_json::to_value(&result).expect("discovery result serializes"))
    }

    /// Experiment step on wasm32: generation executes
    /// native implementors through `run_native`, which
    /// spawns a watchdog thread and polls `Instant`
    /// deadlines — both unavailable on wasm32-unknown-unknown
    /// (the spawn traps). The step stops typed `not_run`
    /// before touching registry/token machinery; making the
    /// generator lane wasm-safe is generator-lane work
    /// (TASK-266), not GUI composition work.
    #[cfg(target_arch = "wasm32")]
    fn run_experiment(
        &mut self,
        _doc: &editor_model::SceneDocument,
        _spec: &ExperimentSpec,
    ) -> Result<Value, GraphicPlaygroundError> {
        Err(GraphicPlaygroundError::NotRun(
            "run_experiment NOT_RUN on the wasm32 graphic lane: native generator execution spawns a watchdog thread and uses Instant deadlines (extension::generator::run_native), unavailable on wasm32-unknown-unknown; generation runs on the SDK/CLI/MCP native lane".to_string(),
        ))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn run_experiment(
        &mut self,
        doc: &editor_model::SceneDocument,
        spec: &ExperimentSpec,
    ) -> Result<Value, GraphicPlaygroundError> {
        let registry = self.ensure_registry()?;
        let token =
            crate::extension::generator::CancellationToken::with_timeout(EXPERIMENT_TOKEN_TIMEOUT);
        let summary = self.experiments.run_experiment(&registry, doc, spec, &token)?;
        Ok(serde_json::to_value(&summary).expect("experiment summary serializes"))
    }

    fn run_publish(
        &mut self,
        doc: &editor_model::SceneDocument,
        experiment_id: &str,
        variant_id: &str,
        origin: &str,
        actor: &str,
        submitted_at_ms: u64,
    ) -> Result<Value, GraphicPlaygroundError> {
        let summary = self.experiments.publish_variant(
            doc,
            None,
            experiment_id,
            variant_id,
            origin,
            actor,
            submitted_at_ms,
        )?;
        // Mirror the staged proposal into the drain queue so
        // the bridge can insert it into the GUI pending book
        // (ChangeWorkbench composition). The summary id is
        // the book key.
        match self.change_sets.inspect(&summary.id) {
            Some(cs) => self.staged.push(cs),
            None => {
                return Err(GraphicPlaygroundError::Proposal(
                    ProposalError::UnknownChangeSet(summary.id),
                ));
            }
        }
        Ok(serde_json::to_value(&summary).expect("change-set summary serializes"))
    }

    /// Playtest step (TASK-369: cross-target). Verify the replay
    /// through the shared `crate::playtest` core — the reference
    /// Lab world by default — then, when `propose_correction`,
    /// diagnose a divergence causally against the live document
    /// (identity by `StableId`, never by name; the diagnosis is
    /// embedded in the detail so the panel visor renders facts /
    /// hypotheses / correction from real bridge data) and stage
    /// a supported correction (never applied here). Mirrors the
    /// native lane's `playground::run_playtest_step` detail
    /// shape exactly, so one flow JSON renders identically on
    /// both lanes.
    ///
    /// TASK-392 pure profile (`--no-default-features`): playback
    /// execution needs the Bevy runtime (`playtest-execution`
    /// feature); this step refuses typed `not_run` (the graphic
    /// lane's declared degraded outcome) instead of inventing a
    /// result — recorded-side inspection/diagnosis stay available
    /// via `crate::playtest`.
    #[cfg(not(feature = "playtest-execution"))]
    fn run_playtest(
        &mut self,
        _doc: &mut editor_model::SceneDocument,
        _replay_text: &str,
        _window_radius: Option<u64>,
        _propose_correction: bool,
        _now_ms: u64,
    ) -> Result<Value, GraphicPlaygroundError> {
        Err(crate::playtest::PlaytestError::new(
            editor_model::error_code::ErrorCode::NotRun,
            "playtest playback execution requires the `playtest-execution` feature \
             (Bevy gameplay runtime); recorded-side inspection remains available",
        )
        .into())
    }

    #[cfg(feature = "playtest-execution")]
    fn run_playtest(
        &mut self,
        doc: &mut editor_model::SceneDocument,
        replay_text: &str,
        window_radius: Option<u64>,
        propose_correction: bool,
        now_ms: u64,
    ) -> Result<Value, GraphicPlaygroundError> {
        use crate::playtest::{
            CorrectionOutcome, default_window_radius, diagnose_divergence, parse_replay_text,
            verify_replay, verify_replay_text,
        };
        let radius = window_radius.unwrap_or_else(default_window_radius);
        let mut detail = verify_replay_text(replay_text, radius)?;
        if !propose_correction {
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
                let diagnosis = diagnose_divergence(doc, &report, now_ms)?;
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
                            self.change_sets.propose(doc, None, cs)?;
                            self.staged.push(cs.clone());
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
                                .iter()
                                .map(|id| id.as_str())
                                .collect::<Vec<_>>(),
                        });
                    }
                }
            }
        }
        Ok(detail)
    }
}
