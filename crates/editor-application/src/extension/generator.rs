//! Procedural generators (TASK-215, composable-studio C09).
//!
//! A *generator* is a versioned, permissioned, budgeted package that
//! turns `(seed, parameters)` into a candidate artifact. This module
//! is a thin layer over mechanisms that already exist — no parallel
//! extension manager, tracker or runtime:
//!
//! - **Registration** reuses the extension registry and the project
//!   store exactly like installable kits ([`super::kit`]): installing
//!   registers an ordinary [`ExtensionManifest`] in the shared
//!   [`ExtensionRegistryPort`] registry and persists the installed
//!   record at `generators/<id>.generator.json` (sandbox scripts at
//!   `generators/<id>.script.js`), so generators survive across CLI
//!   invocations. Dependencies reuse [`KitDependency`].
//! - **Publication** reuses C02 ([`editor_model::recipes`]): a
//!   generator's output is a *candidate* handed to
//!   `RecipeRegistry::regenerate`, which publishes atomically — a
//!   failed, cancelled or over-budget generation records `last_error`
//!   and leaves the previously published artifact byte-for-byte
//!   intact. Each generator binds one recipe
//!   (`RecipeId(generator_id)`, algorithm version from the manifest)
//!   and its derivatives carry the seed + effective parameters in
//!   both the binding params and the synthetic input asset bytes, so
//!   the C02 fingerprint covers them all.
//! - **Execution classes.** `native`: an in-process implementor
//!   registered by dispatch key in this process — installing a
//!   native generator is a *trust decision* recorded in the
//!   installed record (no code is loaded from disk; an entry with no
//!   registered implementor in this host is rejected at install).
//!   `sandbox`: a JS entry script executed by the existing
//!   `editor-code-mode` OpenSandbox harness (TASK-189/195) — the
//!   sandbox cannot reach the host filesystem, keeps deny-all
//!   egress, and is destroyed by the harness after every run.
//! - **Budgets.** Every manifest declares `timeout_ms` and
//!   `max_output_bytes`. Native execution cooperates through a
//!   [`CancellationToken`] checked between generation steps and is
//!   additionally bounded by a wall-clock receive timeout (a native
//!   implementor that ignores the token is abandoned, never
//!   waited on). Sandbox execution maps the manifest budget onto
//!   the harness `--timeout-ms`/`--max-output-bytes` flags, whose
//!   owner enforces the kill. Output size is also checked after
//!   generation on both paths; an over-budget candidate is
//!   discarded, never published.
//! - **Permissions.** A manifest declares `network` and
//!   `write_assets`. Installation requires explicit grants covering
//!   every declared permission — an ungranted install is denied
//!   before any state changes — and the granted set is recorded in
//!   the installed record. Execution itself never writes project
//!   assets on either class (native returns bytes; the sandbox is
//!   filesystem-isolated), and a `network: true` sandbox generator
//!   is rejected at execution with a typed error because the
//!   harness egress policy is deny-all by construction.
//! - **Determinism.** `seed` is mandatory. The same
//!   `(generator, version, seed, effective parameters)` produces
//!   byte-identical candidate bytes; the shipped platformer
//!   fragment implements one integer PRNG spec in Rust and JS so
//!   both classes agree byte-for-byte. A generator whose manifest
//!   declares `seed_sensitive: false` may ignore the seed.
//! - **Uninstall policy (fixed).** Uninstall always removes the
//!   generator registration and its persisted record/script.
//!   Published candidates in C02 are plain bytes + fingerprint and
//!   stay readable and intact; nothing dangles. Executing or
//!   describing the generator afterwards fails with a typed
//!   `NotFound`, and the uninstall outcome lists the derivative ids
//!   bound to its recipe so callers can see what it generated.
//!
//! Discovery surface: `generator-list` / `generator-describe` scene
//! CLI commands (shared dispatch, so the SDK persistent server's
//! CLI-parity transport carries them unchanged), catalog entries
//! `generator.list` / `generator.describe` deriving MCP tools
//! (`editor-mcp-server` generic dispatch) and Code Mode allowlist
//! entries. GUI *discovery* (list/describe only) landed in
//! TASK-368 through the graphic playground session seam (the
//! WASM bridge exports over the same hydrated registry);
//! execution stays on this native lane, and DSL/WebMCP
//! surfaces remain NOT_RUN (declared, not silently passed;
//! the browser WebMCP registry is session-scene ops only —
//! see the module docs of the inventory).

pub mod audio_synth;
pub mod character_blueprint;
pub mod motion_clip;
pub mod platformer;
pub mod rig_templates;
pub mod sandbox;

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use editor_model::error_code::ErrorCode;
use editor_model::extension::{
    Capability, CapabilityDescriptor, ExtensionId, ExtensionManifest, Permission, PermissionArea,
    PermissionScope, SemVer,
};
use editor_model::ids::AssetId;
use editor_model::ports::ExtensionRegistryPort;
use editor_model::recipes::{
    DerivativeBinding, DerivativeId, PublishOutcome, RecipeContext, RecipeDefinition, RecipeError,
    RecipeExecutor, RecipeId, RecipeRegistry,
};
use editor_model::revision::revision_of_bytes;
use editor_model::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::kit::{KitDependency, SUPPORTED_DOMAIN_VERSION, read_installed_kits};
use crate::ports::project_store::{ProjectStore, StoreError};

/// Generator-manifest format version understood by this host.
pub const SUPPORTED_GENERATOR_FORMAT_VERSION: u32 = 1;
/// Store prefix under which installed generator records are persisted.
pub const INSTALLED_GENERATORS_PREFIX: &str = "generators/";
/// Hard cap for a native candidate (sandbox candidates are further
/// capped by the Code Mode envelope tail; see [`sandbox`]).
pub const MAX_NATIVE_OUTPUT_BYTES: usize = editor_model::MAX_CANDIDATE_BYTES;
/// Hard cap on a declared execution timeout (10 minutes).
pub const MAX_TIMEOUT_MS: u64 = 600_000;

/// Execution class of a generator package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GeneratorClass {
    /// In-process implementor selected by dispatch key (`entry`).
    Native,
    /// JS entry script run inside OpenSandbox via Code Mode.
    Sandbox,
}

/// Declared execution budget of one generator run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneratorBudget {
    /// Wall-clock budget in milliseconds.
    pub timeout_ms: u64,
    /// Maximum candidate size in bytes; larger candidates are
    /// discarded with a budget diagnostic, never published.
    pub max_output_bytes: usize,
}

/// Permissions a generator manifest declares it needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GeneratorPermissions {
    /// The generator wants outbound network access.
    #[serde(default)]
    pub network: bool,
    /// The generator wants to write project assets. (Execution in
    /// this slice never writes assets directly on either class;
    /// the declaration is recorded and grant-checked so future
    /// asset-writing generators inherit the same gate.)
    #[serde(default)]
    pub write_assets: bool,
}

/// Permissions the installer explicitly granted at install time.
/// Every permission a manifest declares must be granted here or
/// the install is denied before any state changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PermissionGrants {
    /// Grant outbound network access.
    #[serde(default)]
    pub network: bool,
    /// Grant project-asset writing.
    #[serde(default)]
    pub write_assets: bool,
}

/// A versioned generator manifest (`generator.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneratorManifest {
    /// Manifest format version this package was written against.
    pub format_version: u32,
    /// Generator identifier (same conventions as extension ids).
    pub id: String,
    /// Generator version, `"MAJOR.MINOR.PATCH"`.
    pub version: String,
    /// Algorithm version bound into the C02 recipe fingerprint;
    /// raising it invalidates every published candidate.
    pub algorithm_version: u32,
    /// Scene-domain version the generator requires (exact match).
    pub required_domain_version: String,
    /// Execution class.
    pub class: GeneratorClass,
    /// Native: dispatch key of the in-process implementor.
    /// Sandbox: package-relative `.js` entry script path.
    pub entry: String,
    /// Other extensions/kits this generator depends on.
    #[serde(default)]
    pub dependencies: Vec<KitDependency>,
    /// Typed JSON Schema (supported subset: see
    /// [`validate_parameters_schema`]) for the parameters object.
    /// The field is required: a manifest without it is rejected
    /// at parse time as *absent* schema, which is a different
    /// failure from a present-but-*malformed* schema (see
    /// [`validate_parameters_schema`]).
    pub parameters_schema: Value,
    /// Whether the seed participates in the output. The seed
    /// itself is always mandatory for execution; a generator
    /// declaring `false` promises to ignore it.
    #[serde(default = "default_true")]
    pub seed_sensitive: bool,
    /// Declared execution budget.
    pub budget: GeneratorBudget,
    /// Declared permissions.
    #[serde(default)]
    pub permissions: GeneratorPermissions,
    /// Expected sandbox artifact kind (TASK-239). `None` means
    /// the default `"generator-candidate"`; a sandbox receipt
    /// declaring any other kind is rejected host-side before
    /// publication. Ignored by the native class.
    #[serde(default)]
    pub artifact_kind: Option<String>,
    /// Typed-composition input kind (TASK-265): the artifact
    /// kind this generator consumes as its typed input slot,
    /// when it is a composition consumer. `None` means the
    /// generator takes no typed input artifact. Composition
    /// layers check a referenced producer's effective output
    /// kind against this before executing the consumer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_kind: Option<String>,
    /// Typed-composition output kind (TASK-265): the artifact
    /// kind this generator's candidates carry, so a later step
    /// can reference them by typed reference instead of an
    /// opaque byte copy. `None` means the default
    /// `"generator-candidate"` (see
    /// [`GeneratorManifest::effective_output_kind`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_kind: Option<String>,
}

fn default_true() -> bool {
    true
}

/// The installed record persisted in the project store: the
/// manifest plus the trust/grants decision made at install time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstalledGenerator {
    /// The generator manifest as installed.
    pub manifest: GeneratorManifest,
    /// Permissions explicitly granted at install time.
    pub grants: PermissionGrants,
    /// Stable trust label recorded for native (in-process trust)
    /// and sandbox installs alike.
    pub trust: String,
}

/// Lightweight discovery summary of an installed generator,
/// serializable verbatim for SDK/MCP consumers.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GeneratorSummary {
    /// Generator identifier.
    pub id: String,
    /// Generator version string.
    pub version: String,
    /// Algorithm version (C02 fingerprint component).
    pub algorithm_version: u32,
    /// Execution class (`"native"` / `"sandbox"`).
    pub class: GeneratorClass,
    /// Native dispatch key or sandbox script path.
    pub entry: String,
    /// Whether the seed affects the output.
    pub seed_sensitive: bool,
    /// Declared budget.
    pub budget: GeneratorBudget,
    /// Declared permissions.
    pub permissions: GeneratorPermissions,
    /// Typed-composition input kind declared by the manifest
    /// (`None` when the generator consumes no typed input).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_kind: Option<String>,
    /// Effective typed-composition output kind of its
    /// candidates (declared `output_kind`, else the default
    /// `"generator-candidate"`).
    pub output_kind: String,
}

impl From<&GeneratorManifest> for GeneratorSummary {
    fn from(m: &GeneratorManifest) -> Self {
        Self {
            id: m.id.clone(),
            version: m.version.clone(),
            algorithm_version: m.algorithm_version,
            class: m.class,
            entry: m.entry.clone(),
            seed_sensitive: m.seed_sensitive,
            budget: m.budget,
            permissions: m.permissions,
            input_kind: m.input_kind.clone(),
            output_kind: m.effective_output_kind().to_string(),
        }
    }
}

/// Full discovery description: the summary plus the serializable
/// parameter schema, for SDK/MCP clients to build forms/calls.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GeneratorDescription {
    /// Generator identifier.
    pub id: String,
    /// Generator version string.
    pub version: String,
    /// Algorithm version (C02 fingerprint component).
    pub algorithm_version: u32,
    /// Execution class (`"native"` / `"sandbox"`).
    pub class: GeneratorClass,
    /// Native dispatch key or sandbox script path.
    pub entry: String,
    /// Whether the seed affects the output.
    pub seed_sensitive: bool,
    /// Declared budget.
    pub budget: GeneratorBudget,
    /// Declared permissions.
    pub permissions: GeneratorPermissions,
    /// Permissions granted at install time.
    pub grants: PermissionGrants,
    /// Serializable typed parameter schema.
    pub parameters_schema: Value,
    /// Typed-composition input kind declared by the manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_kind: Option<String>,
    /// Effective typed-composition output kind.
    pub output_kind: String,
}

/// Single projection from an installed record to its full
/// discovery description (TASK-707): the manifest-derived
/// common fields come from [`GeneratorSummary::from`], so the
/// summary and description routes can never drift on version,
/// budget, permissions or the effective `output_kind`; the
/// record adds only the install-time `grants` and the verbatim
/// `parameters_schema`. Both describe routes (the native
/// [`describe_generator`] and the graphic playground session)
/// build their payload through this impl — their per-case
/// transforms (registry hydration, error mapping) stay with
/// the callers.
impl From<&InstalledGenerator> for GeneratorDescription {
    fn from(record: &InstalledGenerator) -> Self {
        let summary = GeneratorSummary::from(&record.manifest);
        Self {
            id: summary.id,
            version: summary.version,
            algorithm_version: summary.algorithm_version,
            class: summary.class,
            entry: summary.entry,
            seed_sensitive: summary.seed_sensitive,
            budget: summary.budget,
            permissions: summary.permissions,
            grants: record.grants,
            parameters_schema: record.manifest.parameters_schema.clone(),
            input_kind: summary.input_kind,
            output_kind: summary.output_kind,
        }
    }
}

/// Errors from generator install/discovery/execution/publication.
#[derive(Debug, thiserror::Error)]
pub enum GeneratorError {
    /// The manifest is malformed or fails validation. Nothing ran.
    #[error("invalid generator manifest: {0}")]
    InvalidManifest(String),
    /// The manifest is incompatible with this host (format/domain
    /// version or an unsatisfied dependency). Nothing installed.
    #[error("incompatible generator: {0}")]
    Incompatible(String),
    /// A generator with this id is already installed.
    #[error("generator already installed: {0}")]
    DuplicateId(String),
    /// No installed generator with this id. Typed and final:
    /// executing, describing or uninstalling an absent generator
    /// never panics and never resolves to a phantom entry.
    #[error("generator not found: {0}")]
    NotFound(String),
    /// A declared permission was not granted at install time, or a
    /// granted permission is required but missing at execution.
    #[error("generator permission denied: {0}")]
    PermissionDenied(String),
    /// A parameter value violates the declared schema. The
    /// generator was NOT executed.
    #[error("invalid parameter '{}': {}", field, reason)]
    InvalidParameter {
        /// Offending parameter name (`"<root>"` for the object).
        field: String,
        /// Why the value was rejected.
        reason: String,
    },
    /// Execution requires a seed; none was supplied. The generator
    /// was NOT executed.
    #[error("generator '{generator}' requires a seed")]
    MissingSeed {
        /// Generator that was called without a seed.
        generator: String,
    },
    /// The declared budget stopped the run. For native generators
    /// the cancellation token (checked between steps) fired, or
    /// the wall-clock bound abandoned a non-cooperative
    /// implementor; for sandbox generators the Code Mode harness
    /// interrupted the command. Either way the candidate was
    /// discarded and any previously published artifact is intact.
    #[error("generator '{generator}' budget exceeded: {message}")]
    BudgetExceeded {
        /// Generator that exceeded its budget.
        generator: String,
        /// Human-readable budget diagnostic.
        message: String,
    },
    /// A native manifest names an entry with no implementor
    /// registered in this host process.
    #[error("native generator entry '{0}' has no registered implementation in this host")]
    NativeEntryNotRegistered(String),
    /// The sandbox runtime (binary or OpenSandbox provider) is
    /// not configured/reachable. Nothing executed (fail-closed,
    /// mirroring `editor-code-mode`).
    #[error("sandbox unavailable: {0}")]
    SandboxUnavailable(String),
    /// The manifest declares network access, which the sandbox
    /// harness cannot honour (deny-all egress by construction).
    /// The generator was NOT executed.
    #[error(
        "generator '{generator}' declares network access, which the sandbox runtime cannot grant (deny-all egress)"
    )]
    NetworkUnsupported {
        /// Generator that declared network access.
        generator: String,
    },
    /// The sandbox artifact could not be collected or read back
    /// (see [`sandbox`]).
    #[error("sandbox candidate transport failed: {0}")]
    CandidateTransport(String),
    /// A sandbox artifact or its receipt failed host-side
    /// validation (hash, size, kind or attribution mismatch).
    /// The candidate was discarded and nothing was published.
    #[error("sandbox artifact rejected: {0}")]
    ArtifactValidation(String),
    /// The generator itself failed. Any previously published
    /// artifact is intact.
    #[error("generator failed: {0}")]
    GeneratorFailed(String),
    /// The derivative is already bound to a different recipe.
    #[error("derivative '{derivative}' is bound to recipe '{actual}', not generator '{expected}'")]
    DerivativeRecipeMismatch {
        /// Derivative id from the request.
        derivative: String,
        /// Recipe the derivative is actually bound to.
        actual: String,
        /// Generator recipe the caller asked for.
        expected: String,
    },
    /// A sandbox-class generator was handed typed input
    /// artifacts. Typed composition (TASK-265) is a native-lane
    /// capability: the sandbox input envelope carries
    /// seed+parameters only, so the run fails typed before any
    /// sandbox is started instead of silently dropping inputs.
    #[error(
        "generator '{generator}' cannot consume typed input artifacts: sandbox composition is not supported (native lane only)"
    )]
    SandboxCompositionUnsupported {
        /// Generator that was handed typed inputs.
        generator: String,
    },
    /// The underlying project store failed.
    #[error("generator store error: {0}")]
    Store(StoreError),
    /// The C02 recipe registry rejected the publication.
    #[error("recipe publication failed: {0}")]
    Recipe(RecipeError),
}

impl GeneratorError {
    /// Stable machine-readable code, shared by every surface
    /// (TASK-336): the single mapping behind the experiment and
    /// playground lanes' generator arms.
    pub fn code(&self) -> ErrorCode {
        match self {
            GeneratorError::InvalidManifest(_) => ErrorCode::InvalidManifest,
            GeneratorError::Incompatible(_) => ErrorCode::IncompatibleGenerator,
            GeneratorError::DuplicateId(_) => ErrorCode::DuplicateGenerator,
            GeneratorError::NotFound(_) => ErrorCode::GeneratorNotFound,
            GeneratorError::PermissionDenied(_) => ErrorCode::PermissionDenied,
            GeneratorError::InvalidParameter { .. } => ErrorCode::InvalidParameter,
            GeneratorError::MissingSeed { .. } => ErrorCode::MissingSeed,
            GeneratorError::BudgetExceeded { .. } => ErrorCode::BudgetExceeded,
            GeneratorError::NativeEntryNotRegistered(_) => ErrorCode::NativeEntryNotRegistered,
            GeneratorError::SandboxUnavailable(_) => ErrorCode::SandboxUnavailable,
            GeneratorError::NetworkUnsupported { .. } => ErrorCode::NetworkUnsupported,
            GeneratorError::CandidateTransport(_) => ErrorCode::CandidateTransport,
            GeneratorError::ArtifactValidation(_) => ErrorCode::ArtifactValidation,
            GeneratorError::GeneratorFailed(_) => ErrorCode::GeneratorFailed,
            GeneratorError::DerivativeRecipeMismatch { .. } => ErrorCode::DerivativeRecipeMismatch,
            GeneratorError::Store(_) => ErrorCode::GeneratorStoreError,
            GeneratorError::Recipe(_) => ErrorCode::RecipeError,
            GeneratorError::SandboxCompositionUnsupported { .. } => {
                ErrorCode::SandboxCompositionUnsupported
            }
        }
    }
}

impl From<StoreError> for GeneratorError {
    fn from(error: StoreError) -> Self {
        GeneratorError::Store(error)
    }
}

impl From<RecipeError> for GeneratorError {
    fn from(error: RecipeError) -> Self {
        GeneratorError::Recipe(error)
    }
}

/// Cooperative cancellation token handed to native implementors.
/// Checked between generation steps; also the carrier of the
/// wall-clock deadline derived from the manifest budget.
pub struct CancellationToken {
    deadline: Instant,
    cancelled: AtomicBool,
}

impl CancellationToken {
    /// A token expiring after `timeout`.
    pub fn with_timeout(timeout: Duration) -> Self {
        Self {
            deadline: Instant::now() + timeout,
            cancelled: AtomicBool::new(false),
        }
    }

    /// Request cancellation (cooperative implementors stop at
    /// their next [`CancellationToken::check`]).
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    /// Whether cancellation was requested or the deadline passed.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst) || Instant::now() >= self.deadline
    }

    /// Fail with a budget diagnostic when cancelled/expired.
    pub fn check(&self, generator: &str) -> Result<(), GeneratorError> {
        if self.is_cancelled() {
            return Err(GeneratorError::BudgetExceeded {
                generator: generator.to_string(),
                message: "cancellation requested or timeout deadline reached \
                          (cooperative budget check between generation steps)"
                    .to_string(),
            });
        }
        Ok(())
    }
}

/// Typed, hash-pinned reference to one produced candidate
/// (TASK-265): the LEGO connector between composition steps.
/// A consumer step names the producer step and the artifact
/// kind it expects; the composition layer resolves the
/// reference against the candidate that step actually
/// produced in this run (kind + optional SHA-256 pin checked
/// before the consumer executes) and hands the consumer the
/// resolved bytes — never an opaque caller-supplied copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypedArtifactRef {
    /// Composition step that produced the referenced artifact.
    pub step_id: String,
    /// Generator that produced it.
    pub generator_id: String,
    /// Generator version that produced it.
    pub version: String,
    /// Artifact kind (producer's effective output kind).
    pub kind: String,
    /// SHA-256 hex of the produced candidate bytes.
    pub sha256_hex: String,
    /// Candidate size in bytes.
    pub size_bytes: usize,
}

/// One typed input artifact resolved for a consumer run: the
/// reference it was resolved through plus the producer
/// candidate's bytes (held by the composition layer, in
/// memory only).
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedInputArtifact {
    /// Reference this artifact was resolved through.
    pub artifact_ref: TypedArtifactRef,
    /// Producer candidate bytes.
    pub bytes: Vec<u8>,
}

/// Everything one generator run receives: the mandatory seed and
/// the effective parameters (schema defaults applied).
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratorInput {
    /// Generator identifier.
    pub generator_id: String,
    /// Generator version string.
    pub version: String,
    /// Mandatory seed.
    pub seed: u64,
    /// Effective parameters after schema validation + defaults.
    pub parameters: Value,
    /// Typed input artifacts resolved by the composition
    /// layer (TASK-265). Empty for a standalone run.
    /// Consumers declaring a manifest `input_kind` read their
    /// referenced producer's bytes here; the sandbox lane
    /// rejects a non-empty set typed (see
    /// [`GeneratorError::SandboxCompositionUnsupported`]).
    pub inputs: Vec<ResolvedInputArtifact>,
}

/// An in-process (`native` class) generator implementor.
pub trait NativeGenerator: Send + Sync {
    /// Build the complete candidate, honouring `token` between
    /// steps. Returning a candidate larger than the manifest
    /// budget is reported by the caller as a budget error.
    fn generate(
        &self,
        input: &GeneratorInput,
        token: &CancellationToken,
    ) -> Result<Vec<u8>, GeneratorError>;
}

/// One produced candidate with its content hash.
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedCandidate {
    /// Generator identifier.
    pub generator_id: String,
    /// Generator version string.
    pub version: String,
    /// Seed used.
    pub seed: u64,
    /// Candidate bytes.
    pub bytes: Vec<u8>,
    /// Lowercase SHA-256 hex of `bytes` (same encoding as C02).
    pub sha256_hex: String,
    /// Validated sandbox artifact receipt (TASK-239); `None`
    /// for the native class, which has no transport receipt.
    pub artifact_receipt: Option<sandbox::ArtifactReceipt>,
    /// Effective typed-composition output kind of this
    /// candidate (TASK-265).
    pub output_kind: String,
    /// Typed input references this run consumed (TASK-265);
    /// empty for a standalone run.
    pub input_refs: Vec<TypedArtifactRef>,
}

/// Request to execute a generator and publish its candidate as a
/// C02 derivative (atomically; failure preserves the published
/// artifact).
#[derive(Debug, Clone, PartialEq)]
pub struct GenerateAndPublishRequest {
    /// Installed generator id.
    pub generator_id: String,
    /// Derivative id to bind/publish.
    pub derivative_id: String,
    /// Mandatory seed (`None` is a typed error, nothing runs).
    pub seed: Option<u64>,
    /// Parameters to validate against the declared schema.
    pub parameters: Value,
    /// Optimistic C02 revision gate (same rule as
    /// `RecipeRegistry::regenerate`).
    pub expected_revision: Option<u64>,
    /// Publication timestamp recorded by C02.
    pub published_at: Timestamp,
}

/// Outcome of a successful publication.
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratorPublishOutcome {
    /// Generator that produced the candidate.
    pub generator_id: String,
    /// Derivative that was published.
    pub derivative_id: DerivativeId,
    /// SHA-256 hex of the published candidate bytes.
    pub sha256_hex: String,
    /// C02 publish outcome (fingerprint, revision, cache state).
    pub publish: PublishOutcome,
    /// Validated sandbox artifact receipt (TASK-239), persisted
    /// with the candidate as provenance; `None` for native.
    pub artifact_receipt: Option<sandbox::ArtifactReceipt>,
}

/// Outcome of an uninstall (see the fixed policy in the module
/// docs): the generator is gone, published candidates stay intact,
/// and the affected derivatives are listed for the caller.
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratorUninstallOutcome {
    /// Removed generator id.
    pub id: String,
    /// Derivatives bound to this generator's recipe at uninstall
    /// time. Their published bytes remain readable via C02.
    pub affected_derivative_ids: Vec<DerivativeId>,
}

/// Parse generator-manifest bytes.
///
/// A manifest *without* a `parameters_schema` field fails here
/// with an explicit absent-schema diagnostic (serde's missing
/// field error is rephrased so callers can tell "schema ausente"
/// apart from the present-but-malformed schemas that
/// [`GeneratorManifest::validate`] rejects via
/// [`validate_parameters_schema`]).
pub fn parse_generator_manifest(bytes: &[u8]) -> Result<GeneratorManifest, GeneratorError> {
    serde_json::from_slice(bytes).map_err(|e| {
        let detail = e.to_string();
        if detail.contains("missing field `parameters_schema`") {
            GeneratorError::InvalidManifest(
                "parameters_schema is absent (required field): a generator manifest \
                 must declare its parameters schema; absent is not malformed — \
                 declare {} (unconstrained) or a schema object to proceed"
                    .to_string(),
            )
        } else {
            GeneratorError::InvalidManifest(format!("not a valid generator manifest: {detail}"))
        }
    })
}

fn invalid_param(field: &str, reason: impl Into<String>) -> GeneratorError {
    GeneratorError::InvalidParameter {
        field: field.to_string(),
        reason: reason.into(),
    }
}

fn manifest_id_error(e: super::kit::KitError) -> GeneratorError {
    match e {
        super::kit::KitError::InvalidManifest(m) => GeneratorError::InvalidManifest(m),
        other => GeneratorError::InvalidManifest(other.to_string()),
    }
}

impl GeneratorManifest {
    /// Structural validation, independent of host versions and of
    /// which native implementors are registered.
    pub fn validate(&self) -> Result<(), GeneratorError> {
        super::kit::validate_id(&self.id).map_err(manifest_id_error)?;
        if SemVer::parse(&self.version).is_none() {
            return Err(GeneratorError::InvalidManifest(format!(
                "invalid generator version '{}': expected MAJOR.MINOR.PATCH",
                self.version
            )));
        }
        if self.algorithm_version == 0 {
            return Err(GeneratorError::InvalidManifest(
                "algorithm_version must be >= 1".to_string(),
            ));
        }
        if self.required_domain_version.is_empty() {
            return Err(GeneratorError::InvalidManifest(
                "required_domain_version must not be empty".to_string(),
            ));
        }
        if self.entry.is_empty() {
            return Err(GeneratorError::InvalidManifest(
                "entry must not be empty".to_string(),
            ));
        }
        if self.budget.timeout_ms == 0 || self.budget.timeout_ms > MAX_TIMEOUT_MS {
            return Err(GeneratorError::InvalidManifest(format!(
                "budget.timeout_ms must be in 1..={MAX_TIMEOUT_MS}, got {}",
                self.budget.timeout_ms
            )));
        }
        if self.budget.max_output_bytes == 0 {
            return Err(GeneratorError::InvalidManifest(
                "budget.max_output_bytes must be >= 1".to_string(),
            ));
        }
        match self.class {
            GeneratorClass::Native => {
                if self.budget.max_output_bytes > MAX_NATIVE_OUTPUT_BYTES {
                    return Err(GeneratorError::InvalidManifest(format!(
                        "budget.max_output_bytes {} exceeds the native candidate cap {MAX_NATIVE_OUTPUT_BYTES}",
                        self.budget.max_output_bytes
                    )));
                }
            }
            GeneratorClass::Sandbox => {
                let p = std::path::Path::new(&self.entry);
                let escapes = p.is_absolute()
                    || p.components().any(|c| {
                        matches!(
                            c,
                            std::path::Component::ParentDir
                                | std::path::Component::RootDir
                                | std::path::Component::Prefix(_)
                        )
                    });
                if escapes || !self.entry.ends_with(".js") {
                    return Err(GeneratorError::InvalidManifest(format!(
                        "sandbox entry must be a package-relative .js path inside the package: '{}'",
                        self.entry
                    )));
                }
                if self.budget.max_output_bytes > sandbox::MAX_SANDBOX_ARTIFACT_BYTES {
                    return Err(GeneratorError::InvalidManifest(format!(
                        "budget.max_output_bytes {} exceeds the sandbox artifact cap {} (TASK-239 file channel)",
                        self.budget.max_output_bytes,
                        sandbox::MAX_SANDBOX_ARTIFACT_BYTES
                    )));
                }
                if let Some(kind) = &self.artifact_kind {
                    if kind.is_empty() || kind.chars().any(|c| c.is_whitespace() || c.is_control())
                    {
                        return Err(GeneratorError::InvalidManifest(format!(
                            "artifact_kind must be a non-empty token without whitespace: '{kind}'"
                        )));
                    }
                }
            }
        }
        for (field, kind) in [
            ("input_kind", &self.input_kind),
            ("output_kind", &self.output_kind),
        ] {
            if let Some(kind) = kind {
                if kind.is_empty() || kind.chars().any(|c| c.is_whitespace() || c.is_control()) {
                    return Err(GeneratorError::InvalidManifest(format!(
                        "{field} must be a non-empty token without whitespace: '{kind}'"
                    )));
                }
            }
        }
        for dep in &self.dependencies {
            super::kit::validate_id(&dep.id).map_err(manifest_id_error)?;
            if let Some(min) = &dep.min_version {
                if SemVer::parse(min).is_none() {
                    return Err(GeneratorError::InvalidManifest(format!(
                        "invalid dependency min_version '{min}' for '{}'",
                        dep.id
                    )));
                }
            }
        }
        validate_parameters_schema(&self.parameters_schema)?;
        Ok(())
    }

    /// Effective typed-composition output kind (TASK-265):
    /// the declared `output_kind`, else the historical default
    /// `"generator-candidate"` every pre-composition manifest
    /// implicitly produced.
    pub fn effective_output_kind(&self) -> &str {
        self.output_kind
            .as_deref()
            .unwrap_or(sandbox::DEFAULT_ARTIFACT_KIND)
    }

    /// Host-compatibility gate (format/domain/dependencies),
    /// checked before any state changes, mirroring
    /// `super::kit::check_compatibility`.
    pub fn check_compatibility(
        &self,
        available: &dyn Fn(&str) -> Option<SemVer>,
    ) -> Result<(), GeneratorError> {
        if self.format_version != SUPPORTED_GENERATOR_FORMAT_VERSION {
            return Err(GeneratorError::Incompatible(format!(
                "generator '{}' needs manifest format_version {} but this host supports {}",
                self.id, self.format_version, SUPPORTED_GENERATOR_FORMAT_VERSION
            )));
        }
        if self.required_domain_version != SUPPORTED_DOMAIN_VERSION {
            return Err(GeneratorError::Incompatible(format!(
                "generator '{}' requires domain version '{}' but this host writes '{}'",
                self.id, self.required_domain_version, SUPPORTED_DOMAIN_VERSION
            )));
        }
        for dep in &self.dependencies {
            match available(&dep.id) {
                None => {
                    return Err(GeneratorError::Incompatible(format!(
                        "generator '{}' depends on '{}' which is not installed",
                        self.id, dep.id
                    )));
                }
                Some(found) => {
                    if let Some(min) = &dep.min_version {
                        let min_v = SemVer::parse(min).ok_or_else(|| {
                            GeneratorError::InvalidManifest(format!(
                                "invalid dependency min_version '{min}'"
                            ))
                        })?;
                        if (found.major, found.minor, found.patch)
                            < (min_v.major, min_v.minor, min_v.patch)
                        {
                            return Err(GeneratorError::Incompatible(format!(
                                "generator '{}' depends on '{}' >= {} but {} is installed",
                                self.id, dep.id, min, found
                            )));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Map this generator onto the existing extension model so it
    /// registers in the shared extension registry (no parallel
    /// registry): capability `recipes`; `write_assets` maps to
    /// recipes/write, otherwise recipes/read. Network and
    /// write-assets grants remain generator-specific (recorded in
    /// the installed record), so the extension manifest carries
    /// the coarse area/scope only.
    pub fn to_extension_manifest(&self) -> Result<ExtensionManifest, GeneratorError> {
        self.validate()?;
        let version = SemVer::parse(&self.version)
            .ok_or_else(|| GeneratorError::InvalidManifest("unparsable version".to_string()))?;
        let scope = if self.permissions.write_assets {
            PermissionScope::Write
        } else {
            PermissionScope::Read
        };
        Ok(ExtensionManifest::new(
            ExtensionId::new(self.id.clone()),
            version,
            vec![CapabilityDescriptor {
                kind: Capability::Recipes,
                description: Some(format!(
                    "Procedural generator '{}' ({:?})",
                    self.id, self.class
                )),
            }],
            vec![Permission::new(PermissionArea::Recipes, scope)],
        ))
    }
}

/// Property types supported by [`validate_and_apply_defaults`]
/// (and therefore by [`validate_parameters_schema`]).
const SUPPORTED_PROPERTY_TYPES: [&str; 6] =
    ["integer", "number", "string", "boolean", "array", "object"];

/// Validate a generator `parameters_schema` against the
/// supported JSON-Schema subset (TASK-430, DT-R6-14). This is
/// the single registration-time schema gate:
/// [`GeneratorManifest::validate`] calls it, and install /
/// hydration both go through `validate`, so a malformed schema
/// is rejected once — before any state changes — instead of
/// being silently ignored or rediscovered per generation.
/// [`validate_and_apply_defaults`] itself does not re-run this
/// check; it assumes a schema that passed registration.
///
/// # Absent vs malformed
///
/// - The `parameters_schema` *field* is required on the
///   manifest: absent is rejected at parse time by
///   [`parse_generator_manifest`] with an absent-schema
///   diagnostic. Present-but-null/non-object is *malformed*
///   and rejected here.
/// - An absent optional keyword (`type`, `properties`,
///   `required`, `additionalProperties`, or any per-property
///   keyword) means "unconstrained" and is valid — in
///   particular `{}` is a valid, unconstrained schema.
/// - A *present* supported keyword must be well-formed, or the
///   schema is rejected as [`GeneratorError::InvalidManifest`]:
///   root `type` other than `"object"`; non-boolean
///   `additionalProperties` (the schema-object form is outside
///   the subset); non-object `properties` or non-object /
///   empty-named property schemas; a `required` that is not an
///   array of unique non-empty strings, or that names a
///   parameter `properties` does not declare while
///   `additionalProperties` is `false` (unsatisfiable under
///   the generation semantics, which check additional
///   parameters before `required`); per-property `type`
///   outside the supported set; empty/non-array `enum`;
///   non-numeric `minimum`/`maximum` or `minimum > maximum`;
///   non-integer/negative `minLength`/`maxLength` or
///   `minLength > maxLength`; and a `default` that violates
///   its own property schema (checked by reusing
///   [`validate_value_against`], the same validator generation
///   applies to caller-supplied values).
/// - Keywords outside the supported list (annotations such as
///   `title`/`description`, or JSON-Schema features this host
///   does not enforce) are ignored, matching JSON Schema's own
///   treatment of unknown keywords. No second JSON-Schema
///   engine is introduced.
///
/// Generation semantics are unchanged for every schema this
/// accepts: `required` is checked against caller-supplied
/// parameters *before* defaults are materialized, so a schema
/// `default` never satisfies `required` — callers must supply
/// required parameters explicitly. A `required` name not
/// declared in `properties` remains valid when additional
/// parameters are allowed (the caller supplies it unchecked).
///
/// # Example
///
/// ```
/// use editor_application::extension::generator::validate_parameters_schema;
/// use serde_json::json;
///
/// let valid = json!({
///     "type": "object",
///     "additionalProperties": false,
///     "properties": {
///         "size": { "type": "integer", "minimum": 1, "maximum": 4, "default": 2 }
///     },
///     "required": []
/// });
/// assert!(validate_parameters_schema(&valid).is_ok());
///
/// // A default outside its own bounds is malformed, even
/// // though generation could mask it when a value is supplied.
/// let bad_default = json!({
///     "type": "object",
///     "properties": {
///         "size": { "type": "integer", "minimum": 1, "maximum": 4, "default": 9 }
///     }
/// });
/// assert!(validate_parameters_schema(&bad_default).is_err());
/// ```
pub fn validate_parameters_schema(schema: &Value) -> Result<(), GeneratorError> {
    let malformed = |reason: String| GeneratorError::InvalidManifest(reason);
    let obj = schema.as_object().ok_or_else(|| {
        malformed(
            "parameters_schema must be a JSON-schema object (present but malformed; \
             an absent parameters_schema field is rejected at parse time instead)"
                .to_string(),
        )
    })?;

    if let Some(root_type) = obj.get("type") {
        match root_type.as_str() {
            Some("object") => {}
            Some(other) => {
                return Err(malformed(format!(
                    "parameters_schema.type must be \"object\" (the parameters object), got '{other}'"
                )));
            }
            None => {
                return Err(malformed(format!(
                    "parameters_schema.type must be the string \"object\", got {root_type}"
                )));
            }
        }
    }

    if let Some(additional) = obj.get("additionalProperties") {
        if !additional.is_boolean() {
            return Err(malformed(format!(
                "parameters_schema.additionalProperties must be a boolean in the \
                 supported subset, got {additional}"
            )));
        }
    }

    let mut property_names: Vec<&str> = Vec::new();
    if let Some(props) = obj.get("properties") {
        let props = props.as_object().ok_or_else(|| {
            malformed("parameters_schema.properties must be an object".to_string())
        })?;
        for (name, sub) in props {
            if name.is_empty() {
                return Err(malformed(
                    "parameters_schema.properties must not declare an empty parameter name"
                        .to_string(),
                ));
            }
            property_names.push(name.as_str());
            validate_property_schema(name, sub)?;
        }
    }

    if let Some(required) = obj.get("required") {
        let entries = required.as_array().ok_or_else(|| {
            malformed("parameters_schema.required must be an array of parameter names".to_string())
        })?;
        let mut seen: Vec<&str> = Vec::with_capacity(entries.len());
        for entry in entries {
            let name = entry.as_str().filter(|s| !s.is_empty()).ok_or_else(|| {
                malformed(format!(
                    "parameters_schema.required entries must be non-empty strings, got {entry}"
                ))
            })?;
            if seen.contains(&name) {
                return Err(malformed(format!(
                    "parameters_schema.required lists '{name}' more than once"
                )));
            }
            seen.push(name);
        }
        // With additionalProperties: false the generator rejects
        // undeclared parameters before it checks required, so a
        // required name outside properties could never be
        // satisfied: the schema is malformed, not merely strict.
        if obj.get("additionalProperties") == Some(&Value::Bool(false)) {
            for name in &seen {
                if !property_names.contains(name) {
                    return Err(malformed(format!(
                        "parameters_schema.required names '{name}' which is not declared \
                         in properties while additionalProperties is false (unsatisfiable)"
                    )));
                }
            }
        }
    }
    Ok(())
}

fn validate_property_schema(name: &str, sub: &Value) -> Result<(), GeneratorError> {
    let malformed = |reason: String| GeneratorError::InvalidManifest(reason);
    let obj = sub.as_object().ok_or_else(|| {
        malformed(format!(
            "parameters_schema property '{name}' schema must be an object"
        ))
    })?;

    if let Some(property_type) = obj.get("type") {
        match property_type.as_str() {
            Some(t) if SUPPORTED_PROPERTY_TYPES.contains(&t) => {}
            Some(other) => {
                return Err(malformed(format!(
                    "parameters_schema property '{name}' has unsupported type '{other}' \
                     (supported: {})",
                    SUPPORTED_PROPERTY_TYPES.join(", ")
                )));
            }
            None => {
                return Err(malformed(format!(
                    "parameters_schema property '{name}' type must be a string, got {property_type}"
                )));
            }
        }
    }

    if let Some(enum_values) = obj.get("enum") {
        let values = enum_values.as_array().ok_or_else(|| {
            malformed(format!(
                "parameters_schema property '{name}' enum must be an array"
            ))
        })?;
        if values.is_empty() {
            return Err(malformed(format!(
                "parameters_schema property '{name}' enum must not be empty"
            )));
        }
    }

    let minimum = bound_f64(name, obj, "minimum")?;
    let maximum = bound_f64(name, obj, "maximum")?;
    if let (Some(min), Some(max)) = (minimum, maximum) {
        if min > max {
            return Err(malformed(format!(
                "parameters_schema property '{name}' minimum {min} exceeds maximum {max}"
            )));
        }
    }

    let min_len = bound_len(name, obj, "minLength")?;
    let max_len = bound_len(name, obj, "maxLength")?;
    if let (Some(min), Some(max)) = (min_len, max_len) {
        if min > max {
            return Err(malformed(format!(
                "parameters_schema property '{name}' minLength {min} exceeds maxLength {max}"
            )));
        }
    }

    if let Some(default) = obj.get("default") {
        validate_value_against(name, sub, default).map_err(|e| {
            malformed(format!(
                "parameters_schema property '{name}' default violates its own schema: {e}"
            ))
        })?;
    }
    Ok(())
}

fn bound_f64(
    property: &str,
    obj: &serde_json::Map<String, Value>,
    keyword: &str,
) -> Result<Option<f64>, GeneratorError> {
    match obj.get(keyword) {
        None => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|n| n.is_finite())
            .map(Some)
            .ok_or_else(|| {
                GeneratorError::InvalidManifest(format!(
                    "parameters_schema property '{property}' {keyword} must be a finite number, got {v}"
                ))
            }),
    }
}

fn bound_len(
    property: &str,
    obj: &serde_json::Map<String, Value>,
    keyword: &str,
) -> Result<Option<u64>, GeneratorError> {
    match obj.get(keyword) {
        None => Ok(None),
        Some(v) => v.as_u64().map(Some).ok_or_else(|| {
            GeneratorError::InvalidManifest(format!(
                "parameters_schema property '{property}' {keyword} must be a \
                 non-negative integer, got {v}"
            ))
        }),
    }
}

/// Validate `params` against the supported JSON-Schema subset and
/// materialize schema defaults. Schema *well-formedness* is a
/// registration-time concern ([`validate_parameters_schema`],
/// run once via [`GeneratorManifest::validate`]); this function
/// assumes a registered schema and validates only the supplied
/// values (plus any default it materializes). Supported keywords: `type`
/// (`object`/`integer`/`number`/`string`/`boolean`/`array`),
/// `properties`, `required`, `additionalProperties: false`,
/// `minimum`/`maximum`, `minLength`/`maxLength`, `enum`, and
/// `default`. Anything outside the schema is a typed
/// [`GeneratorError::InvalidParameter`] and the caller must not
/// execute the generator. Returns the effective parameters object
/// (defaults filled), which is what fingerprints and generators
/// see, so "absent" and "explicitly the default" coincide.
pub fn validate_and_apply_defaults(
    schema: &Value,
    params: &Value,
) -> Result<Value, GeneratorError> {
    let schema_obj = schema.as_object().ok_or_else(|| {
        GeneratorError::InvalidManifest("parameters_schema must be an object".to_string())
    })?;
    let params_obj = params.as_object().ok_or_else(|| {
        GeneratorError::InvalidManifest("parameters must be a JSON object".to_string())
    })?;
    let properties = schema_obj
        .get("properties")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let required: Vec<String> = schema_obj
        .get("required")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let additional_forbidden = schema_obj
        .get("additionalProperties")
        .and_then(Value::as_bool)
        == Some(false);

    if additional_forbidden {
        for key in params_obj.keys() {
            if !properties.contains_key(key) {
                return Err(invalid_param(
                    key,
                    "parameter is not declared in the generator schema (additionalProperties: false)",
                ));
            }
        }
    }
    let mut effective = serde_json::Map::new();
    for (key, value) in params_obj {
        if let Some(sub) = properties.get(key) {
            validate_value_against(key, sub, value)?;
        }
        effective.insert(key.clone(), value.clone());
    }
    for name in &required {
        if !effective.contains_key(name) {
            return Err(invalid_param(
                name,
                "required parameter is missing (no schema default can satisfy it here)",
            ));
        }
    }
    for (name, sub) in &properties {
        if !effective.contains_key(name) {
            if let Some(default) = sub.get("default") {
                validate_value_against(name, sub, default)?;
                effective.insert(name.clone(), default.clone());
            }
        }
    }
    Ok(Value::Object(effective))
}

fn validate_value_against(field: &str, sub: &Value, value: &Value) -> Result<(), GeneratorError> {
    if let Some(enum_values) = sub.get("enum").and_then(Value::as_array) {
        if !enum_values.contains(value) {
            return Err(invalid_param(
                field,
                format!("value {value} is not one of the schema enum {enum_values:?}"),
            ));
        }
    }
    match sub.get("type").and_then(Value::as_str) {
        Some("integer") => {
            let n = value
                .as_i64()
                .or_else(|| value.as_u64().and_then(|u| i64::try_from(u).ok()));
            // Reject non-integral floats explicitly (as_i64 would
            // silently accept 1.5? No: serde_json as_i64 returns
            // None for floats with a fraction... it returns None
            // for any f64. The explicit check keeps the message
            // precise for float inputs.)
            if value.as_f64().is_some() && value.as_i64().is_none() && value.as_u64().is_none() {
                return Err(invalid_param(
                    field,
                    format!("expected integer, got {value}"),
                ));
            }
            let n =
                n.ok_or_else(|| invalid_param(field, format!("expected integer, got {value}")))?;
            check_numeric_bounds(field, sub, n as f64)?;
        }
        Some("number") => {
            let n = value
                .as_f64()
                .ok_or_else(|| invalid_param(field, format!("expected number, got {value}")))?;
            if !n.is_finite() {
                return Err(invalid_param(field, "number must be finite"));
            }
            check_numeric_bounds(field, sub, n)?;
        }
        Some("string") => {
            let s = value
                .as_str()
                .ok_or_else(|| invalid_param(field, format!("expected string, got {value}")))?;
            if let Some(min) = sub.get("minLength").and_then(Value::as_u64) {
                if (s.chars().count() as u64) < min {
                    return Err(invalid_param(
                        field,
                        format!("string shorter than minLength {min}"),
                    ));
                }
            }
            if let Some(max) = sub.get("maxLength").and_then(Value::as_u64) {
                if (s.chars().count() as u64) > max {
                    return Err(invalid_param(
                        field,
                        format!("string longer than maxLength {max}"),
                    ));
                }
            }
        }
        Some("boolean") => {
            if !value.is_boolean() {
                return Err(invalid_param(
                    field,
                    format!("expected boolean, got {value}"),
                ));
            }
        }
        Some("array") => {
            if !value.is_array() {
                return Err(invalid_param(field, format!("expected array, got {value}")));
            }
        }
        Some("object") => {
            if !value.is_object() {
                return Err(invalid_param(
                    field,
                    format!("expected object, got {value}"),
                ));
            }
        }
        Some(other) => {
            return Err(invalid_param(
                field,
                format!("unsupported schema type '{other}'"),
            ));
        }
        None => {}
    }
    Ok(())
}

fn check_numeric_bounds(field: &str, sub: &Value, n: f64) -> Result<(), GeneratorError> {
    if let Some(min) = sub.get("minimum").and_then(Value::as_f64) {
        if n < min {
            return Err(invalid_param(
                field,
                format!("value {n} is below minimum {min}"),
            ));
        }
    }
    if let Some(max) = sub.get("maximum").and_then(Value::as_f64) {
        if n > max {
            return Err(invalid_param(
                field,
                format!("value {n} is above maximum {max}"),
            ));
        }
    }
    Ok(())
}

/// Runtime generator registry: installed generators (hydrated
/// from the project store, like kits), the native implementors
/// available in this process, and the sandbox configuration.
/// Registration of each installed generator in the shared
/// extension registry is the caller's pairing at install/hydrate
/// time (see [`install_generator`]/[`hydrate_generators`]), so
/// discovery through `ExtensionRegistry` keeps working.
#[derive(Default)]
pub struct GeneratorRegistry {
    installed: BTreeMap<String, InstalledGenerator>,
    scripts: HashMap<String, Vec<u8>>,
    native: HashMap<String, Arc<dyn NativeGenerator>>,
    sandbox_config: sandbox::SandboxConfig,
}

impl GeneratorRegistry {
    /// An empty registry (no native implementors).
    pub fn empty() -> Self {
        Self::default()
    }

    /// Registry with the shipped built-in native implementors
    /// (the platformer fragment generator over the platformer
    /// kit primitives, the nine C10 rig-template generators
    /// from [`rig_templates`], the C13 character blueprint
    /// from [`character_blueprint`], the C20 procedural
    /// audio synth from [`audio_synth`], and the TASK-265
    /// typed-composition consumers: rig-studio-from-bundle
    /// from [`rig_templates`] and the motion-clip baker from
    /// [`motion_clip`]).
    pub fn with_builtins() -> Self {
        let mut registry = Self::empty();
        registry.register_native(
            platformer::NATIVE_ENTRY,
            Arc::new(platformer::PlatformerFragmentGenerator),
        );
        rig_templates::register_rig_template_generators(&mut registry);
        rig_templates::register_rig_studio_generator(&mut registry);
        character_blueprint::register_character_blueprint_generator(&mut registry);
        audio_synth::register_audio_synth_generator(&mut registry);
        motion_clip::register_motion_clip_generator(&mut registry);
        registry
    }

    /// Register (or replace) a native implementor by dispatch key.
    pub fn register_native(&mut self, entry: &str, implementor: Arc<dyn NativeGenerator>) {
        self.native.insert(entry.to_string(), implementor);
    }

    /// Whether a native implementor exists for `entry`.
    pub fn has_native(&self, entry: &str) -> bool {
        self.native.contains_key(entry)
    }

    /// Configure the sandbox runtime used by `sandbox` generators.
    pub fn set_sandbox_config(&mut self, config: sandbox::SandboxConfig) {
        self.sandbox_config = config;
    }

    /// Sandbox configuration currently in effect.
    pub fn sandbox_config(&self) -> &sandbox::SandboxConfig {
        &self.sandbox_config
    }

    /// Installed record for `id`, if present.
    pub fn get(&self, id: &str) -> Option<&InstalledGenerator> {
        self.installed.get(id)
    }

    /// Installed generator ids, in key order.
    pub fn ids(&self) -> Vec<String> {
        self.installed.keys().cloned().collect()
    }

    /// Number of installed generators.
    pub fn len(&self) -> usize {
        self.installed.len()
    }

    /// Whether no generator is installed.
    pub fn is_empty(&self) -> bool {
        self.installed.is_empty()
    }

    fn insert_installed(&mut self, record: InstalledGenerator, script: Option<Vec<u8>>) {
        self.installed
            .insert(record.manifest.id.clone(), record.clone());
        if let Some(bytes) = script {
            self.scripts.insert(record.manifest.id.clone(), bytes);
        }
    }
}

/// Store path of an installed generator record.
pub fn installed_generator_path(id: &str) -> String {
    format!("{INSTALLED_GENERATORS_PREFIX}{id}.generator.json")
}

/// Store path of an installed sandbox entry script.
pub fn installed_script_path(id: &str) -> String {
    format!("{INSTALLED_GENERATORS_PREFIX}{id}.script.js")
}

/// Read every persisted generator record from the store, sorted by id.
pub fn read_installed_generators(
    store: &dyn ProjectStore,
) -> Result<Vec<InstalledGenerator>, GeneratorError> {
    let entries = store.list(INSTALLED_GENERATORS_PREFIX)?;
    let mut out = Vec::new();
    for entry in entries {
        if !entry.path.ends_with(".generator.json") {
            continue;
        }
        let bytes = store.read(&entry.path)?;
        let record: InstalledGenerator = serde_json::from_slice(&bytes).map_err(|e| {
            GeneratorError::InvalidManifest(format!(
                "stored generator at '{}' is corrupt: {e}",
                entry.path
            ))
        })?;
        record.manifest.validate()?;
        out.push(record);
    }
    out.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    Ok(out)
}

/// Hydrate `registry` (and the shared extension registry) from
/// the store. Sandbox scripts are loaded alongside their records.
pub fn hydrate_generators(
    store: &dyn ProjectStore,
    registry: &mut GeneratorRegistry,
    extensions: &mut dyn ExtensionRegistryPort,
) -> Result<Vec<InstalledGenerator>, GeneratorError> {
    let records = read_installed_generators(store)?;
    for record in &records {
        let script_path = installed_script_path(&record.manifest.id);
        let script = if record.manifest.class == GeneratorClass::Sandbox {
            if store.exists(&script_path)? {
                Some(store.read(&script_path)?)
            } else {
                None
            }
        } else {
            None
        };
        registry.insert_installed(record.clone(), script);
        if extensions.get(&record.manifest.id).is_none() {
            extensions
                .register(record.manifest.to_extension_manifest()?)
                .map_err(extension_error_to_generator)?;
        }
    }
    Ok(records)
}

fn extension_error_to_generator(e: editor_model::extension::ExtensionError) -> GeneratorError {
    use editor_model::extension::ExtensionError as E;
    match e {
        E::DuplicateId(id) => GeneratorError::DuplicateId(id.0),
        E::NotFound(id) => GeneratorError::NotFound(id.0),
        E::PermissionDenied { .. } => GeneratorError::PermissionDenied(e.to_string()),
        other => GeneratorError::InvalidManifest(other.to_string()),
    }
}

/// Install a generator from manifest bytes (plus its entry script
/// bytes for the sandbox class) into the project store, the
/// shared extension registry and the in-memory generator registry.
///
/// Rejection — invalid manifest, unsupported format/domain,
/// unsatisfied dependency, duplicate id, native entry with no
/// registered implementor, missing sandbox script, or a declared
/// permission the installer did not grant — happens *before* any
/// mutation, so a rejected install leaves no half-installed
/// generator. A store failure rolls the registrations back
/// (mirroring `install_kit`).
pub fn install_generator(
    store: &dyn ProjectStore,
    extensions: &mut dyn ExtensionRegistryPort,
    registry: &mut GeneratorRegistry,
    manifest_bytes: &[u8],
    script_bytes: Option<&[u8]>,
    grants: PermissionGrants,
) -> Result<GeneratorSummary, GeneratorError> {
    let manifest = parse_generator_manifest(manifest_bytes)?;
    manifest.validate()?;

    if manifest.permissions.network && !grants.network {
        return Err(GeneratorError::PermissionDenied(format!(
            "generator '{}' declares network access but the installer did not grant it; \
             installation without the required grants is denied",
            manifest.id
        )));
    }
    if manifest.permissions.write_assets && !grants.write_assets {
        return Err(GeneratorError::PermissionDenied(format!(
            "generator '{}' declares write_assets but the installer did not grant it; \
             installation without the required grants is denied",
            manifest.id
        )));
    }
    match manifest.class {
        GeneratorClass::Native => {
            if script_bytes.is_some() {
                return Err(GeneratorError::InvalidManifest(
                    "native generators take no entry script (entry is a dispatch key)".to_string(),
                ));
            }
            if !registry.has_native(&manifest.entry) {
                return Err(GeneratorError::NativeEntryNotRegistered(
                    manifest.entry.clone(),
                ));
            }
        }
        GeneratorClass::Sandbox => match script_bytes {
            Some(bytes) if !bytes.is_empty() => {}
            _ => {
                return Err(GeneratorError::InvalidManifest(format!(
                    "sandbox generator '{}' requires its '{}' entry script bytes at install",
                    manifest.id, manifest.entry
                )));
            }
        },
    }

    let path = installed_generator_path(&manifest.id);
    if store.exists(&path)? || registry.get(&manifest.id).is_some() {
        return Err(GeneratorError::DuplicateId(manifest.id.clone()));
    }

    hydrate_generators(store, registry, extensions)?;
    let available = |id: &str| -> Option<SemVer> {
        registry
            .get(id)
            .and_then(|r| SemVer::parse(&r.manifest.version))
            .or_else(|| extensions.get(id).and_then(|m| Some(m.version)))
            .or_else(|| {
                read_installed_kits(store)
                    .ok()?
                    .into_iter()
                    .find(|k| k.id == id)
                    .and_then(|k| SemVer::parse(&k.version))
            })
    };
    manifest.check_compatibility(&available)?;

    let record = InstalledGenerator {
        manifest: manifest.clone(),
        grants,
        trust: "local-authorized".to_string(),
    };
    extensions
        .register(manifest.to_extension_manifest()?)
        .map_err(extension_error_to_generator)?;
    let script_path = installed_script_path(&manifest.id);
    let rollback = |extensions: &mut dyn ExtensionRegistryPort| {
        let _ = extensions.unregister(&manifest.id);
        let _ = store.delete(&path);
        let _ = store.delete(&script_path);
    };
    if let (GeneratorClass::Sandbox, Some(bytes)) = (manifest.class, script_bytes) {
        if let Err(error) = store.write(&script_path, bytes, true) {
            rollback(extensions);
            return Err(GeneratorError::Store(error));
        }
    }
    let bytes = {
        let mut text =
            serde_json::to_string_pretty(&record).expect("an InstalledGenerator serializes");
        text.push('\n');
        text.into_bytes()
    };
    if let Err(error) = store.write(&path, &bytes, true) {
        rollback(extensions);
        return Err(GeneratorError::Store(error));
    }
    registry.insert_installed(record, script_bytes.map(|b| b.to_vec()));
    Ok(GeneratorSummary::from(&manifest))
}

/// Install from a local package directory holding
/// `generator.json` (and, for sandbox, the entry script). The
/// caller is responsible for authorizing the source location
/// (the CLI uses `ensure_source_within_project`, like kits).
#[cfg(not(target_arch = "wasm32"))]
pub fn install_generator_from_dir(
    store: &dyn ProjectStore,
    extensions: &mut dyn ExtensionRegistryPort,
    registry: &mut GeneratorRegistry,
    source_dir: &std::path::Path,
    grants: PermissionGrants,
) -> Result<GeneratorSummary, GeneratorError> {
    let manifest_bytes = std::fs::read(source_dir.join("generator.json")).map_err(|e| {
        GeneratorError::InvalidManifest(format!(
            "cannot read generator manifest {}: {e}",
            source_dir.join("generator.json").display()
        ))
    })?;
    let manifest = parse_generator_manifest(&manifest_bytes)?;
    let script = if manifest.class == GeneratorClass::Sandbox {
        let script_path = source_dir.join(&manifest.entry);
        Some(std::fs::read(&script_path).map_err(|e| {
            GeneratorError::InvalidManifest(format!(
                "cannot read sandbox entry {}: {e}",
                script_path.display()
            ))
        })?)
    } else {
        None
    };
    install_generator(
        store,
        extensions,
        registry,
        &manifest_bytes,
        script.as_deref(),
        grants,
    )
}

/// List installed generators (hydrating from the store first).
pub fn list_generators(
    store: &dyn ProjectStore,
    registry: &mut GeneratorRegistry,
    extensions: &mut dyn ExtensionRegistryPort,
) -> Result<Vec<GeneratorSummary>, GeneratorError> {
    Ok(hydrate_generators(store, registry, extensions)?
        .iter()
        .map(|r| GeneratorSummary::from(&r.manifest))
        .collect())
}

/// Describe one installed generator, schema included (the
/// discovery payload for SDK/MCP clients). Absent ids are a
/// typed `NotFound`.
pub fn describe_generator(
    store: &dyn ProjectStore,
    registry: &mut GeneratorRegistry,
    extensions: &mut dyn ExtensionRegistryPort,
    id: &str,
) -> Result<GeneratorDescription, GeneratorError> {
    hydrate_generators(store, registry, extensions)?;
    let record = registry
        .get(id)
        .ok_or_else(|| GeneratorError::NotFound(id.to_string()))?;
    Ok(GeneratorDescription::from(record))
}

/// Uninstall a generator under the fixed policy (module docs):
/// registration + persisted record/script are removed; published
/// C02 candidates stay intact and readable; the derivatives bound
/// to this generator's recipe are listed in the outcome. Unknown
/// ids are a typed `NotFound`, never a phantom resolve.
pub fn uninstall_generator(
    store: &dyn ProjectStore,
    extensions: &mut dyn ExtensionRegistryPort,
    registry: &mut GeneratorRegistry,
    recipes: &RecipeRegistry,
    id: &str,
) -> Result<GeneratorUninstallOutcome, GeneratorError> {
    super::kit::validate_id(id).map_err(manifest_id_error)?;
    hydrate_generators(store, registry, extensions)?;
    if registry.get(id).is_none() {
        return Err(GeneratorError::NotFound(id.to_string()));
    }
    let recipe_id = RecipeId::new(id);
    let mut affected: Vec<DerivativeId> = recipes
        .derivative_ids()
        .into_iter()
        .filter(|d| {
            recipes
                .derivative(d)
                .is_some_and(|r| r.binding.recipe_id == recipe_id)
        })
        .collect();
    affected.sort();
    let path = installed_generator_path(id);
    if store.exists(&path)? {
        store.delete(&path)?;
    }
    let script_path = installed_script_path(id);
    if store.exists(&script_path)? {
        store.delete(&script_path)?;
    }
    registry.installed.remove(id);
    registry.scripts.remove(id);
    let _ = extensions.unregister(id);
    Ok(GeneratorUninstallOutcome {
        id: id.to_string(),
        affected_derivative_ids: affected,
    })
}

fn resolved_installed(
    registry: &GeneratorRegistry,
    id: &str,
) -> Result<InstalledGenerator, GeneratorError> {
    registry
        .get(id)
        .cloned()
        .ok_or_else(|| GeneratorError::NotFound(id.to_string()))
}

/// Prepare one execution: resolve the installed generator, enforce
/// the mandatory seed, validate parameters against the schema and
/// materialize defaults. Every failure here is typed and happens
/// before the generator is executed.
fn prepare_input(
    record: &InstalledGenerator,
    seed: Option<u64>,
    parameters: &Value,
    inputs: Vec<ResolvedInputArtifact>,
) -> Result<GeneratorInput, GeneratorError> {
    let seed = seed.ok_or_else(|| GeneratorError::MissingSeed {
        generator: record.manifest.id.clone(),
    })?;
    let effective = validate_and_apply_defaults(&record.manifest.parameters_schema, parameters)?;
    Ok(GeneratorInput {
        generator_id: record.manifest.id.clone(),
        version: record.manifest.version.clone(),
        seed,
        parameters: effective,
        inputs,
    })
}

fn check_output_budget(manifest: &GeneratorManifest, bytes: &[u8]) -> Result<(), GeneratorError> {
    if bytes.len() > manifest.budget.max_output_bytes {
        return Err(GeneratorError::BudgetExceeded {
            generator: manifest.id.clone(),
            message: format!(
                "candidate is {} bytes, over the declared max_output_bytes {}",
                bytes.len(),
                manifest.budget.max_output_bytes
            ),
        });
    }
    Ok(())
}

/// Run a native implementor under its budget: the implementor
/// receives a [`CancellationToken`] (checked between its steps)
/// and the caller bounds the wait by the same wall-clock budget
/// plus a small grace for cooperative unwind. A non-cooperative
/// implementor that ignores the token is abandoned in its thread
/// (its result is dropped) instead of blocking the caller — the
/// thread owns only cloned input and cannot mutate shared state.
///
/// TASK-266: `external` is the caller's own token (e.g. an
/// experiment's). The wait polls it in short slices: when it
/// fires, the internal token handed to the implementor is
/// cancelled (a cooperative implementor unwinds at its next
/// check) and the caller returns at once instead of waiting
/// out the manifest budget. A candidate that races cancellation
/// and arrives first is still returned; discarding it is the
/// caller's decision (the experiment layer re-checks its token
/// before storing anything).
fn run_native(
    implementor: Arc<dyn NativeGenerator>,
    manifest: &GeneratorManifest,
    input: GeneratorInput,
    external: Option<&CancellationToken>,
) -> Result<Vec<u8>, GeneratorError> {
    let timeout = Duration::from_millis(manifest.budget.timeout_ms);
    let token = Arc::new(CancellationToken::with_timeout(timeout));
    let (tx, rx) = std::sync::mpsc::channel();
    let thread_token = Arc::clone(&token);
    let generator_id = manifest.id.clone();
    std::thread::spawn(move || {
        let _ = tx.send(implementor.generate(&input, &thread_token));
    });
    let deadline = Instant::now() + timeout + Duration::from_millis(250);
    loop {
        match rx.recv_timeout(Duration::from_millis(10)) {
            Ok(result) => return result,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if let Some(ext) = external {
                    if ext.is_cancelled() {
                        token.cancel();
                        return Err(GeneratorError::BudgetExceeded {
                            generator: generator_id,
                            message: "cancellation requested through the caller's token \
                                     during an active native generation; cooperative \
                                     token cancelled, implementor abandoned, no \
                                     candidate kept"
                                .to_string(),
                        });
                    }
                }
                if Instant::now() >= deadline {
                    token.cancel();
                    return Err(GeneratorError::BudgetExceeded {
                        generator: generator_id,
                        message: format!(
                            "native generator did not finish within {} ms (wall-clock budget; \
                             cooperative token cancelled, implementor abandoned)",
                            manifest.budget.timeout_ms
                        ),
                    });
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                token.cancel();
                return Err(GeneratorError::BudgetExceeded {
                    generator: generator_id,
                    message: "native generator thread ended without producing a \
                             candidate (implementor panicked or dropped its result); \
                             nothing was kept"
                        .to_string(),
                });
            }
        }
    }
}

/// Execute an installed generator once (no publication) and
/// return its candidate with the content hash. Deterministic:
/// same `(id, version, seed, effective parameters)` yields the
/// same `sha256_hex` (unless the manifest declares the seed
/// ignored, in which case different seeds coincide by design).
pub fn execute_candidate(
    registry: &GeneratorRegistry,
    generator_id: &str,
    seed: Option<u64>,
    parameters: &Value,
) -> Result<GeneratedCandidate, GeneratorError> {
    execute_candidate_with_inputs(registry, generator_id, seed, parameters, Vec::new())
}

/// Execute an installed generator once with typed input
/// artifacts (TASK-265 composition): each entry of `inputs`
/// is a producer candidate already resolved (and kind/hash
/// checked) by the composition layer. Native consumers read
/// them from [`GeneratorInput::inputs`]; a sandbox-class
/// generator handed inputs fails
/// [`GeneratorError::SandboxCompositionUnsupported`] before
/// anything executes. Same seed/parameters/inputs over
/// deterministic generators yield byte-identical candidates.
pub fn execute_candidate_with_inputs(
    registry: &GeneratorRegistry,
    generator_id: &str,
    seed: Option<u64>,
    parameters: &Value,
    inputs: Vec<ResolvedInputArtifact>,
) -> Result<GeneratedCandidate, GeneratorError> {
    execute_candidate_with_inputs_and_token(registry, generator_id, seed, parameters, inputs, None)
}

/// Execute a candidate with typed inputs while propagating a
/// caller-owned cancellation token into the active generation
/// (TASK-266): cancelling `external` stops the wait promptly —
/// a cooperative native implementor is signalled through its
/// own token, a sandbox harness child is killed — and the run
/// fails typed with no candidate kept. `None` preserves the
/// historical behaviour (manifest budget only).
pub fn execute_candidate_with_inputs_and_token(
    registry: &GeneratorRegistry,
    generator_id: &str,
    seed: Option<u64>,
    parameters: &Value,
    inputs: Vec<ResolvedInputArtifact>,
    external: Option<&CancellationToken>,
) -> Result<GeneratedCandidate, GeneratorError> {
    let record = resolved_installed(registry, generator_id)?;
    let input_refs: Vec<TypedArtifactRef> = inputs.iter().map(|i| i.artifact_ref.clone()).collect();
    let input = prepare_input(&record, seed, parameters, inputs)?;
    let (bytes, artifact_receipt) = run_generator(registry, &record, &input, external)?;
    check_output_budget(&record.manifest, &bytes)?;
    Ok(GeneratedCandidate {
        generator_id: record.manifest.id.clone(),
        version: record.manifest.version.clone(),
        seed: input.seed,
        sha256_hex: revision_of_bytes(&bytes),
        bytes,
        artifact_receipt,
        output_kind: record.manifest.effective_output_kind().to_string(),
        input_refs,
    })
}

fn run_generator(
    registry: &GeneratorRegistry,
    record: &InstalledGenerator,
    input: &GeneratorInput,
    external: Option<&CancellationToken>,
) -> Result<(Vec<u8>, Option<sandbox::ArtifactReceipt>), GeneratorError> {
    if record.manifest.class == GeneratorClass::Sandbox && !input.inputs.is_empty() {
        return Err(GeneratorError::SandboxCompositionUnsupported {
            generator: record.manifest.id.clone(),
        });
    }
    match record.manifest.class {
        GeneratorClass::Native => {
            let implementor = registry
                .native
                .get(&record.manifest.entry)
                .cloned()
                .ok_or_else(|| {
                    GeneratorError::NativeEntryNotRegistered(record.manifest.entry.clone())
                })?;
            run_native(implementor, &record.manifest, input.clone(), external)
                .map(|bytes| (bytes, None))
        }
        GeneratorClass::Sandbox => {
            if record.manifest.permissions.network {
                return Err(GeneratorError::NetworkUnsupported {
                    generator: record.manifest.id.clone(),
                });
            }
            if record.manifest.permissions.network && !record.grants.network {
                return Err(GeneratorError::PermissionDenied(format!(
                    "generator '{}' declares network access without a recorded grant",
                    record.manifest.id
                )));
            }
            let script = registry
                .scripts
                .get(&record.manifest.id)
                .cloned()
                .ok_or_else(|| {
                    GeneratorError::GeneratorFailed(format!(
                        "sandbox generator '{}' has no installed entry script",
                        record.manifest.id
                    ))
                })?;
            sandbox::run_sandbox_artifact(
                &registry.sandbox_config,
                &record.manifest,
                &script,
                input,
                external,
            )
            .map(|artifact| (artifact.bytes, Some(artifact.receipt)))
        }
    }
}

/// Synthetic C02 input asset carrying the full generation inputs
/// (generator, version, seed, effective parameters) as canonical
/// JSON bytes, so the C02 fingerprint covers seed and parameters
/// exactly like any other recipe input.
fn synthetic_input_asset_id(generator_id: &str) -> AssetId {
    AssetId::new(format!("generators/{generator_id}/input"))
}

fn synthetic_input_bytes(input: &GeneratorInput) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "generator": input.generator_id,
        "parameters": input.parameters,
        "seed": input.seed,
        "version": input.version,
    }))
    .expect("synthetic input always serializes")
}

/// C02 source asset id under which the validated sandbox receipt of
/// one derivative is persisted alongside its published candidate
/// (TASK-239 provenance; consumed as the derivative's typed
/// reference by TASK-240). Not a binding input: it never perturbs
/// the derivative fingerprint.
pub fn derivative_receipt_asset_id(generator_id: &str, derivative_id: &str) -> AssetId {
    AssetId::new(format!(
        "generators/{generator_id}/receipts/{derivative_id}"
    ))
}

/// The persisted sandbox receipt of a derivative, if one was
/// recorded at publication (TASK-240): `None` for derivatives that
/// were never published, were published by the native class (no
/// transport receipt), or whose receipt asset is absent/corrupt.
/// The derivative's recipe id is its generator id by construction
/// in [`execute_and_publish`].
pub fn derivative_receipt(
    recipes: &RecipeRegistry,
    derivative_id: &DerivativeId,
) -> Option<sandbox::ArtifactReceipt> {
    let record = recipes.derivative(derivative_id)?;
    let asset =
        derivative_receipt_asset_id(record.binding.recipe_id.as_str(), derivative_id.as_str());
    let bytes = recipes.source(&asset)?;
    serde_json::from_slice(bytes).ok()
}

/// Validate a derivative's persisted receipt against its currently
/// published candidate (TASK-240): size and SHA-256 must cover the
/// published bytes exactly, the algorithm version must match the
/// publication, and the attribution (generator, version, seed,
/// parameters hash) must match the synthetic input asset the
/// candidate was generated from. Any mismatch — including a missing
/// receipt or a republished candidate the receipt no longer
/// describes — is a typed [`GeneratorError::ArtifactValidation`]
/// rejection; nothing is mutated.
pub fn validate_derivative_receipt(
    recipes: &RecipeRegistry,
    derivative_id: &DerivativeId,
) -> Result<sandbox::ArtifactReceipt, GeneratorError> {
    let reject = |reason: String| GeneratorError::ArtifactValidation(reason);
    let record = recipes.derivative(derivative_id).ok_or_else(|| {
        GeneratorError::Recipe(RecipeError::DerivativeNotFound(derivative_id.clone()))
    })?;
    let published = record.published.as_ref().ok_or_else(|| {
        reject(format!(
            "derivative {derivative_id} has no published candidate to validate a receipt against"
        ))
    })?;
    let receipt = derivative_receipt(recipes, derivative_id).ok_or_else(|| {
        reject(format!(
            "no artifact receipt persisted for derivative {derivative_id}"
        ))
    })?;
    if receipt.size_bytes != published.content.len() as u64 {
        return Err(reject(format!(
            "derivative '{derivative_id}' receipt size mismatch: receipt declares {} bytes, \
             published candidate is {} bytes",
            receipt.size_bytes,
            published.content.len()
        )));
    }
    let computed = revision_of_bytes(&published.content);
    if !receipt.sha256_hex.eq_ignore_ascii_case(&computed) {
        return Err(reject(format!(
            "derivative '{derivative_id}' receipt hash mismatch: receipt declares {}, \
             published candidate hashes to {computed}",
            receipt.sha256_hex
        )));
    }
    if receipt.algorithm_version != published.algorithm_version {
        return Err(reject(format!(
            "derivative '{derivative_id}' receipt algorithm version {} does not match \
             published algorithm version {}",
            receipt.algorithm_version, published.algorithm_version
        )));
    }
    if receipt.generator_id != record.binding.recipe_id.as_str() {
        return Err(reject(format!(
            "derivative '{derivative_id}' receipt generator '{}' does not match its \
             bound recipe '{}'",
            receipt.generator_id,
            record.binding.recipe_id.as_str()
        )));
    }
    // Attribution must match the synthetic input asset the
    // candidate was generated from (seed + effective parameters).
    let input_asset = record.binding.input_asset_ids.first().ok_or_else(|| {
        reject(format!(
            "derivative '{derivative_id}' has no input asset to attribute its receipt against"
        ))
    })?;
    let input_bytes = recipes.source(input_asset).ok_or_else(|| {
        reject(format!(
            "derivative '{derivative_id}' synthetic input asset '{}' is not registered",
            input_asset.as_str()
        ))
    })?;
    let parsed: Value = serde_json::from_slice(input_bytes).map_err(|e| {
        reject(format!(
            "derivative '{derivative_id}' synthetic input asset is not valid JSON: {e}"
        ))
    })?;
    let field = |name: &str| {
        parsed.get(name).ok_or_else(|| {
            reject(format!(
                "synthetic input asset for '{derivative_id}' lacks '{name}'"
            ))
        })
    };
    let input = GeneratorInput {
        generator_id: field("generator")?
            .as_str()
            .ok_or_else(|| reject("synthetic input 'generator' is not a string".to_string()))?
            .to_string(),
        version: field("version")?
            .as_str()
            .ok_or_else(|| reject("synthetic input 'version' is not a string".to_string()))?
            .to_string(),
        seed: field("seed")?.as_u64().ok_or_else(|| {
            reject("synthetic input 'seed' is not an unsigned integer".to_string())
        })?,
        parameters: field("parameters")?.clone(),
        inputs: Vec::new(),
    };
    if receipt.generator_id != input.generator_id
        || receipt.version != input.version
        || receipt.seed != input.seed
    {
        return Err(reject(format!(
            "derivative '{derivative_id}' receipt attribution mismatch: receipt is for \
             {}/{} seed {}, synthetic input is {}/{} seed {}",
            receipt.generator_id,
            receipt.version,
            receipt.seed,
            input.generator_id,
            input.version,
            input.seed
        )));
    }
    let expected_params = sandbox::parameters_sha256_hex(&input);
    if !receipt
        .parameters_sha256_hex
        .eq_ignore_ascii_case(&expected_params)
    {
        return Err(reject(format!(
            "derivative '{derivative_id}' receipt parameters hash mismatch: receipt {}, \
             host computed {expected_params} from the synthetic input asset",
            receipt.parameters_sha256_hex
        )));
    }
    Ok(receipt)
}

/// C02 executor adapter: dispatch by the derivative's recipe id
/// (== generator id by construction in [`execute_and_publish`]).
/// Typed generator errors are stashed in `last_error` before the
/// stringly error return, so the caller can recover the exact
/// budget/permission diagnostic after C02 records `last_error`.
struct GeneratorRecipeExecutor<'a> {
    registry: &'a GeneratorRegistry,
    last_error: Arc<Mutex<Option<GeneratorError>>>,
    last_receipt: Arc<Mutex<Option<sandbox::ArtifactReceipt>>>,
}

impl RecipeExecutor for GeneratorRecipeExecutor<'_> {
    fn generate(&self, ctx: &RecipeContext) -> Result<Vec<u8>, String> {
        let fail = |e: GeneratorError| -> String {
            let message = e.to_string();
            if let Ok(mut slot) = self.last_error.lock() {
                *slot = Some(e);
            }
            message
        };
        // Seed + effective parameters travel in the synthetic
        // input asset bytes (binding params stay null), so
        // re-running an existing derivative with new inputs both
        // re-fingerprints and re-generates with the new inputs —
        // C02 has no rebinding API, and the source bytes are the
        // input channel it already fingerprints and hands over.
        let raw = ctx.inputs.first().map(|(_, bytes)| bytes.clone());
        let parsed: Option<Value> = raw.as_deref().and_then(|b| serde_json::from_slice(b).ok());
        let seed = parsed
            .as_ref()
            .and_then(|v| v.get("seed"))
            .and_then(Value::as_u64);
        let parameters = parsed
            .as_ref()
            .and_then(|v| v.get("parameters"))
            .cloned()
            .unwrap_or(Value::Null);
        let record = match resolved_installed(self.registry, ctx.recipe_id.as_str()) {
            Ok(r) => r,
            Err(e) => return Err(fail(e)),
        };
        let input = match prepare_input(&record, seed, &parameters, Vec::new()) {
            Ok(i) => i,
            Err(e) => return Err(fail(e)),
        };
        match run_generator(self.registry, &record, &input, None).and_then(|(bytes, receipt)| {
            check_output_budget(&record.manifest, &bytes).map(|()| (bytes, receipt))
        }) {
            Ok((bytes, receipt)) => {
                if let Some(receipt) = receipt {
                    if let Ok(mut slot) = self.last_receipt.lock() {
                        *slot = Some(receipt);
                    }
                }
                Ok(bytes)
            }
            Err(e) => Err(fail(e)),
        }
    }
}

/// Execute a generator and publish its candidate as a C02
/// derivative. Order of guarantees (mirroring C02): schema/seed
/// validation and permission checks first (typed errors, nothing
/// executed, nothing mutated); recipe/derivative binding second;
/// generation third (budget-enforced); atomic publication last —
/// on generation failure C02 records `last_error` and the
/// previously published candidate stays byte-for-byte intact.
pub fn execute_and_publish(
    registry: &GeneratorRegistry,
    recipes: &mut RecipeRegistry,
    request: &GenerateAndPublishRequest,
) -> Result<GeneratorPublishOutcome, GeneratorError> {
    let record = resolved_installed(registry, &request.generator_id)?;
    let input = prepare_input(&record, request.seed, &request.parameters, Vec::new())?;

    let recipe_id = RecipeId::new(record.manifest.id.clone());
    let derivative_id = DerivativeId::new(request.derivative_id.clone());
    if let Some(existing) = recipes.derivative(&derivative_id) {
        if existing.binding.recipe_id != recipe_id {
            return Err(GeneratorError::DerivativeRecipeMismatch {
                derivative: request.derivative_id.clone(),
                actual: existing.binding.recipe_id.as_str().to_string(),
                expected: recipe_id.as_str().to_string(),
            });
        }
    }
    if recipes.recipe(&recipe_id).is_none() {
        let kind = match record.manifest.class {
            GeneratorClass::Native => {
                format!("generator.native.{}", record.manifest.entry)
            }
            GeneratorClass::Sandbox => "generator.sandbox".to_string(),
        };
        recipes.register_recipe(
            RecipeDefinition::new(recipe_id.clone(), kind, record.manifest.algorithm_version)
                .with_params(Value::Null),
        )?;
    }
    let asset_id = synthetic_input_asset_id(&record.manifest.id);
    recipes.set_source(asset_id.clone(), synthetic_input_bytes(&input));
    if recipes.derivative(&derivative_id).is_none() {
        recipes.register_derivative(DerivativeBinding {
            id: derivative_id.clone(),
            recipe_id: recipe_id.clone(),
            input_asset_ids: vec![asset_id],
            params: Value::Null,
        })?;
    }
    let token = Arc::new(Mutex::new(None::<GeneratorError>));
    let receipt_slot = Arc::new(Mutex::new(None::<sandbox::ArtifactReceipt>));
    let executor = GeneratorRecipeExecutor {
        registry,
        last_error: Arc::clone(&token),
        last_receipt: Arc::clone(&receipt_slot),
    };
    match recipes.regenerate(
        &derivative_id,
        &executor,
        request.expected_revision,
        request.published_at,
    ) {
        Ok(publish) => {
            let record_now = recipes
                .derivative(&derivative_id)
                .and_then(|r| r.published.as_ref())
                .ok_or_else(|| {
                    GeneratorError::GeneratorFailed(
                        "publication reported success without a published candidate".to_string(),
                    )
                })?;
            let published_sha256 = revision_of_bytes(&record_now.content);
            let artifact_receipt = receipt_slot.lock().ok().and_then(|mut slot| slot.take());
            // Persist the validated receipt with the published
            // candidate as provenance (TASK-239): a standalone
            // source asset next to the derivative, NOT a binding
            // input, so it never perturbs the C02 fingerprint.
            // Only a successful publication persists a receipt —
            // every rejection path leaves the previous receipt
            // (and candidate) intact.
            if let Some(receipt) = &artifact_receipt {
                let receipt_asset =
                    derivative_receipt_asset_id(&record.manifest.id, derivative_id.as_str());
                let receipt_bytes =
                    serde_json::to_vec(receipt).expect("an ArtifactReceipt always serializes");
                recipes.set_source(receipt_asset, receipt_bytes);
            }
            Ok(GeneratorPublishOutcome {
                generator_id: record.manifest.id.clone(),
                derivative_id: derivative_id.clone(),
                sha256_hex: published_sha256,
                publish,
                artifact_receipt,
            })
        }
        Err(RecipeError::GenerationFailed { message, .. }) => {
            let typed = token
                .lock()
                .ok()
                .and_then(|mut slot| slot.take())
                .unwrap_or_else(|| GeneratorError::GeneratorFailed(message));
            Err(typed)
        }
        Err(other) => Err(GeneratorError::Recipe(other)),
    }
}

#[cfg(test)]
mod schema_validation_tests {
    use super::*;
    use serde_json::json;

    fn assert_malformed(schema: Value) {
        let err = validate_parameters_schema(&schema).unwrap_err();
        assert!(
            matches!(err, GeneratorError::InvalidManifest(_)),
            "schema {schema} must be rejected as InvalidManifest, got {err:?}"
        );
    }

    fn assert_well_formed(schema: Value) {
        validate_parameters_schema(&schema)
            .unwrap_or_else(|e| panic!("schema {schema} must be accepted, got {e:?}"));
    }

    /// Minimal manifest bytes carrying `schema` as its
    /// `parameters_schema` (native class; `validate` does not
    /// consult the native registry, that is install's next gate).
    fn manifest_bytes_with_schema(schema: Value) -> Vec<u8> {
        json!({
            "format_version": 1,
            "id": "gen.test.schema",
            "version": "1.0.0",
            "algorithm_version": 1,
            "required_domain_version": "0.1",
            "class": "native",
            "entry": "test_entry",
            "dependencies": [],
            "parameters_schema": schema,
            "seed_sensitive": true,
            "budget": { "timeout_ms": 2000, "max_output_bytes": 65536 },
            "permissions": { "network": false, "write_assets": false }
        })
        .to_string()
        .into_bytes()
    }

    fn manifest_bytes_without_schema() -> Vec<u8> {
        let mut value: Value = serde_json::from_slice(&manifest_bytes_with_schema(json!({})))
            .expect("helper manifest parses as JSON");
        value
            .as_object_mut()
            .expect("helper manifest is an object")
            .remove("parameters_schema");
        value.to_string().into_bytes()
    }

    #[test]
    fn valid_schemas_are_preserved() {
        // Absent optional keywords mean unconstrained: {} and a
        // bare {"type": "object"} were valid before and stay valid.
        assert_well_formed(json!({}));
        assert_well_formed(json!({ "type": "object" }));
        assert_well_formed(json!({ "properties": { "a": {} } }));
        assert_well_formed(json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "platform_count": { "type": "integer", "minimum": 0, "maximum": 8, "default": 2 },
                "preset": { "type": "string", "enum": ["custom", "jump"], "default": "custom" },
                "speed": { "type": "number", "minimum": 0.5, "maximum": 4 },
                "label": { "type": "string", "minLength": 1, "maxLength": 12 },
                "loop": { "type": "boolean" },
                "markers": { "type": "array" },
                "nested": { "type": "object" }
            },
            "required": []
        }));
        // required may name an undeclared parameter while
        // additional parameters are allowed (supplied unchecked).
        assert_well_formed(json!({
            "type": "object",
            "additionalProperties": true,
            "properties": {},
            "required": ["supplied_by_caller"]
        }));
        assert_well_formed(json!({
            "properties": { "size": { "type": "integer", "default": 180 } },
            "required": ["size"]
        }));
        // Annotations outside the supported subset are ignored.
        assert_well_formed(json!({
            "type": "object",
            "title": "Parameters",
            "properties": { "size": { "type": "integer", "description": "rig size" } }
        }));
    }

    #[test]
    fn absent_schema_is_distinct_from_malformed_schema() {
        // Absent field: parse-time absent diagnostic.
        let err = parse_generator_manifest(&manifest_bytes_without_schema()).unwrap_err();
        let GeneratorError::InvalidManifest(message) = &err else {
            panic!("absent schema must be InvalidManifest, got {err:?}");
        };
        assert!(
            message.contains("absent"),
            "absent diagnostic must say so, got: {message}"
        );

        // Present but malformed (null / non-object): registration
        // rejects it through validate(), with a malformed message.
        for schema in [json!(null), json!("object"), json!([]), json!(42)] {
            let manifest =
                parse_generator_manifest(&manifest_bytes_with_schema(schema.clone())).unwrap();
            let err = manifest.validate().unwrap_err();
            let GeneratorError::InvalidManifest(message) = &err else {
                panic!("malformed schema {schema} must be InvalidManifest, got {err:?}");
            };
            assert!(
                message.contains("malformed"),
                "malformed diagnostic must say so for {schema}, got: {message}"
            );
            assert!(
                !message.contains("is absent"),
                "malformed must not be reported as absent, got: {message}"
            );
        }
    }

    #[test]
    fn malformed_properties_are_rejected() {
        assert_malformed(json!({ "properties": "size" }));
        assert_malformed(json!({ "properties": [] }));
        assert_malformed(json!({ "properties": { "size": 42 } }));
        assert_malformed(json!({ "properties": { "size": "integer" } }));
        assert_malformed(json!({ "properties": { "size": null } }));
        assert_malformed(json!({ "properties": { "": { "type": "integer" } } }));
        // Root and additionalProperties shapes.
        assert_malformed(json!({ "type": "string" }));
        assert_malformed(json!({ "type": 42 }));
        assert_malformed(json!({ "additionalProperties": "false" }));
        assert_malformed(json!({ "additionalProperties": {} }));
    }

    #[test]
    fn malformed_required_is_rejected() {
        assert_malformed(json!({ "required": "size" }));
        assert_malformed(json!({ "required": {} }));
        assert_malformed(json!({ "required": [42] }));
        assert_malformed(json!({ "required": [null] }));
        assert_malformed(json!({ "required": [""] }));
        assert_malformed(json!({ "required": ["size", "size"] }));
        // Unsatisfiable: required outside properties while
        // additionalProperties is false.
        assert_malformed(json!({
            "additionalProperties": false,
            "properties": { "size": { "type": "integer" } },
            "required": ["segments"]
        }));
        assert_malformed(json!({
            "additionalProperties": false,
            "required": ["segments"]
        }));
    }

    #[test]
    fn malformed_property_keywords_are_rejected() {
        // type
        assert_malformed(json!({ "properties": { "s": { "type": "integerr" } } }));
        assert_malformed(json!({ "properties": { "s": { "type": "null" } } }));
        assert_malformed(json!({ "properties": { "s": { "type": 42 } } }));
        // enum
        assert_malformed(json!({ "properties": { "s": { "type": "string", "enum": "a" } } }));
        assert_malformed(json!({ "properties": { "s": { "type": "string", "enum": [] } } }));
        // numeric bounds
        assert_malformed(json!({ "properties": { "s": { "type": "integer", "minimum": "1" } } }));
        assert_malformed(json!({ "properties": { "s": { "type": "integer", "maximum": true } } }));
        assert_malformed(json!({
            "properties": { "s": { "type": "integer", "minimum": 5, "maximum": 1 } }
        }));
        // string lengths
        assert_malformed(json!({ "properties": { "s": { "type": "string", "minLength": -1 } } }));
        assert_malformed(json!({ "properties": { "s": { "type": "string", "maxLength": 1.5 } } }));
        assert_malformed(json!({ "properties": { "s": { "type": "string", "minLength": "3" } } }));
        assert_malformed(json!({
            "properties": { "s": { "type": "string", "minLength": 5, "maxLength": 2 } }
        }));
    }

    #[test]
    fn malformed_defaults_are_rejected_at_registration() {
        // Wrong type (including a non-integral float for integer).
        assert_malformed(json!({
            "properties": { "s": { "type": "integer", "default": "two" } }
        }));
        assert_malformed(json!({
            "properties": { "s": { "type": "integer", "default": 1.5 } }
        }));
        assert_malformed(json!({
            "properties": { "s": { "type": "boolean", "default": 0 } }
        }));
        // Outside numeric bounds.
        assert_malformed(json!({
            "properties": { "s": { "type": "integer", "minimum": 1, "maximum": 4, "default": 9 } }
        }));
        assert_malformed(json!({
            "properties": { "s": { "type": "number", "minimum": 0.5, "default": 0.25 } }
        }));
        // Outside enum.
        assert_malformed(json!({
            "properties": { "s": { "type": "string", "enum": ["a", "b"], "default": "c" } }
        }));
        // Outside string lengths.
        assert_malformed(json!({
            "properties": { "s": { "type": "string", "maxLength": 2, "default": "toolong" } }
        }));
        assert_malformed(json!({
            "properties": { "s": { "type": "string", "minLength": 3, "default": "ab" } }
        }));
        // A bad default behind an unsupported type is still malformed.
        assert_malformed(json!({
            "properties": { "s": { "type": "integerr", "default": 1 } }
        }));
    }

    #[test]
    fn registration_gate_rejects_malformed_schema_without_mutation() {
        use crate::adapters::in_memory::InMemoryProjectStore;
        use crate::extension::ExtensionRegistry;
        use editor_model::ports::ExtensionRegistryPort;

        let store = InMemoryProjectStore::new();
        let mut extensions = ExtensionRegistry::empty();
        let mut registry = GeneratorRegistry::empty();
        let bad = manifest_bytes_with_schema(json!({
            "type": "object",
            "properties": { "size": { "type": "integer", "minimum": 1, "maximum": 4, "default": 9 } }
        }));
        let err = install_generator(
            &store,
            &mut extensions,
            &mut registry,
            &bad,
            None,
            PermissionGrants::default(),
        )
        .unwrap_err();
        assert!(
            matches!(err, GeneratorError::InvalidManifest(_)),
            "malformed schema must fail registration as InvalidManifest, got {err:?}"
        );
        assert!(
            !store
                .exists(&installed_generator_path("gen.test.schema"))
                .unwrap(),
            "rejected install must not persist a generator record"
        );
        assert!(
            extensions.get("gen.test.schema").is_none(),
            "rejected install must not register in the extension registry"
        );

        // And the same manifest with the default fixed registers
        // its schema fine at the validate() gate (native entry
        // registration is install's separate, later check).
        let good = parse_generator_manifest(&manifest_bytes_with_schema(json!({
            "type": "object",
            "properties": { "size": { "type": "integer", "minimum": 1, "maximum": 4, "default": 2 } }
        })))
        .unwrap();
        good.validate().unwrap();
    }

    #[test]
    fn generation_semantics_for_valid_schemas_are_preserved() {
        let schema = json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "size": { "type": "integer", "minimum": 1, "maximum": 1000, "default": 180 },
                "label": { "type": "string", "default": "rig" }
            },
            "required": []
        });
        // Defaults materialize for absent properties.
        let effective = validate_and_apply_defaults(&schema, &json!({})).unwrap();
        assert_eq!(effective, json!({ "size": 180, "label": "rig" }));
        // Caller values win over defaults.
        let effective = validate_and_apply_defaults(&schema, &json!({ "size": 5 })).unwrap();
        assert_eq!(effective, json!({ "size": 5, "label": "rig" }));

        // required is enforced against supplied parameters
        // only: a schema default does NOT satisfy it (current
        // semantics, pinned by TASK-430 AC2).
        let required_schema = json!({
            "type": "object",
            "properties": { "size": { "type": "integer", "default": 180 } },
            "required": ["size"]
        });
        let err = validate_and_apply_defaults(&required_schema, &json!({})).unwrap_err();
        assert!(
            matches!(err, GeneratorError::InvalidParameter { ref field, .. } if field == "size"),
            "required must still reject when only the default could satisfy it, got {err:?}"
        );
        let effective =
            validate_and_apply_defaults(&required_schema, &json!({ "size": 7 })).unwrap();
        assert_eq!(effective, json!({ "size": 7 }));

        // additionalProperties: false still rejects undeclared keys.
        let err = validate_and_apply_defaults(&schema, &json!({ "bogus": 1 })).unwrap_err();
        assert!(
            matches!(err, GeneratorError::InvalidParameter { ref field, .. } if field == "bogus"),
            "got {err:?}"
        );
    }
}

#[cfg(test)]
mod description_projection_tests {
    use super::*;
    use serde_json::json;

    /// TASK-707: the single `GeneratorDescription` projection
    /// carries every common field from the manifest (via the
    /// summary projection, so the two discovery payloads
    /// cannot drift), plus the record's install-time grants
    /// and the verbatim `parameters_schema`. Distinctive
    /// version/permissions/grants/output_kind values pin each
    /// field; the default-output-kind branch stays the
    /// manifest's effective kind.
    #[test]
    fn description_projection_matches_manifest_summary_and_grants() {
        let schema = json!({
            "type": "object",
            "additionalProperties": false,
            "properties": { "size": { "type": "integer", "default": 180 } },
            "required": []
        });
        let manifest = parse_generator_manifest(
            &json!({
                "format_version": 1,
                "id": "gen.test.projection",
                "version": "3.2.1",
                "algorithm_version": 7,
                "required_domain_version": "0.1",
                "class": "native",
                "entry": "test_entry",
                "dependencies": [],
                "parameters_schema": schema,
                "seed_sensitive": false,
                "budget": { "timeout_ms": 1234, "max_output_bytes": 4096 },
                "permissions": { "network": true, "write_assets": false },
                "input_kind": "scene-fragment",
                "output_kind": "rig-template"
            })
            .to_string()
            .into_bytes(),
        )
        .expect("fixture manifest parses");
        let grants = PermissionGrants {
            network: true,
            write_assets: true,
        };
        let record = InstalledGenerator {
            manifest,
            grants,
            trust: "native".to_string(),
        };

        let description = GeneratorDescription::from(&record);
        let summary = GeneratorSummary::from(&record.manifest);

        // Common fields are the summary's, verbatim.
        assert_eq!(description.id, summary.id);
        assert_eq!(description.version, summary.version);
        assert_eq!(description.algorithm_version, summary.algorithm_version);
        assert_eq!(description.class, summary.class);
        assert_eq!(description.entry, summary.entry);
        assert_eq!(description.seed_sensitive, summary.seed_sensitive);
        assert_eq!(description.budget, summary.budget);
        assert_eq!(description.permissions, summary.permissions);
        assert_eq!(description.input_kind, summary.input_kind);
        assert_eq!(description.output_kind, summary.output_kind);

        // Fixture values land field-for-field (declared
        // permissions differ from grants on purpose).
        assert_eq!(description.version, "3.2.1");
        assert_eq!(description.algorithm_version, 7);
        assert!(!description.seed_sensitive);
        assert_eq!(description.budget.timeout_ms, 1234);
        assert_eq!(description.budget.max_output_bytes, 4096);
        assert!(description.permissions.network);
        assert!(!description.permissions.write_assets);
        assert_eq!(description.grants, grants);
        assert_eq!(description.parameters_schema, schema);
        assert_eq!(description.input_kind.as_deref(), Some("scene-fragment"));
        assert_eq!(
            description.output_kind,
            record.manifest.effective_output_kind()
        );
        assert_eq!(description.output_kind, "rig-template");

        // The wire shape is unchanged for SDK/MCP consumers.
        let wire = serde_json::to_value(&description).expect("description serializes");
        assert_eq!(wire["version"], "3.2.1");
        assert_eq!(wire["output_kind"], "rig-template");
        assert_eq!(wire["grants"]["network"], true);
        assert_eq!(wire["grants"]["write_assets"], true);
        assert_eq!(wire["permissions"]["network"], true);
        assert_eq!(wire["permissions"]["write_assets"], false);
        assert_eq!(
            wire["parameters_schema"]["properties"]["size"]["default"],
            180
        );

        // No declared output_kind: the effective default kind
        // is preserved through the same projection.
        let mut defaulted_record = record.clone();
        defaulted_record.manifest.output_kind = None;
        let defaulted = GeneratorDescription::from(&defaulted_record);
        assert_eq!(
            defaulted.output_kind,
            defaulted_record.manifest.effective_output_kind()
        );
        assert_eq!(
            defaulted.output_kind,
            GeneratorSummary::from(&defaulted_record.manifest).output_kind
        );
    }
}
