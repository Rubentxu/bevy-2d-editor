//! Isolated experiments and parametrized variants (TASK-250, PG04).
//!
//! ## One composition, ephemeral candidates, one publish path
//!
//! An experiment composes *existing* installed generators
//! ([`crate::extension::generator`]) into temporary variants:
//! each [`VariantSpec`] is an ordered list of generator steps
//! (generator id, mandatory seed, parameters), executed through
//! the one [`execute_candidate`] core — the same entry point the
//! C02 publication path uses, minus publication. Candidates are
//! held **in memory only** by this service: no project-store
//! entries, no C02 derivatives and no parallel experiment registry
//! are created while experimenting (the parent constraint for
//! this task: the ChangeSet book suffices). The base document is
//! borrowed immutably on every path — running, publishing and
//! cancelling an experiment cannot write to it, by construction
//! (the signatures take `&SceneDocument`, never `&mut`).
//!
//! Publishing the selected variant goes through the TASK-248
//! ChangeSet contract and nothing else: [`ExperimentService::publish_variant`]
//! converts the variant's candidate bytes into typed
//! [`Command`] ops, stamps the base revision observed when the
//! experiment ran, and proposes the [`PendingChangeSet`] into the
//! service's [`ChangeSetService`] book. Preview/apply/reject/undo
//! are that service's existing operations — there is no second
//! publish path here, and this module never applies a variant to
//! a document itself.
//!
//! ## Candidate → ops adapter (fail-closed)
//!
//! Generator candidates are arbitrary bytes; the publish adapter
//! accepts exactly two JSON shapes and rejects everything else
//! typed ([`ExperimentError::CandidateNotPublishable`]):
//!
//! - an object with an `"ops"` array whose elements each parse as
//!   a typed [`Command`], or
//! - a scene-fragment object with an `"entities"` array (the
//!   shipped platformer generator's shape) whose entities each
//!   carry `id`/`name`/`components`, mapped to
//!   [`Command::CreateEntity`]. Entity ids colliding with the
//!   base document or duplicated inside the candidate are
//!   rejected before any proposal exists.
//!
//! A candidate that is neither shape stays experiment-only: it
//! can still be inspected and compared by fingerprint, but it can
//! never reach a document through this module.
//!
//! ## Reproducibility, budgets, cancellation
//!
//! A variant fingerprint is the SHA-256 of the canonical JSON of
//! its steps (generator id, version, seed, *effective* parameters
//! after schema defaults, and the candidate hash each step
//! produced). When the composed generators are deterministic,
//! the same spec yields the same fingerprint and the same
//! candidate hashes on every run — the integration tests prove
//! this for three variants and prove that a different seed
//! diverges. Parameters are bounded twice: each step's parameters
//! are validated against the generator's declared schema before
//! anything executes (inside `execute_candidate`), and the
//! experiment budget caps variant/step counts and the total
//! candidate bytes retained. Cancellation is the shared
//! cooperative [`CancellationToken`], checked between steps
//! **and propagated into the active step** (TASK-266): the
//! experiment's token reaches the generator core, so firing
//! it during a generation signals the cooperative native
//! implementor through its own token and kills a sandbox
//! harness child, and the run returns promptly storing
//! nothing. [`ExperimentService::cancel`] drops the retained
//! candidates and rejects the variant's proposal if one is
//! still pending — it takes no document, so cancelling cannot
//! alter the base either. Limit, stated honestly: a native
//! implementor that ignores its token still runs until its
//! own manifest budget abandons it (its result is dropped,
//! never stored); the caller is unblocked promptly either
//! way.
//!
//! ## Untrusted code: OpenSandbox only, never the host
//!
//! Native-class generators are trusted in-process implementors
//! (host code registered by the host, like any Bevy system).
//! Sandbox-class generators — the untrusted class — reach
//! execution exclusively through [`execute_candidate`]'s sandbox
//! lane ([`sandbox::run_sandbox_artifact`]): one fresh
//! OpenSandbox sandbox per step, destroyed by the harness on
//! every path, artifact channel with typed receipt, and
//! fail-closed [`GeneratorError::SandboxUnavailable`] when no
//! provider is configured/reachable. This module adds no host
//! execution path of its own: without an effective provider a
//! sandbox step fails typed, the whole run is discarded, and
//! nothing falls back to running the script on the host.
//!
//! ## Typed composition (TASK-265)
//!
//! A step may declare typed inputs: references to artifacts
//! produced by earlier steps of the same variant
//! ([`StepInputRef`]: producer `step_id`, expected artifact
//! `kind`, optional SHA-256 pin). Kinds come from the
//! generators' manifests (`output_kind`, defaulting to
//! `"generator-candidate"`; a consumer may declare the
//! single `input_kind` it accepts). Composition is checked
//! twice, always before the consumer executes: a pre-flight
//! pass over the whole spec (references exist and point
//! backwards, producer/consumer kinds agree, a declared
//! consumer input is present) and a resolution pass at run
//! time (the producer candidate actually produced in this
//! run matches the expected kind and pin). Violations fail
//! typed ([`ExperimentError::IncompatibleInput`], code
//! `incompatible_input`) and store nothing. Resolved
//! producer bytes are handed to the consumer through
//! `execute_candidate_with_inputs_and_token` — the same
//! `execute_candidate` core, no second engine — so the
//! chain rig → studio → motion genuinely consumes data:
//! change an upstream seed/parameter and the composite
//! changes. Typed consumption is native-lane only: a
//! sandbox step handed inputs fails typed
//! (`sandbox_composition_unsupported`) before any sandbox
//! starts. Publication of a typed variant converts only
//! its final step's candidate to ChangeSet ops —
//! intermediate artifacts are inputs, not document edits —
//! still exclusively through the TASK-248 book.
//!
//! ## Session budget, retention and concurrency (TASK-266)
//!
//! The per-experiment budget above bounds one run; a
//! [`SessionBudget`] additionally bounds what the **service**
//! retains across runs: total retained experiments, variants
//! and candidate bytes, accumulated measured run wall-clock
//! (finite by default, [`DEFAULT_MAX_ACCUMULATED_RUN_MS`]
//! — TASK-311; `0` = unlimited only when a caller explicitly
//! builds the budget that way — real `Instant` deltas of
//! executed runs, no telemetry invented), concurrent runs,
//! and a retention TTL. A run that would exceed the session caps is rejected
//! typed ([`ExperimentError::SessionBudgetExceeded`] /
//! [`ExperimentError::TooManyConcurrentRuns`]) **before any
//! step executes**; byte admission reserves against each
//! step's manifest `max_output_bytes` (a worst-case upper
//! bound — actual candidates are smaller), and the store
//! re-checks the caps under the lock so concurrent runs
//! cannot jointly overshoot. Retained runs older than the
//! TTL expire ([`ExperimentService::prune_expired`], run
//! lazily on every entry point) and their bytes are dropped,
//! freeing budget — except a run whose published ChangeSet
//! is still pending in the book, which expiry never touches
//! until the proposal is applied or rejected there.
//!
//! ## Surfaces and NOT_RUN
//!
//! The core is reached through this SDK service;
//! publication/preview/apply ride the existing ChangeSet surfaces
//! (`ChangeSetService`, `SceneService::{preview,apply}_change_set_at`,
//! CLI `change-set-preview/apply/reject`) unchanged.
//! **NOT_RUN**: GUI/WebMCP experiment controls and MCP tools (no
//! bridge handler is wired; the composition/execution here is
//! in-process SDK state), and real-provider OpenSandbox variant
//! generation in the always-run tests (declared `#[ignore]`
//! there, needs the local server from
//! `docs/code-mode-opensandbox.md`; the fail-closed lane is
//! always-run).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use editor_model::PendingChangeSet;
use editor_model::PendingChangeSetSummary;
use editor_model::SceneDocument;
use editor_model::command::Command;
use editor_model::component::ComponentInstance;
use editor_model::ids::StableId;
use editor_model::revision::revision_of_bytes;
use editor_model::scene_asset_catalog::SceneAssetCatalog;
use editor_model::semantic_selection::{ObservedRevision, document_revision};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::changeset_service::ChangeSetService;
use crate::extension::generator::{
    CancellationToken, GeneratorError, GeneratorRegistry, ResolvedInputArtifact, TypedArtifactRef,
    execute_candidate_with_inputs_and_token, sandbox, validate_and_apply_defaults,
};

/// Hard defaults for an experiment budget when the caller does
/// not declare one.
pub const DEFAULT_MAX_VARIANTS: usize = 16;
/// Default cap on steps per variant.
pub const DEFAULT_MAX_STEPS_PER_VARIANT: usize = 8;
/// Default cap on total retained candidate bytes per experiment.
pub const DEFAULT_MAX_TOTAL_OUTPUT_BYTES: usize = 4 * 1024 * 1024;
/// Default cap on experiments retained by one service (TASK-266).
pub const DEFAULT_MAX_RETAINED_EXPERIMENTS: usize = 32;
/// Default cap on variants retained across all experiments.
pub const DEFAULT_MAX_RETAINED_VARIANTS: usize = 128;
/// Default cap on candidate bytes retained across all experiments.
pub const DEFAULT_MAX_RETAINED_BYTES: usize = 32 * 1024 * 1024;
/// Default cap on simultaneously executing runs.
pub const DEFAULT_MAX_CONCURRENT_RUNS: usize = 2;
/// Default accumulated run wall-clock cap (TASK-311): finite
/// by default, so a fresh session bounds total generation
/// time even when every single run fits its own manifest
/// budget — the audit finding was this cap existing (since
/// TASK-266) yet defaulting to disabled. Sized against the
/// retained capacity above, not below it: filling all
/// [`DEFAULT_MAX_RETAINED_VARIANTS`] retained variants with
/// one step each burning the shipped native generators'
/// 2_000 ms manifest timeout would take 256 s, so 300 s
/// (5 min) admits that fill-the-session run pattern with
/// margin while still refusing new runs after, e.g., 150
/// full-timeout native steps or 30 full-timeout 10 s sandbox
/// steps. Typical generations finish far below their
/// manifest timeouts, so the cap binds only on repeated or
/// systematically timeout-burning runs. `0` still means
/// unlimited, but only as an explicit opt-out when a caller
/// builds the budget by hand (or spells `0` in serialized
/// form); sessions that never state the cap inherit this
/// finite value.
pub const DEFAULT_MAX_ACCUMULATED_RUN_MS: u64 = 300_000;
/// Default retention TTL for stored runs (1 hour); `0` never expires.
pub const DEFAULT_RETENTION_MS: u64 = 3_600_000;

/// One generator invocation inside a variant: an installed
/// generator, its mandatory seed and its (schema-bounded)
/// parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneratorStepSpec {
    /// Installed generator id.
    pub generator_id: String,
    /// Mandatory seed (typed `u64`, so a seedless step cannot be
    /// expressed; schema validation still happens at run time).
    pub seed: u64,
    /// Parameters to validate against the generator's schema.
    pub parameters: Value,
    /// Explicit step identity other steps reference. Empty
    /// means the positional id `step-{index}` (0-based), which
    /// keeps pre-composition specs serializing unchanged in
    /// meaning.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub step_id: String,
    /// Typed inputs (TASK-265): artifacts this step consumes
    /// from earlier steps of the same variant. Empty for a
    /// standalone step (the TASK-250 shape).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<StepInputRef>,
}

/// One typed input reference (TASK-265): names the producer
/// step whose candidate this step consumes, the artifact
/// kind it expects, and optionally the exact SHA-256 the
/// producer candidate must have produced in this run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepInputRef {
    /// Producer step id (explicit `step_id`, or the positional
    /// `step-{index}` of a step that declares none). Must name
    /// a strictly earlier step of the same variant.
    pub step_id: String,
    /// Expected artifact kind: the producer's effective
    /// output kind and, when the consumer declares one, its
    /// `input_kind`. Mismatches fail typed before the
    /// consumer executes.
    pub kind: String,
    /// Optional SHA-256 pin (64 lowercase hex) the produced
    /// candidate must match. A pin authored against a golden
    /// run turns upstream drift into a typed incompatibility
    /// instead of a silently different composite.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256_hex: Option<String>,
}

/// One experiment variant: an ordered composition of generator
/// steps producing one temporary candidate set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VariantSpec {
    /// Variant identifier, unique inside the experiment.
    pub variant_id: String,
    /// Generator steps, executed in order.
    pub steps: Vec<GeneratorStepSpec>,
}

/// Bounded resources one experiment may retain: variant count,
/// steps per variant and total candidate bytes. The per-step
/// wall-clock/output budgets stay the generators' declared
/// manifest budgets, enforced inside `execute_candidate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperimentBudget {
    /// Maximum variants in one experiment (≥ 1).
    pub max_variants: usize,
    /// Maximum steps in one variant (≥ 1).
    pub max_steps_per_variant: usize,
    /// Maximum total candidate bytes retained (≥ 1).
    pub max_total_output_bytes: usize,
}

impl Default for ExperimentBudget {
    fn default() -> Self {
        Self {
            max_variants: DEFAULT_MAX_VARIANTS,
            max_steps_per_variant: DEFAULT_MAX_STEPS_PER_VARIANT,
            max_total_output_bytes: DEFAULT_MAX_TOTAL_OUTPUT_BYTES,
        }
    }
}

/// Service-level budget (TASK-266): bounds what one
/// [`ExperimentService`] retains and executes across runs, on
/// top of the per-experiment [`ExperimentBudget`]. Caps are
/// admission checks — a run that would exceed them is rejected
/// typed before any step executes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionBudget {
    /// Maximum experiments retained at once (≥ 1).
    pub max_retained_experiments: usize,
    /// Maximum variants retained across all experiments (≥ 1).
    pub max_retained_variants: usize,
    /// Maximum candidate bytes retained across all experiments
    /// (≥ 1). Admission reserves worst-case bytes from each
    /// step's manifest cap; stored bytes are re-checked at
    /// insert time.
    pub max_retained_bytes: usize,
    /// Maximum runs executing at the same time (≥ 1).
    pub max_concurrent_runs: usize,
    /// Maximum accumulated measured run wall-clock across the
    /// service's lifetime, in milliseconds. Finite by default
    /// ([`DEFAULT_MAX_ACCUMULATED_RUN_MS`], TASK-311); `0` =
    /// unlimited only when explicitly requested.
    #[serde(default = "default_max_accumulated_run_ms")]
    pub max_accumulated_run_ms: u64,
    /// Retention TTL of a stored run in milliseconds; older
    /// runs expire and free their budget (a run with a still
    /// pending published ChangeSet is exempt until the book
    /// resolves it). `0` = never expire.
    #[serde(default = "default_retention_ms")]
    pub retention_ms: u64,
}

fn default_retention_ms() -> u64 {
    DEFAULT_RETENTION_MS
}

fn default_max_accumulated_run_ms() -> u64 {
    DEFAULT_MAX_ACCUMULATED_RUN_MS
}

impl Default for SessionBudget {
    fn default() -> Self {
        Self {
            max_retained_experiments: DEFAULT_MAX_RETAINED_EXPERIMENTS,
            max_retained_variants: DEFAULT_MAX_RETAINED_VARIANTS,
            max_retained_bytes: DEFAULT_MAX_RETAINED_BYTES,
            max_concurrent_runs: DEFAULT_MAX_CONCURRENT_RUNS,
            max_accumulated_run_ms: DEFAULT_MAX_ACCUMULATED_RUN_MS,
            retention_ms: DEFAULT_RETENTION_MS,
        }
    }
}

impl SessionBudget {
    /// Structural validation: the four caps must be at least 1
    /// (the time/retention dimensions use `0` as "unlimited" /
    /// "never expire" and are always structurally valid).
    pub fn validate(&self) -> Result<(), ExperimentError> {
        if self.max_retained_experiments == 0
            || self.max_retained_variants == 0
            || self.max_retained_bytes == 0
            || self.max_concurrent_runs == 0
        {
            return Err(invalid_spec(
                "session budget caps (experiments/variants/bytes/concurrent) must all be at least 1",
            ));
        }
        Ok(())
    }
}

/// Live accounting of one service against its [`SessionBudget`]
/// (TASK-266). Reading usage lazily expires runs past the TTL
/// first, so the numbers always describe what is retained now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionUsage {
    /// Experiments currently retained.
    pub retained_experiments: usize,
    /// Variants currently retained across those experiments.
    pub retained_variants: usize,
    /// Candidate bytes currently retained.
    pub retained_bytes: usize,
    /// Accumulated measured run wall-clock, milliseconds.
    pub accumulated_run_ms: u64,
    /// Runs executing right now.
    pub active_runs: usize,
    /// Budget this usage is measured against.
    pub budget: SessionBudget,
}

/// What one expiry pass dropped (TASK-266).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpireOutcome {
    /// Experiments removed.
    pub expired_experiments: usize,
    /// Variants dropped with them.
    pub freed_variants: usize,
    /// Candidate bytes freed with them.
    pub freed_bytes: usize,
}

/// A complete experiment request: an id, the variants to generate
/// and the budget bounding them. Pure data — validating and
/// running it mutates no document and stores nothing until every
/// step succeeded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExperimentSpec {
    /// Experiment identifier, unique in the service book.
    pub experiment_id: String,
    /// Variants to generate (same order on every re-run).
    #[serde(default)]
    pub budget: ExperimentBudget,
    /// Variants to generate, in order.
    pub variants: Vec<VariantSpec>,
}

/// Public summary of one executed step: attribution and hashes,
/// never the candidate bytes themselves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepSummary {
    /// Generator that produced the candidate.
    pub generator_id: String,
    /// Generator version that produced it.
    pub version: String,
    /// Seed used.
    pub seed: u64,
    /// SHA-256 of the canonical effective-parameters JSON.
    pub parameters_sha256_hex: String,
    /// Candidate bytes' SHA-256 hex.
    pub candidate_sha256_hex: String,
    /// Effective step identity (explicit or positional).
    pub step_id: String,
    /// Effective typed output kind of the candidate.
    pub output_kind: String,
    /// Typed references this step consumed, resolved against
    /// the candidates earlier steps actually produced.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub input_refs: Vec<TypedArtifactRef>,
    /// Candidate size in bytes.
    pub size_bytes: usize,
    /// Validated sandbox artifact receipt; `None` for the
    /// trusted native class.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_receipt: Option<sandbox::ArtifactReceipt>,
}

/// Public summary of one generated variant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariantSummary {
    /// Variant identifier from the spec.
    pub variant_id: String,
    /// SHA-256 fingerprint over the canonical step tuples
    /// (generator, version, seed, effective parameters,
    /// candidate hash). Equal specs over deterministic
    /// generators fingerprint equal; any divergence — different
    /// seed, different parameters, non-deterministic candidate —
    /// fingerprints differently.
    pub fingerprint_sha256_hex: String,
    /// Executed steps, in spec order.
    pub steps: Vec<StepSummary>,
}

/// Public summary of one experiment held by the service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExperimentSummary {
    /// Experiment identifier.
    pub experiment_id: String,
    /// Base document revision observed when the experiment ran;
    /// the published variant's ChangeSet is stamped with it, so a
    /// base that moved since conflicts typed at propose/apply.
    pub base_revision: String,
    /// Generated variants, in spec order.
    pub variants: Vec<VariantSummary>,
    /// ChangeSet id of the published variant while it is still
    /// pending in the ChangeSet book; `None` before publication
    /// (and after the proposal was applied or rejected through
    /// the book — inspect the book for the live truth).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_change_id: Option<String>,
}

/// Outcome of cancelling an experiment: exactly what was dropped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelOutcome {
    /// Experiment that was cancelled.
    pub experiment_id: String,
    /// Variant candidates dropped with the experiment.
    pub dropped_variants: usize,
    /// Pending ChangeSet rejected as part of the cancellation,
    /// when the selected variant had been published but not yet
    /// applied. Rejection never alters the base document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rejected_change_id: Option<String>,
}

/// Experiment failures. Generator and proposal failures forward
/// verbatim (their codes/messages ride [`Self::error_object`]);
/// budget/cancellation/spec failures are experiment-local.
#[derive(Debug, thiserror::Error)]
pub enum ExperimentError {
    /// The spec itself is malformed (empty/duplicate ids, empty
    /// compositions, zero budget caps). Nothing executed.
    #[error("invalid experiment spec: {0}")]
    InvalidSpec(String),
    /// The experiment budget (variant/step/byte caps) would be
    /// exceeded. The partial run was discarded; nothing stored.
    #[error("experiment budget exceeded: {0}")]
    BudgetExceeded(String),
    /// The service-level session budget (TASK-266) would be
    /// exceeded: retained experiments/variants/bytes, or the
    /// accumulated measured run wall-clock, plus this run's
    /// admission, crosses a cap. Rejected **before any step
    /// executes** on the admission path; the store-time
    /// re-check discards the run without storing if a
    /// concurrent run filled the budget meanwhile.
    #[error(
        "session budget exceeded for experiment '{experiment}': {dimension} current {current}, requested {requested}, limit {limit}"
    )]
    SessionBudgetExceeded {
        /// Experiment that was refused admission.
        experiment: String,
        /// Budget dimension: `experiments`, `variants`,
        /// `bytes` or `accumulated_run_ms`.
        dimension: String,
        /// Cap for that dimension.
        limit: usize,
        /// Usage already retained when admission was checked.
        current: usize,
        /// Admission this run asked for (`0` for the time
        /// dimension: the accumulated total already reached
        /// the cap before the run started).
        requested: usize,
    },
    /// The service already has the maximum number of runs
    /// executing (TASK-266). The run was rejected without
    /// executing any step; retry once a slot frees.
    #[error(
        "too many concurrent experiment runs for '{experiment}': {active} active, limit {limit}"
    )]
    TooManyConcurrentRuns {
        /// Experiment that was refused a concurrency slot.
        experiment: String,
        /// Concurrency cap.
        limit: usize,
        /// Runs active when admission was checked.
        active: usize,
    },
    /// The cooperative cancellation token fired (between
    /// steps, or propagated into the active step, TASK-266).
    /// The partial run was discarded; nothing stored, and no
    /// further step (native or sandbox) was started.
    #[error("experiment '{experiment_id}' cancelled")]
    Cancelled {
        /// Experiment that was cancelled.
        experiment_id: String,
    },
    /// No experiment with that id is held by the service.
    #[error("unknown experiment '{0}'")]
    UnknownExperiment(String),
    /// An experiment with that id is already held.
    #[error("duplicate experiment '{0}'")]
    DuplicateExperiment(String),
    /// The experiment holds no variant with that id.
    #[error("unknown variant '{variant}' in experiment '{experiment}'")]
    UnknownVariant {
        /// Experiment that was queried.
        experiment: String,
        /// Variant id that does not exist.
        variant: String,
    },
    /// A variant was already published and its proposal is still
    /// pending; publish it is applied/rejected/cancelled first.
    #[error("experiment '{experiment}' already has a pending published variant '{change_id}'")]
    VariantAlreadyPublished {
        /// Experiment that already published.
        experiment: String,
        /// Pending ChangeSet id.
        change_id: String,
    },
    /// The variant's candidate bytes are neither a typed ops list
    /// nor an entities fragment (or collide with the base), so
    /// they cannot become a ChangeSet. The variant stays
    /// inspectable; nothing was proposed.
    #[error("variant '{variant}' is not publishable via ChangeSet: {reason}")]
    CandidateNotPublishable {
        /// Variant that cannot be published.
        variant: String,
        /// Why the candidate cannot become typed ops.
        reason: String,
    },
    /// A typed composition edge is incompatible (TASK-265):
    /// the referenced producer's artifact kind (or pinned
    /// hash) does not match what the consumer step declared,
    /// or a consumer declaring an `input_kind` was given no
    /// input. Detected in pre-flight or at resolution — in
    /// both cases *before* the consumer step executes, and
    /// the whole run is discarded.
    #[error(
        "incompatible typed input for step '{step}' in variant '{variant}' of experiment '{experiment}': expected {expected_kind}, actual {actual_kind} ({reason})"
    )]
    IncompatibleInput {
        /// Experiment that was running.
        experiment: String,
        /// Variant containing the consumer step.
        variant: String,
        /// Consumer step id.
        step: String,
        /// Kind (or pin) the consumer declared.
        expected_kind: String,
        /// Kind (or hash) the producer actually presents.
        actual_kind: String,
        /// Why the edge is incompatible.
        reason: String,
    },
    /// Generator execution/validation failure, verbatim.
    #[error(transparent)]
    Generator(#[from] GeneratorError),
    /// ChangeSet proposal failure, verbatim.
    #[error(transparent)]
    Proposal(#[from] editor_model::ProposalError),
}

impl ExperimentError {
    /// Stable machine-readable code shared by every surface.
    pub fn code(&self) -> &'static str {
        match self {
            ExperimentError::InvalidSpec(_) => "invalid_spec",
            ExperimentError::BudgetExceeded(_) => "budget_exceeded",
            ExperimentError::SessionBudgetExceeded { .. } => "session_budget_exceeded",
            ExperimentError::TooManyConcurrentRuns { .. } => "too_many_concurrent_runs",
            ExperimentError::Cancelled { .. } => "cancelled",
            ExperimentError::UnknownExperiment(_) => "unknown_experiment",
            ExperimentError::DuplicateExperiment(_) => "duplicate_experiment",
            ExperimentError::UnknownVariant { .. } => "unknown_variant",
            ExperimentError::VariantAlreadyPublished { .. } => "variant_already_published",
            ExperimentError::CandidateNotPublishable { .. } => "candidate_not_publishable",
            ExperimentError::IncompatibleInput { .. } => "incompatible_input",
            ExperimentError::Generator(e) => generator_error_code(e),
            ExperimentError::Proposal(e) => e.code(),
        }
    }

    /// Human-readable message, identical on every surface.
    pub fn message(&self) -> String {
        match self {
            ExperimentError::Generator(e) => e.to_string(),
            ExperimentError::Proposal(e) => e.message(),
            other => other.to_string(),
        }
    }

    /// The shared `error` object: `{code, message}` plus typed
    /// detail fields. Generator/proposal failures forward their
    /// own shape (proposal) or a `generator` detail (generator).
    pub fn error_object(&self) -> Value {
        match self {
            ExperimentError::Proposal(e) => return e.error_object(),
            _ => {}
        }
        let mut error = json!({ "code": self.code(), "message": self.message() });
        match self {
            ExperimentError::SessionBudgetExceeded {
                experiment,
                dimension,
                limit,
                current,
                requested,
            } => {
                error["experiment"] = json!(experiment);
                error["dimension"] = json!(dimension);
                error["limit"] = json!(limit);
                error["current"] = json!(current);
                error["requested"] = json!(requested);
            }
            ExperimentError::TooManyConcurrentRuns {
                experiment,
                limit,
                active,
            } => {
                error["experiment"] = json!(experiment);
                error["limit"] = json!(limit);
                error["active"] = json!(active);
            }
            ExperimentError::Cancelled { experiment_id } => {
                error["experiment"] = json!(experiment_id);
            }
            ExperimentError::UnknownExperiment(id) | ExperimentError::DuplicateExperiment(id) => {
                error["experiment"] = json!(id);
            }
            ExperimentError::UnknownVariant {
                experiment,
                variant,
            } => {
                error["experiment"] = json!(experiment);
                error["variant"] = json!(variant);
            }
            ExperimentError::VariantAlreadyPublished {
                experiment,
                change_id,
            } => {
                error["experiment"] = json!(experiment);
                error["change_id"] = json!(change_id);
            }
            ExperimentError::CandidateNotPublishable { variant, reason } => {
                error["variant"] = json!(variant);
                error["reason"] = json!(reason);
            }
            ExperimentError::IncompatibleInput {
                experiment,
                variant,
                step,
                expected_kind,
                actual_kind,
                reason,
            } => {
                error["experiment"] = json!(experiment);
                error["variant"] = json!(variant);
                error["step"] = json!(step);
                error["expected_kind"] = json!(expected_kind);
                error["actual_kind"] = json!(actual_kind);
                error["reason"] = json!(reason);
            }
            ExperimentError::Generator(e) => {
                error["generator_error"] = json!(e.to_string());
            }
            _ => {}
        }
        error
    }
}

fn generator_error_code(error: &GeneratorError) -> &'static str {
    match error {
        GeneratorError::InvalidManifest(_) => "invalid_manifest",
        GeneratorError::Incompatible(_) => "incompatible_generator",
        GeneratorError::DuplicateId(_) => "duplicate_generator",
        GeneratorError::NotFound(_) => "generator_not_found",
        GeneratorError::PermissionDenied(_) => "permission_denied",
        GeneratorError::InvalidParameter { .. } => "invalid_parameter",
        GeneratorError::MissingSeed { .. } => "missing_seed",
        GeneratorError::BudgetExceeded { .. } => "budget_exceeded",
        GeneratorError::NativeEntryNotRegistered(_) => "native_entry_not_registered",
        GeneratorError::SandboxUnavailable(_) => "sandbox_unavailable",
        GeneratorError::NetworkUnsupported { .. } => "network_unsupported",
        GeneratorError::CandidateTransport(_) => "candidate_transport",
        GeneratorError::ArtifactValidation(_) => "artifact_validation",
        GeneratorError::GeneratorFailed(_) => "generator_failed",
        GeneratorError::DerivativeRecipeMismatch { .. } => "derivative_recipe_mismatch",
        GeneratorError::Store(_) => "generator_store_error",
        GeneratorError::Recipe(_) => "recipe_error",
        GeneratorError::SandboxCompositionUnsupported { .. } => "sandbox_composition_unsupported",
    }
}

fn invalid_spec(reason: impl Into<String>) -> ExperimentError {
    ExperimentError::InvalidSpec(reason.into())
}

fn validate_spec(spec: &ExperimentSpec) -> Result<(), ExperimentError> {
    if spec.experiment_id.is_empty() {
        return Err(invalid_spec("experiment id must be non-empty"));
    }
    if spec.budget.max_variants == 0
        || spec.budget.max_steps_per_variant == 0
        || spec.budget.max_total_output_bytes == 0
    {
        return Err(invalid_spec(
            "experiment budget caps must all be at least 1",
        ));
    }
    if spec.variants.is_empty() {
        return Err(invalid_spec("experiment must declare at least one variant"));
    }
    if spec.variants.len() > spec.budget.max_variants {
        return Err(ExperimentError::BudgetExceeded(format!(
            "experiment '{}' declares {} variants, over max_variants {}",
            spec.experiment_id,
            spec.variants.len(),
            spec.budget.max_variants
        )));
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for variant in &spec.variants {
        if variant.variant_id.is_empty() {
            return Err(invalid_spec("variant id must be non-empty"));
        }
        if !seen.insert(variant.variant_id.as_str()) {
            return Err(invalid_spec(format!(
                "duplicate variant id '{}'",
                variant.variant_id
            )));
        }
        if variant.steps.is_empty() {
            return Err(invalid_spec(format!(
                "variant '{}' must declare at least one generator step",
                variant.variant_id
            )));
        }
        if variant.steps.len() > spec.budget.max_steps_per_variant {
            return Err(ExperimentError::BudgetExceeded(format!(
                "variant '{}' declares {} steps, over max_steps_per_variant {}",
                variant.variant_id,
                variant.steps.len(),
                spec.budget.max_steps_per_variant
            )));
        }
        let mut step_ids: BTreeSet<String> = BTreeSet::new();
        for (index, step) in variant.steps.iter().enumerate() {
            if step.generator_id.is_empty() {
                return Err(invalid_spec(format!(
                    "variant '{}' has a step with an empty generator id",
                    variant.variant_id
                )));
            }
            let step_id = effective_step_id(step, index);
            if !step_ids.insert(step_id.clone()) {
                return Err(invalid_spec(format!(
                    "variant '{}' declares step id '{step_id}' twice",
                    variant.variant_id
                )));
            }
            let mut seen_refs: BTreeSet<&str> = BTreeSet::new();
            for input_ref in &step.inputs {
                if input_ref.step_id.is_empty() {
                    return Err(invalid_spec(format!(
                        "variant '{}' step '{step_id}' has an input reference with an empty step id",
                        variant.variant_id
                    )));
                }
                if input_ref.kind.is_empty()
                    || input_ref
                        .kind
                        .chars()
                        .any(|c| c.is_whitespace() || c.is_control())
                {
                    return Err(invalid_spec(format!(
                        "variant '{}' step '{step_id}' input from '{}' has an invalid artifact kind '{}'",
                        variant.variant_id, input_ref.step_id, input_ref.kind
                    )));
                }
                if let Some(pin) = &input_ref.sha256_hex {
                    let well_formed = pin.len() == 64
                        && pin
                            .chars()
                            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase());
                    if !well_formed {
                        return Err(invalid_spec(format!(
                            "variant '{}' step '{step_id}' input pin must be 64 lowercase hex chars, got '{pin}'",
                            variant.variant_id
                        )));
                    }
                }
                if !seen_refs.insert(input_ref.step_id.as_str()) {
                    return Err(invalid_spec(format!(
                        "variant '{}' step '{step_id}' references step '{}' twice",
                        variant.variant_id, input_ref.step_id
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Effective identity of a step: its explicit `step_id`, or
/// the positional `step-{index}` (0-based) when it declares
/// none — so a reference can name either spelling.
fn effective_step_id(step: &GeneratorStepSpec, index: usize) -> String {
    if step.step_id.is_empty() {
        format!("step-{index}")
    } else {
        step.step_id.clone()
    }
}

/// Pre-flight typed-composition check (TASK-265), run before
/// any step of any variant executes: every declared input
/// must reference a strictly earlier step of the same
/// variant, the producer's effective output kind must equal
/// the referenced kind, and a consumer whose manifest
/// declares an `input_kind` must declare exactly that input.
/// Unknown generators surface as the same typed
/// [`GeneratorError::NotFound`] the execution loop raises.
fn validate_composition(
    registry: &GeneratorRegistry,
    spec: &ExperimentSpec,
) -> Result<(), ExperimentError> {
    let incompatible = |variant: &str,
                        step: &str,
                        expected: String,
                        actual: String,
                        reason: String|
     -> ExperimentError {
        ExperimentError::IncompatibleInput {
            experiment: spec.experiment_id.clone(),
            variant: variant.to_string(),
            step: step.to_string(),
            expected_kind: expected,
            actual_kind: actual,
            reason,
        }
    };
    for variant in &spec.variants {
        // (effective output kind, declared input kind) per step.
        let records: Vec<(String, Option<String>)> = variant
            .steps
            .iter()
            .map(|step| {
                let record = registry.get(&step.generator_id).ok_or_else(|| {
                    ExperimentError::Generator(GeneratorError::NotFound(step.generator_id.clone()))
                })?;
                Ok((
                    record.manifest.effective_output_kind().to_string(),
                    record.manifest.input_kind.clone(),
                ))
            })
            .collect::<Result<Vec<_>, ExperimentError>>()?;
        for (index, step) in variant.steps.iter().enumerate() {
            let step_id = effective_step_id(step, index);
            let declared_input_kind = &records[index].1;
            if let Some(required) = declared_input_kind {
                if step.inputs.len() != 1 {
                    return Err(incompatible(
                        &variant.variant_id,
                        &step_id,
                        required.clone(),
                        "<none>".to_string(),
                        format!(
                            "generator '{}' declares input_kind '{required}' and requires exactly one typed input, but the step declares {} input(s); nothing executed",
                            step.generator_id,
                            step.inputs.len()
                        ),
                    ));
                }
            }
            for input_ref in &step.inputs {
                // Structural reference errors (unknown, self or
                // forward) are spec errors and outrank kind
                // incompatibility on the same edge.
                let producer_index =
                    variant.steps.iter().enumerate().find_map(|(j, s)| {
                        (effective_step_id(s, j) == input_ref.step_id).then_some(j)
                    });
                let Some(producer_index) = producer_index else {
                    return Err(invalid_spec(format!(
                        "variant '{}' step '{step_id}' references unknown step '{}'",
                        variant.variant_id, input_ref.step_id
                    )));
                };
                if producer_index >= index {
                    return Err(invalid_spec(format!(
                        "variant '{}' step '{step_id}' references step '{}' which does not run before it",
                        variant.variant_id, input_ref.step_id
                    )));
                }
                if let Some(required) = declared_input_kind {
                    if &input_ref.kind != required {
                        return Err(incompatible(
                            &variant.variant_id,
                            &step_id,
                            required.clone(),
                            input_ref.kind.clone(),
                            format!(
                                "input from step '{}' declares kind '{}' but generator '{}' consumes '{required}'; nothing executed",
                                input_ref.step_id, input_ref.kind, step.generator_id
                            ),
                        ));
                    }
                }
                let producer_kind = &records[producer_index].0;
                if &input_ref.kind != producer_kind {
                    return Err(incompatible(
                        &variant.variant_id,
                        &step_id,
                        input_ref.kind.clone(),
                        producer_kind.clone(),
                        format!(
                            "step '{}' produces '{}' but the consumer expects '{}'; nothing executed",
                            input_ref.step_id, producer_kind, input_ref.kind
                        ),
                    ));
                }
            }
        }
    }
    Ok(())
}

#[derive(Debug)]
struct StoredStep {
    summary: StepSummary,
    effective_parameters: Value,
    bytes: Vec<u8>,
}

#[derive(Debug)]
struct StoredVariant {
    summary: VariantSummary,
    steps: Vec<StoredStep>,
}

#[derive(Debug)]
struct StoredRun {
    base_revision: String,
    variants: Vec<StoredVariant>,
    published_change_id: Option<String>,
    /// When the run was stored (retention TTL clock, TASK-266).
    stored_at: Instant,
    /// Total candidate bytes retained by this run (session
    /// accounting; equals the sum of step sizes by construction).
    retained_bytes: usize,
}

/// Mutable service book (TASK-266): retained runs plus the
/// live counters admission checks read. Usage figures are
/// always derived from `runs` under this lock, so the counters
/// can never drift from what is actually retained.
#[derive(Debug)]
struct ServiceState {
    runs: BTreeMap<String, StoredRun>,
    active_runs: usize,
    accumulated_run_ms: u64,
}

fn usage_locked(state: &ServiceState, budget: SessionBudget) -> SessionUsage {
    SessionUsage {
        retained_experiments: state.runs.len(),
        retained_variants: state.runs.values().map(|r| r.variants.len()).sum(),
        retained_bytes: state
            .runs
            .values()
            .map(|r| r.retained_bytes)
            .sum(),
        accumulated_run_ms: state.accumulated_run_ms,
        active_runs: state.active_runs,
        budget,
    }
}

impl StoredRun {
    fn summary(&self, experiment_id: &str) -> ExperimentSummary {
        ExperimentSummary {
            experiment_id: experiment_id.to_string(),
            base_revision: self.base_revision.clone(),
            variants: self.variants.iter().map(|v| v.summary.clone()).collect(),
            published_change_id: self.published_change_id.clone(),
        }
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    revision_of_bytes(bytes)
}

/// Variant fingerprint over the canonical step tuples. The
/// effective parameters are the schema-validated/defaulted
/// object the generator actually ran with, so two specs that
/// differ only in omitted-but-defaulted parameters fingerprint
/// equal — exactly the reproducibility contract.
fn variant_fingerprint(steps: &[StoredStep]) -> String {
    let tuples: Vec<Value> = steps
        .iter()
        .map(|step| {
            json!({
                "candidate_sha256_hex": step.summary.candidate_sha256_hex,
                "generator_id": step.summary.generator_id,
                "inputs": step.summary.input_refs.iter().map(|r| json!({
                    "kind": r.kind,
                    "sha256_hex": r.sha256_hex,
                    "step_id": r.step_id,
                })).collect::<Vec<_>>(),
                "output_kind": step.summary.output_kind,
                "parameters": step.effective_parameters,
                "seed": step.summary.seed,
                "step_id": step.summary.step_id,
                "version": step.summary.version,
            })
        })
        .collect();
    let canonical = serde_json::to_vec(&json!({ "steps": tuples })).expect("tuples serialize");
    sha256_hex(&canonical)
}

/// Convert one candidate's bytes into typed scene ops — the one
/// adapter between generator output and the ChangeSet contract
/// (see module docs). Fail-closed: any shape violation returns
/// the reason and produces no ops.
fn candidate_ops(bytes: &[u8], base_entity_ids: &BTreeSet<&str>) -> Result<Vec<Command>, String> {
    let parsed: Value =
        serde_json::from_slice(bytes).map_err(|e| format!("candidate bytes are not JSON ({e})"))?;
    let object = parsed.as_object().ok_or_else(|| {
        "candidate is not a JSON object (expected an ops list or entities fragment)".to_string()
    })?;

    let mut ops: Vec<Command> = Vec::new();
    let mut created: BTreeSet<String> = BTreeSet::new();
    fn push_create(
        ops: &mut Vec<Command>,
        created: &mut BTreeSet<String>,
        base_entity_ids: &BTreeSet<&str>,
        id: &str,
        name: String,
        components: Vec<ComponentInstance>,
    ) -> Result<(), String> {
        if id.is_empty() {
            return Err("entity with an empty id in candidate".to_string());
        }
        if base_entity_ids.contains(id) {
            return Err(format!(
                "candidate entity '{id}' already exists in the base document"
            ));
        }
        if !created.insert(id.to_string()) {
            return Err(format!(
                "candidate entity '{id}' is duplicated in the candidate"
            ));
        }
        ops.push(Command::CreateEntity {
            id: StableId::new(id),
            name,
            components,
        });
        Ok(())
    }

    if let Some(ops_value) = object.get("ops") {
        let list = ops_value
            .as_array()
            .ok_or_else(|| "candidate \"ops\" is not an array".to_string())?;
        for (index, op) in list.iter().enumerate() {
            let command: Command = serde_json::from_value(op.clone())
                .map_err(|e| format!("candidate op {index} is not a typed scene Command: {e}"))?;
            match &command {
                Command::CreateEntity {
                    id,
                    name,
                    components,
                } => {
                    push_create(
                        &mut ops,
                        &mut created,
                        base_entity_ids,
                        id.as_str(),
                        name.clone(),
                        components.clone(),
                    )?;
                }
                other => ops.push(other.clone()),
            }
        }
        return Ok(ops);
    }

    if let Some(entities) = object.get("entities") {
        let list = entities
            .as_array()
            .ok_or_else(|| "candidate \"entities\" is not an array".to_string())?;
        for (index, entity) in list.iter().enumerate() {
            let entity_obj = entity
                .as_object()
                .ok_or_else(|| format!("candidate entity {index} is not an object"))?;
            let id = entity_obj
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("candidate entity {index} has no string \"id\""))?;
            let name = entity_obj
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("candidate entity {index} has no string \"name\""))?
                .to_string();
            let components_value = entity_obj
                .get("components")
                .cloned()
                .unwrap_or_else(|| json!([]));
            let components: Vec<ComponentInstance> =
                serde_json::from_value(components_value).map_err(|e| {
                    format!("candidate entity {index} ('{id}') components are not ComponentInstance values: {e}")
                })?;
            push_create(
                &mut ops,
                &mut created,
                base_entity_ids,
                id,
                name,
                components,
            )?;
        }
        return Ok(ops);
    }

    Err("candidate is neither an \"ops\" list nor an \"entities\" fragment".to_string())
}

/// Whether a stored run still has a pending published
/// ChangeSet in the book (expiry must never orphan it).
fn run_pending_publication(run: &StoredRun, change_sets: &ChangeSetService) -> bool {
    run.published_change_id
        .as_ref()
        .is_some_and(|id| change_sets.inspect(id).is_some())
}

/// Drop every run past the retention TTL (TASK-266), except
/// runs with a still-pending publication. Caller holds the
/// state lock; the book lock is taken inside
/// [`run_pending_publication`] — the same state→book order
/// `publish_variant` already uses, so no inversion.
fn prune_expired_locked(
    state: &mut ServiceState,
    change_sets: &ChangeSetService,
    retention_ms: u64,
) -> ExpireOutcome {
    let mut outcome = ExpireOutcome {
        expired_experiments: 0,
        freed_variants: 0,
        freed_bytes: 0,
    };
    if retention_ms == 0 {
        return outcome;
    }
    let retention = Duration::from_millis(retention_ms);
    let expired: Vec<String> = state
        .runs
        .iter()
        .filter(|(_, run)| {
            run.stored_at.elapsed() >= retention && !run_pending_publication(run, change_sets)
        })
        .map(|(id, _)| id.clone())
        .collect();
    for id in expired {
        if let Some(run) = state.runs.remove(&id) {
            outcome.expired_experiments += 1;
            outcome.freed_variants += run.variants.len();
            outcome.freed_bytes += run.retained_bytes;
        }
    }
    outcome
}

/// Worst-case byte admission for a spec (TASK-266): the sum
/// of each step's manifest `max_output_bytes`. `None` when a
/// generator is unknown — the run then fails typed with
/// `NotFound` in pre-flight, having executed nothing.
fn projected_bytes(registry: &GeneratorRegistry, spec: &ExperimentSpec) -> Option<usize> {
    let mut total: usize = 0;
    for variant in &spec.variants {
        for step in &variant.steps {
            let record = registry.get(&step.generator_id)?;
            total = total.saturating_add(record.manifest.budget.max_output_bytes);
        }
    }
    Some(total)
}

/// Concurrency slot of one executing run (TASK-266): frees
/// itself on every exit path, panic included.
struct ActiveRunGuard<'a> {
    service: &'a ExperimentService,
}

impl Drop for ActiveRunGuard<'_> {
    fn drop(&mut self) {
        let mut state = self.service.lock_state();
        state.active_runs = state.active_runs.saturating_sub(1);
    }
}

/// Ephemeral experiment service: generated candidates held in
/// memory, publication through one owned [`ChangeSetService`]
/// book, retention bounded by a [`SessionBudget`] (TASK-266).
/// Construct with [`Self::new`] (own book) or
/// [`Self::with_change_sets`] (caller's book, e.g. a session's);
/// the `*_and_budget` constructors take an explicit session
/// budget.
#[derive(Debug)]
pub struct ExperimentService {
    state: Mutex<ServiceState>,
    session_budget: SessionBudget,
    change_sets: std::sync::Arc<ChangeSetService>,
}

impl Default for ExperimentService {
    fn default() -> Self {
        Self::new()
    }
}

impl ExperimentService {
    fn lock_state(&self) -> std::sync::MutexGuard<'_, ServiceState> {
        self.state.lock().expect("experiment service mutex poisoned")
    }

    /// A service with an empty experiment book, its own empty
    /// ChangeSet book and the default [`SessionBudget`].
    pub fn new() -> Self {
        Self::with_change_sets_and_budget(
            std::sync::Arc::new(ChangeSetService::new()),
            SessionBudget::default(),
        )
        .expect("the default session budget is valid")
    }

    /// A service publishing into a caller-owned ChangeSet book
    /// (the GUI session's, or a test's), so preview/apply ride
    /// the caller's undo history, with the default session
    /// budget.
    pub fn with_change_sets(change_sets: std::sync::Arc<ChangeSetService>) -> Self {
        Self::with_change_sets_and_budget(change_sets, SessionBudget::default())
            .expect("the default session budget is valid")
    }

    /// A service with its own ChangeSet book and an explicit
    /// [`SessionBudget`] (TASK-266).
    pub fn with_session_budget(budget: SessionBudget) -> Result<Self, ExperimentError> {
        Self::with_change_sets_and_budget(std::sync::Arc::new(ChangeSetService::new()), budget)
    }

    /// A service publishing into a caller-owned ChangeSet book
    /// under an explicit [`SessionBudget`] (TASK-266). An
    /// invalid budget (a zero cap where ≥ 1 is required) is a
    /// typed [`ExperimentError::InvalidSpec`].
    pub fn with_change_sets_and_budget(
        change_sets: std::sync::Arc<ChangeSetService>,
        budget: SessionBudget,
    ) -> Result<Self, ExperimentError> {
        budget.validate()?;
        Ok(Self {
            state: Mutex::new(ServiceState {
                runs: BTreeMap::new(),
                active_runs: 0,
                accumulated_run_ms: 0,
            }),
            session_budget: budget,
            change_sets,
        })
    }

    /// The session budget this service admits runs against.
    pub fn session_budget(&self) -> SessionBudget {
        self.session_budget
    }

    /// Live session accounting (TASK-266), after lazily
    /// expiring runs past the retention TTL.
    pub fn session_usage(&self) -> SessionUsage {
        self.prune_expired();
        let state = self.lock_state();
        usage_locked(&state, self.session_budget)
    }

    /// Expire every retained run older than the session TTL
    /// and drop its candidate bytes, freeing session budget
    /// (TASK-266). Runs with a still-pending published
    /// ChangeSet are exempt until the proposal is applied or
    /// rejected through the book. Also run lazily by every
    /// entry point; this explicit form reports exactly what
    /// was freed.
    pub fn prune_expired(&self) -> ExpireOutcome {
        let mut state = self.lock_state();
        prune_expired_locked(&mut state, &self.change_sets, self.session_budget.retention_ms)
    }

    /// Admission check against the session budget, executed
    /// before any step runs (TASK-266). Byte admission
    /// reserves manifest worst-case bytes ([`projected_bytes`]).
    fn check_session_admission(
        &self,
        registry: &GeneratorRegistry,
        spec: &ExperimentSpec,
    ) -> Result<(), ExperimentError> {
        let budget = self.session_budget;
        let usage = {
            let state = self.lock_state();
            usage_locked(&state, budget)
        };
        let exceeded = |dimension: &str, limit: usize, current: usize, requested: usize| {
            ExperimentError::SessionBudgetExceeded {
                experiment: spec.experiment_id.clone(),
                dimension: dimension.to_string(),
                limit,
                current,
                requested,
            }
        };
        if usage.retained_experiments + 1 > budget.max_retained_experiments {
            return Err(exceeded(
                "experiments",
                budget.max_retained_experiments,
                usage.retained_experiments,
                1,
            ));
        }
        if usage.retained_variants + spec.variants.len() > budget.max_retained_variants {
            return Err(exceeded(
                "variants",
                budget.max_retained_variants,
                usage.retained_variants,
                spec.variants.len(),
            ));
        }
        if budget.max_accumulated_run_ms > 0
            && usage.accumulated_run_ms >= budget.max_accumulated_run_ms
        {
            let cap = usize::try_from(budget.max_accumulated_run_ms).unwrap_or(usize::MAX);
            let current =
                usize::try_from(usage.accumulated_run_ms).unwrap_or(usize::MAX);
            return Err(exceeded("accumulated_run_ms", cap, current, 0));
        }
        if let Some(projected) = projected_bytes(registry, spec) {
            if usage.retained_bytes + projected > budget.max_retained_bytes {
                return Err(exceeded(
                    "bytes",
                    budget.max_retained_bytes,
                    usage.retained_bytes,
                    projected,
                ));
            }
        }
        Ok(())
    }

    /// Take a concurrency slot (TASK-266) or fail typed
    /// without executing anything.
    fn acquire_run_slot(&self, experiment_id: &str) -> Result<ActiveRunGuard<'_>, ExperimentError> {
        let mut state = self.lock_state();
        if state.active_runs >= self.session_budget.max_concurrent_runs {
            return Err(ExperimentError::TooManyConcurrentRuns {
                experiment: experiment_id.to_string(),
                limit: self.session_budget.max_concurrent_runs,
                active: state.active_runs,
            });
        }
        state.active_runs += 1;
        Ok(ActiveRunGuard { service: self })
    }

    /// The ChangeSet book published variants live in. Preview,
    /// apply, reject and undo all go through it — this service
    /// has no apply path of its own.
    pub fn change_sets(&self) -> &ChangeSetService {
        &self.change_sets
    }

    /// Generate every variant of `spec` against the observed
    /// base revision of `base_doc` (borrowed immutably; nothing
    /// is written). Steps execute through the one generator
    /// core in spec order; the token is checked between steps
    /// and propagated into the active step — cancelling it
    /// mid-generation stops that step and discards the run
    /// (TASK-266). Admission against the session budget and
    /// the concurrency limit happens first: a refused run
    /// executes nothing. Failure, budget overflow or
    /// cancellation discards the whole run: no experiment is
    /// stored, no candidate is retained, the base is
    /// untouched. The run's measured wall-clock is added to
    /// the session's accumulated time on every exit path.
    pub fn run_experiment(
        &self,
        registry: &GeneratorRegistry,
        base_doc: &SceneDocument,
        spec: &ExperimentSpec,
        token: &CancellationToken,
    ) -> Result<ExperimentSummary, ExperimentError> {
        self.prune_expired();
        validate_spec(spec)?;
        self.check_session_admission(registry, spec)?;
        let _slot = self.acquire_run_slot(&spec.experiment_id)?;
        let started = Instant::now();
        let result = self.run_experiment_inner(registry, base_doc, spec, token);
        let elapsed_ms =
            u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        {
            let mut state = self.lock_state();
            state.accumulated_run_ms =
                state.accumulated_run_ms.saturating_add(elapsed_ms);
        }
        result
    }

    fn run_experiment_inner(
        &self,
        registry: &GeneratorRegistry,
        base_doc: &SceneDocument,
        spec: &ExperimentSpec,
        token: &CancellationToken,
    ) -> Result<ExperimentSummary, ExperimentError> {
        validate_composition(registry, spec)?;
        {
            let state = self.lock_state();
            if state.runs.contains_key(&spec.experiment_id) {
                return Err(ExperimentError::DuplicateExperiment(
                    spec.experiment_id.clone(),
                ));
            }
        }
        let base_revision = document_revision(base_doc);
        // Session bytes already retained when this run started:
        // the in-run cap check below refuses to grow retained
        // bytes past the session limit even if a concurrent
        // run stored candidates meanwhile (the store re-checks
        // under the lock as the backstop).
        let session_bytes_at_start = {
            let state = self.lock_state();
            usage_locked(&state, self.session_budget).retained_bytes
        };
        let mut total_bytes: usize = 0;
        let mut stored_variants: Vec<StoredVariant> = Vec::with_capacity(spec.variants.len());

        for variant in &spec.variants {
            let mut stored_steps: Vec<StoredStep> = Vec::with_capacity(variant.steps.len());
            for (step_index, step) in variant.steps.iter().enumerate() {
                token
                    .check(&spec.experiment_id)
                    .map_err(|_| ExperimentError::Cancelled {
                        experiment_id: spec.experiment_id.clone(),
                    })?;
                // Resolve the manifest to fingerprint the
                // effective parameters; execute_candidate
                // re-validates and re-checks everything before
                // running, so this pre-pass executes nothing.
                let record = registry.get(&step.generator_id).ok_or_else(|| {
                    ExperimentError::Generator(GeneratorError::NotFound(step.generator_id.clone()))
                })?;
                let effective = validate_and_apply_defaults(
                    &record.manifest.parameters_schema,
                    &step.parameters,
                )?;
                // Resolve typed inputs against the candidates
                // earlier steps actually produced in this run.
                // Kind/pin mismatches fail here — before the
                // consumer executes (pre-flight already checked
                // the declared kinds; the pin and the produced
                // bytes only exist now).
                let step_id = effective_step_id(step, step_index);
                let mut resolved_inputs: Vec<ResolvedInputArtifact> =
                    Vec::with_capacity(step.inputs.len());
                for input_ref in &step.inputs {
                    let producer = stored_steps
                        .iter()
                        .find(|s| s.summary.step_id == input_ref.step_id)
                        .expect("pre-flight proved the referenced earlier step");
                    if producer.summary.output_kind != input_ref.kind {
                        return Err(ExperimentError::IncompatibleInput {
                            experiment: spec.experiment_id.clone(),
                            variant: variant.variant_id.clone(),
                            step: step_id.clone(),
                            expected_kind: input_ref.kind.clone(),
                            actual_kind: producer.summary.output_kind.clone(),
                            reason: format!(
                                "step '{}' produced kind '{}' but this step expects '{}'; consumer not executed",
                                input_ref.step_id, producer.summary.output_kind, input_ref.kind
                            ),
                        });
                    }
                    if let Some(pin) = &input_ref.sha256_hex {
                        if pin != &producer.summary.candidate_sha256_hex {
                            return Err(ExperimentError::IncompatibleInput {
                                experiment: spec.experiment_id.clone(),
                                variant: variant.variant_id.clone(),
                                step: step_id.clone(),
                                expected_kind: input_ref.kind.clone(),
                                actual_kind: producer.summary.output_kind.clone(),
                                reason: format!(
                                    "step '{}' produced candidate {} but this step pinned {}; consumer not executed",
                                    input_ref.step_id, producer.summary.candidate_sha256_hex, pin
                                ),
                            });
                        }
                    }
                    resolved_inputs.push(ResolvedInputArtifact {
                        artifact_ref: TypedArtifactRef {
                            step_id: producer.summary.step_id.clone(),
                            generator_id: producer.summary.generator_id.clone(),
                            version: producer.summary.version.clone(),
                            kind: producer.summary.output_kind.clone(),
                            sha256_hex: producer.summary.candidate_sha256_hex.clone(),
                            size_bytes: producer.summary.size_bytes,
                        },
                        bytes: producer.bytes.clone(),
                    });
                }
                // TASK-266: the experiment token propagates
                // into the active step. A generator failure
                // racing a cancellation is reported as the
                // cancellation it was; any other failure
                // forwards verbatim.
                let candidate = match execute_candidate_with_inputs_and_token(
                    registry,
                    &step.generator_id,
                    Some(step.seed),
                    &step.parameters,
                    resolved_inputs,
                    Some(token),
                ) {
                    Ok(candidate) => candidate,
                    Err(error) => {
                        if token.is_cancelled() {
                            return Err(ExperimentError::Cancelled {
                                experiment_id: spec.experiment_id.clone(),
                            });
                        }
                        return Err(ExperimentError::Generator(error));
                    }
                };
                // A step that finished racing a cancellation
                // is discarded with the run: nothing
                // half-generated is ever retained or made
                // publishable.
                if token.is_cancelled() {
                    return Err(ExperimentError::Cancelled {
                        experiment_id: spec.experiment_id.clone(),
                    });
                }
                total_bytes += candidate.bytes.len();
                if total_bytes > spec.budget.max_total_output_bytes {
                    return Err(ExperimentError::BudgetExceeded(format!(
                        "experiment '{}' retained candidate bytes exceed max_total_output_bytes {}",
                        spec.experiment_id, spec.budget.max_total_output_bytes
                    )));
                }
                if session_bytes_at_start + total_bytes > self.session_budget.max_retained_bytes {
                    return Err(ExperimentError::SessionBudgetExceeded {
                        experiment: spec.experiment_id.clone(),
                        dimension: "bytes".to_string(),
                        limit: self.session_budget.max_retained_bytes,
                        current: session_bytes_at_start,
                        requested: total_bytes,
                    });
                }
                let params_input = crate::extension::generator::GeneratorInput {
                    generator_id: candidate.generator_id.clone(),
                    version: candidate.version.clone(),
                    seed: candidate.seed,
                    parameters: effective.clone(),
                    inputs: Vec::new(),
                };
                let summary = StepSummary {
                    generator_id: candidate.generator_id.clone(),
                    version: candidate.version.clone(),
                    seed: candidate.seed,
                    parameters_sha256_hex: sandbox::parameters_sha256_hex(&params_input),
                    candidate_sha256_hex: candidate.sha256_hex.clone(),
                    step_id,
                    output_kind: candidate.output_kind.clone(),
                    input_refs: candidate.input_refs.clone(),
                    size_bytes: candidate.bytes.len(),
                    artifact_receipt: candidate.artifact_receipt.clone(),
                };
                stored_steps.push(StoredStep {
                    summary,
                    effective_parameters: effective,
                    bytes: candidate.bytes,
                });
            }
            let fingerprint = variant_fingerprint(&stored_steps);
            stored_variants.push(StoredVariant {
                summary: VariantSummary {
                    variant_id: variant.variant_id.clone(),
                    fingerprint_sha256_hex: fingerprint,
                    steps: stored_steps.iter().map(|s| s.summary.clone()).collect(),
                },
                steps: stored_steps,
            });
        }

        let run = StoredRun {
            base_revision: base_revision.clone(),
            variants: stored_variants,
            published_change_id: None,
            stored_at: Instant::now(),
            retained_bytes: total_bytes,
        };
        let summary = run.summary(&spec.experiment_id);
        let mut state = self.lock_state();
        // Re-check under the lock: a concurrent run with the same
        // id must not be overwritten silently.
        if state.runs.contains_key(&spec.experiment_id) {
            return Err(ExperimentError::DuplicateExperiment(
                spec.experiment_id.clone(),
            ));
        }
        // TASK-266 store-time session re-check under the lock:
        // a concurrent run may have filled the budget since
        // admission. Exceeding it discards this run unstored;
        // nothing has been mutated yet.
        {
            let budget = self.session_budget;
            let usage = usage_locked(&state, budget);
            let exceeded = |dimension: &str, limit: usize, current: usize, requested: usize| {
                ExperimentError::SessionBudgetExceeded {
                    experiment: spec.experiment_id.clone(),
                    dimension: dimension.to_string(),
                    limit,
                    current,
                    requested,
                }
            };
            if usage.retained_experiments + 1 > budget.max_retained_experiments {
                return Err(exceeded(
                    "experiments",
                    budget.max_retained_experiments,
                    usage.retained_experiments,
                    1,
                ));
            }
            if usage.retained_variants + summary.variants.len() > budget.max_retained_variants {
                return Err(exceeded(
                    "variants",
                    budget.max_retained_variants,
                    usage.retained_variants,
                    summary.variants.len(),
                ));
            }
            if usage.retained_bytes + total_bytes > budget.max_retained_bytes {
                return Err(exceeded(
                    "bytes",
                    budget.max_retained_bytes,
                    usage.retained_bytes,
                    total_bytes,
                ));
            }
        }
        state.runs.insert(spec.experiment_id.clone(), run);
        Ok(summary)
    }

    /// Inspect one held experiment by id (hashes and attribution;
    /// candidate bytes never leave the service except as typed
    /// ChangeSet ops at publication).
    pub fn inspect(&self, experiment_id: &str) -> Option<ExperimentSummary> {
        self.prune_expired();
        self.lock_state()
            .runs
            .get(experiment_id)
            .map(|run| run.summary(experiment_id))
    }

    /// All held experiments as summaries, in id order (after
    /// lazy TTL expiry, TASK-266).
    pub fn list(&self) -> Vec<ExperimentSummary> {
        self.prune_expired();
        let state = self.lock_state();
        state
            .runs
            .iter()
            .map(|(id, run)| run.summary(id))
            .collect()
    }

    /// Publish one generated variant into the ChangeSet book:
    /// convert its candidates to typed ops (fail-closed),
    /// stamp the experiment's observed base revision, and
    /// propose. The document is borrowed immutably — proposing
    /// changes nothing; preview/apply through
    /// [`Self::change_sets`] are the only way the variant can
    /// ever reach a document. A base that moved since the
    /// experiment ran conflicts typed here (TASK-248 CAS).
    pub fn publish_variant(
        &self,
        base_doc: &SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        experiment_id: &str,
        variant_id: &str,
        origin: &str,
        actor: &str,
        submitted_at_ms: u64,
    ) -> Result<PendingChangeSetSummary, ExperimentError> {
        let (ops, base_revision, fingerprint) = {
            let state = self.lock_state();
            let run = state
                .runs
                .get(experiment_id)
                .ok_or_else(|| ExperimentError::UnknownExperiment(experiment_id.to_string()))?;
            if let Some(change_id) = &run.published_change_id {
                if self.change_sets.inspect(change_id).is_some() {
                    // Book lock is held by `state` above only in
                    // this thread's scope; inspect takes the
                    // book's own mutex, no lock-order inversion
                    // (nothing takes `runs` while holding it).
                    return Err(ExperimentError::VariantAlreadyPublished {
                        experiment: experiment_id.to_string(),
                        change_id: change_id.clone(),
                    });
                }
            }
            let variant = run
                .variants
                .iter()
                .find(|v| v.summary.variant_id == variant_id)
                .ok_or_else(|| ExperimentError::UnknownVariant {
                    experiment: experiment_id.to_string(),
                    variant: variant_id.to_string(),
                })?;
            let base_ids: BTreeSet<&str> =
                base_doc.entities.iter().map(|e| e.id.as_str()).collect();
            // Typed variants (TASK-265): intermediate steps are
            // inputs to later steps, not document edits — only
            // the final step's candidate is the publishable
            // composite. Legacy untyped variants keep the
            // TASK-250 behaviour (every step contributes ops).
            let typed = variant
                .steps
                .iter()
                .any(|s| !s.summary.input_refs.is_empty());
            let publishable_steps: &[StoredStep] = if typed {
                &variant.steps[variant.steps.len() - 1..]
            } else {
                &variant.steps
            };
            let mut all_ops: Vec<Command> = Vec::new();
            for step in publishable_steps {
                let step_ops = candidate_ops(&step.bytes, &base_ids).map_err(|reason| {
                    ExperimentError::CandidateNotPublishable {
                        variant: variant_id.to_string(),
                        reason: format!(
                            "step '{}' ({}): {reason}",
                            step.summary.generator_id, step.summary.candidate_sha256_hex
                        ),
                    }
                })?;
                all_ops.extend(step_ops);
            }
            if all_ops.is_empty() {
                return Err(ExperimentError::CandidateNotPublishable {
                    variant: variant_id.to_string(),
                    reason: "all steps produced empty op lists".to_string(),
                });
            }
            (
                all_ops,
                run.base_revision.clone(),
                variant.summary.fingerprint_sha256_hex.clone(),
            )
        };
        let change_id = format!("exp:{experiment_id}:{variant_id}");
        let cs = PendingChangeSet {
            id: change_id.clone(),
            origin: origin.to_string(),
            actor: actor.to_string(),
            rationale: format!(
                "experiment '{experiment_id}' variant '{variant_id}' (fingerprint {fingerprint})"
            ),
            ops: ops
                .iter()
                .map(|c| serde_json::to_value(c).expect("Command serializes"))
                .collect(),
            submitted_at_ms,
            base_revision: Some(ObservedRevision::new(base_revision)),
            selection: None,
        };
        let summary = self.change_sets.propose(base_doc, catalog, &cs)?;
        {
            let mut state = self.lock_state();
            if let Some(run) = state.runs.get_mut(experiment_id) {
                run.published_change_id = Some(change_id);
            }
        }
        Ok(summary)
    }

    /// Cancel an experiment: drop its retained candidates and
    /// reject its published proposal if one is still pending.
    /// Takes no document and retains no sandbox (each sandbox
    /// step's sandbox was already destroyed by the harness when
    /// the step finished). Typed [`ExperimentError::UnknownExperiment`]
    /// when nothing is held — cancelling twice is visible, never
    /// a silent success.
    pub fn cancel(&self, experiment_id: &str) -> Result<CancelOutcome, ExperimentError> {
        let removed = self
            .lock_state()
            .runs
            .remove(experiment_id)
            .ok_or_else(|| ExperimentError::UnknownExperiment(experiment_id.to_string()))?;
        let rejected_change_id = removed
            .published_change_id
            .filter(|change_id| self.change_sets.reject(change_id));
        Ok(CancelOutcome {
            experiment_id: experiment_id.to_string(),
            dropped_variants: removed.variants.len(),
            rejected_change_id,
        })
    }
}
