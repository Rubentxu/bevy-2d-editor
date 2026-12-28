//! The single stable error-code vocabulary (TASK-336).
//!
//! Every service error in `editor-model` / `editor-application`
//! exposes its machine-readable code through this enum — never as
//! a loose string literal — so the wire `code` on every surface
//! (CLI envelope, MCP tool error, WASM throw, TS SDK mapper) is
//! one exhaustively-checked set:
//!
//! - [`ErrorCode::as_str`] is the stable snake_case wire string.
//!   Renaming a variant's string is a wire-contract break: the
//!   `editor-protocol` golden (`wire-contract.json`, `error_codes`)
//!   regenerates from [`ErrorCode::ALL`] and the frontend node
//!   proof compares the codes TypeScript consumes against it.
//! - Serde serializes to exactly that string (transparent), so
//!   existing `{code, message}` error objects keep their shape.
//!
//! The canonical definition lives here because `editor-model` is
//! the root of the crate graph (`editor-protocol` depends on it);
//! `editor_protocol::ErrorCode` re-exports this type for surfaces
//! that already depend on the protocol crate.
//!
//! Classification vocabularies that are NOT service errors stay
//! out of this enum by design: playtest hypothesis/support/refusal
//! kinds, `EvidenceStatus` machine codes, and the kebab-case
//! logic-validation diagnostic codes.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// One stable machine-readable error code, shared by every
/// surface. See the module docs for the contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ErrorCode {
    // ── Generic service failures (scene / selection / proposal core)
    /// A referenced entity, scene, entry or asset does not exist.
    NotFound,
    /// Creation targeted a path/id that already exists.
    AlreadyExists,
    /// The stored revision moved on; refusing to overwrite/apply stale state.
    RevisionConflict,
    /// Caller input is malformed or violates a shape rule.
    InvalidInput,
    /// The backing store failed.
    StoreError,
    /// An inner model error without a more specific mapping (localization).
    ModelError,
    /// The catalog scope does not match the operation.
    ScopeMismatch,
    /// A typed operation is not valid for the target document.
    InvalidOperation,
    /// Applying a proposal/op failed mid-dispatch.
    ApplyFailed,
    /// The declared actor is malformed or disagrees with the origin.
    InvalidActor,
    /// The caller lacks permission for the operation.
    PermissionDenied,
    /// A referenced change set is not pending/known.
    UnknownChangeSet,
    /// A change set with this id is already pending.
    DuplicateChangeSet,
    /// The operation is not supported on this surface/lane.
    Unsupported,
    /// A stored document version is newer/older than supported.
    UnsupportedVersion,
    /// The required service is not wired on this surface.
    ServiceUnavailable,
    /// The graphic lane did not run the step (evidence `not_run`).
    NotRun,

    // ── Selection / rig / canvas / sketch (editor-model services)
    /// The referenced entity id does not resolve.
    UnknownEntity,
    /// The referenced asset id does not resolve.
    UnknownAsset,
    /// The operation needs a catalog the document lacks.
    CatalogRequired,
    /// No rig state exists for the target.
    NoRigState,
    /// The referenced rig instance does not resolve.
    UnknownInstance,
    /// An instance references a missing definition/parent.
    OrphanInstance,
    /// The referenced bone does not resolve.
    UnknownBone,
    /// The referenced rig definition does not resolve.
    UnknownDefinition,
    /// A rig template failed to load/apply.
    RigTemplateError,
    /// A rig operation failed.
    RigError,
    /// A rig slot operation failed.
    SlotError,
    /// Skinning failed.
    SkinningError,
    /// A bone clip failed.
    BoneClipError,
    /// An IK operation failed.
    IkError,
    /// A rig motion operation failed.
    MotionError,
    /// The viewport parameters are invalid.
    InvalidViewport,
    /// The requested region is empty.
    EmptyRegion,
    /// A polygon/path needs more points.
    TooFewPoints,
    /// No IK goal was supplied.
    NoIkGoal,
    /// The IK solve failed.
    IkSolveFailed,
    /// Sketch geometry interpretation failed.
    GeometryError,
    /// Sketch physics interpretation failed.
    PhysicsError,
    /// Sketch options are invalid.
    InvalidOptions,
    /// The sketch needs human review before it can proceed.
    ReviewRequired,
    /// The sketch is stale relative to the current document.
    StaleSketch,
    /// The image provider is unavailable.
    ImageProviderUnavailable,
    /// The supplied image is invalid.
    InvalidImage,

    // ── Experiments (editor-application)
    /// The experiment spec is invalid.
    InvalidSpec,
    /// A declared budget cap stopped the run.
    BudgetExceeded,
    /// The session-wide budget stopped the run.
    SessionBudgetExceeded,
    /// Too many concurrent runs for the experiment.
    TooManyConcurrentRuns,
    /// The run was cancelled.
    Cancelled,
    /// No experiment with this id is known.
    UnknownExperiment,
    /// An experiment with this id already exists.
    DuplicateExperiment,
    /// No variant with this id exists on the experiment.
    UnknownVariant,
    /// The variant was already published.
    VariantAlreadyPublished,
    /// The candidate may not be published in its current state.
    CandidateNotPublishable,
    /// The input is incompatible with the operation.
    IncompatibleInput,

    // ── Generators / playground (editor-application)
    /// The generator manifest is invalid.
    InvalidManifest,
    /// The generator is incompatible with this host.
    IncompatibleGenerator,
    /// A generator with this id is already installed.
    DuplicateGenerator,
    /// No generator with this id is installed.
    GeneratorNotFound,
    /// A generator parameter value violates its schema.
    InvalidParameter,
    /// Execution requires a seed; none was supplied.
    MissingSeed,
    /// A native generator entry has no registered implementation.
    NativeEntryNotRegistered,
    /// The sandbox runtime is not configured or reachable.
    SandboxUnavailable,
    /// The generator declares network access the sandbox cannot grant.
    NetworkUnsupported,
    /// Sandbox candidate transport failed.
    CandidateTransport,
    /// A sandbox artifact failed host-side validation.
    ArtifactValidation,
    /// The generator itself failed.
    GeneratorFailed,
    /// A derivative recipe does not match the candidate.
    DerivativeRecipeMismatch,
    /// The generator store failed.
    GeneratorStoreError,
    /// A recipe failed.
    RecipeError,
    /// The sandbox cannot compose this generator/request.
    SandboxCompositionUnsupported,
    /// A playground flow is malformed or inapplicable.
    InvalidFlow,
    /// Granted flow input was gallery-shaped, not playground flow JSON.
    InvalidGalleryInput,
    /// No gallery entry with this id exists (gallery bridge).
    GalleryNotFound,
    /// The gallery lane is blocked for this entry (gallery bridge).
    GalleryBlocked,
    /// The gallery store failed (gallery bridge).
    GalleryStoreError,
    /// Installing/previewing the gallery entry failed (gallery bridge).
    GalleryInstallFailed,

    // ── Playtest core (recorded replay failures)
    /// The recorded replay format is invalid.
    InvalidFormat,
    /// The two worlds/replay headers do not agree.
    WorldMismatch,
    /// Playback diverged from the recording.
    Divergence,
    /// The recorded input stream is truncated.
    Truncated,
    /// The replay references unrecorded shots.
    UnrecordedShots,

    // ── CLI envelopes (editor-application command surfaces)
    /// A kit manifest is incompatible with this host (CLI envelope).
    IncompatibleKit,
    /// A playground flow stopped before completion (CLI envelope).
    FlowIncomplete,
    /// A playtest CLI operation failed without a typed code.
    PlaytestError,
    /// A doctor CLI operation failed without a typed code.
    DoctorError,

    // ── WASM dispatch boundary (editor-protocol)
    /// Command validation failed before dispatch.
    DispatchValidationFailed,
    /// Command execution failed during dispatch.
    DispatchExecutionFailed,
    /// The kernel rejected the command.
    DispatchKernelError,
    /// The workspace exceeded the documented level cap.
    WorkspaceTooLarge,
    /// A level reference does not resolve in the catalog.
    MissingLevelRef,

    // ── Project persistence (load_project gate)
    /// No project has been saved yet: the expected first-run absence,
    /// not a load failure (TASK-709). Distinct from a corrupt stored
    /// project (`InvalidFormat`) and an unreadable store (`StoreError`)
    /// so consumers can offer the next action instead of an error.
    NoSavedProject,
}

impl ErrorCode {
    /// Every declared code, in declaration order. The wire-contract
    /// golden publishes the sorted `as_str()` projection of this
    /// list; a variant added here without a service mapping (or a
    /// justified reserve entry) should fail review — the uniqueness
    /// tests below pin the list against duplicates and drift.
    pub const ALL: &'static [ErrorCode] = &[
        ErrorCode::NotFound,
        ErrorCode::AlreadyExists,
        ErrorCode::RevisionConflict,
        ErrorCode::InvalidInput,
        ErrorCode::StoreError,
        ErrorCode::ModelError,
        ErrorCode::ScopeMismatch,
        ErrorCode::InvalidOperation,
        ErrorCode::ApplyFailed,
        ErrorCode::InvalidActor,
        ErrorCode::PermissionDenied,
        ErrorCode::UnknownChangeSet,
        ErrorCode::DuplicateChangeSet,
        ErrorCode::Unsupported,
        ErrorCode::UnsupportedVersion,
        ErrorCode::ServiceUnavailable,
        ErrorCode::NotRun,
        ErrorCode::UnknownEntity,
        ErrorCode::UnknownAsset,
        ErrorCode::CatalogRequired,
        ErrorCode::NoRigState,
        ErrorCode::UnknownInstance,
        ErrorCode::OrphanInstance,
        ErrorCode::UnknownBone,
        ErrorCode::UnknownDefinition,
        ErrorCode::RigTemplateError,
        ErrorCode::RigError,
        ErrorCode::SlotError,
        ErrorCode::SkinningError,
        ErrorCode::BoneClipError,
        ErrorCode::IkError,
        ErrorCode::MotionError,
        ErrorCode::InvalidViewport,
        ErrorCode::EmptyRegion,
        ErrorCode::TooFewPoints,
        ErrorCode::NoIkGoal,
        ErrorCode::IkSolveFailed,
        ErrorCode::GeometryError,
        ErrorCode::PhysicsError,
        ErrorCode::InvalidOptions,
        ErrorCode::ReviewRequired,
        ErrorCode::StaleSketch,
        ErrorCode::ImageProviderUnavailable,
        ErrorCode::InvalidImage,
        ErrorCode::InvalidSpec,
        ErrorCode::BudgetExceeded,
        ErrorCode::SessionBudgetExceeded,
        ErrorCode::TooManyConcurrentRuns,
        ErrorCode::Cancelled,
        ErrorCode::UnknownExperiment,
        ErrorCode::DuplicateExperiment,
        ErrorCode::UnknownVariant,
        ErrorCode::VariantAlreadyPublished,
        ErrorCode::CandidateNotPublishable,
        ErrorCode::IncompatibleInput,
        ErrorCode::InvalidManifest,
        ErrorCode::IncompatibleGenerator,
        ErrorCode::DuplicateGenerator,
        ErrorCode::GeneratorNotFound,
        ErrorCode::InvalidParameter,
        ErrorCode::MissingSeed,
        ErrorCode::NativeEntryNotRegistered,
        ErrorCode::SandboxUnavailable,
        ErrorCode::NetworkUnsupported,
        ErrorCode::CandidateTransport,
        ErrorCode::ArtifactValidation,
        ErrorCode::GeneratorFailed,
        ErrorCode::DerivativeRecipeMismatch,
        ErrorCode::GeneratorStoreError,
        ErrorCode::RecipeError,
        ErrorCode::SandboxCompositionUnsupported,
        ErrorCode::InvalidFlow,
        ErrorCode::InvalidGalleryInput,
        ErrorCode::GalleryNotFound,
        ErrorCode::GalleryBlocked,
        ErrorCode::GalleryStoreError,
        ErrorCode::GalleryInstallFailed,
        ErrorCode::InvalidFormat,
        ErrorCode::WorldMismatch,
        ErrorCode::Divergence,
        ErrorCode::Truncated,
        ErrorCode::UnrecordedShots,
        ErrorCode::IncompatibleKit,
        ErrorCode::FlowIncomplete,
        ErrorCode::PlaytestError,
        ErrorCode::DoctorError,
        ErrorCode::DispatchValidationFailed,
        ErrorCode::DispatchExecutionFailed,
        ErrorCode::DispatchKernelError,
        ErrorCode::WorkspaceTooLarge,
        ErrorCode::MissingLevelRef,
        ErrorCode::NoSavedProject,
    ];

    /// Codes declared for a future surface with no live producer
    /// yet. Intentionally empty at introduction: every variant in
    /// [`ErrorCode::ALL`] is produced by a migrated service, the
    /// CLI envelopes, the playtest core, or `DispatchError`.
    pub const RESERVED: &'static [ErrorCode] = &[];

    /// The stable snake_case wire string. Serializing the enum
    /// produces exactly this string.
    pub const fn as_str(self) -> &'static str {
        match self {
            ErrorCode::NotFound => "not_found",
            ErrorCode::AlreadyExists => "already_exists",
            ErrorCode::RevisionConflict => "revision_conflict",
            ErrorCode::InvalidInput => "invalid_input",
            ErrorCode::StoreError => "store_error",
            ErrorCode::ModelError => "model_error",
            ErrorCode::ScopeMismatch => "scope_mismatch",
            ErrorCode::InvalidOperation => "invalid_operation",
            ErrorCode::ApplyFailed => "apply_failed",
            ErrorCode::InvalidActor => "invalid_actor",
            ErrorCode::PermissionDenied => "permission_denied",
            ErrorCode::UnknownChangeSet => "unknown_change_set",
            ErrorCode::DuplicateChangeSet => "duplicate_change_set",
            ErrorCode::Unsupported => "unsupported",
            ErrorCode::UnsupportedVersion => "unsupported_version",
            ErrorCode::ServiceUnavailable => "service_unavailable",
            ErrorCode::NotRun => "not_run",
            ErrorCode::UnknownEntity => "unknown_entity",
            ErrorCode::UnknownAsset => "unknown_asset",
            ErrorCode::CatalogRequired => "catalog_required",
            ErrorCode::NoRigState => "no_rig_state",
            ErrorCode::UnknownInstance => "unknown_instance",
            ErrorCode::OrphanInstance => "orphan_instance",
            ErrorCode::UnknownBone => "unknown_bone",
            ErrorCode::UnknownDefinition => "unknown_definition",
            ErrorCode::RigTemplateError => "rig_template_error",
            ErrorCode::RigError => "rig_error",
            ErrorCode::SlotError => "slot_error",
            ErrorCode::SkinningError => "skinning_error",
            ErrorCode::BoneClipError => "bone_clip_error",
            ErrorCode::IkError => "ik_error",
            ErrorCode::MotionError => "motion_error",
            ErrorCode::InvalidViewport => "invalid_viewport",
            ErrorCode::EmptyRegion => "empty_region",
            ErrorCode::TooFewPoints => "too_few_points",
            ErrorCode::NoIkGoal => "no_ik_goal",
            ErrorCode::IkSolveFailed => "ik_solve_failed",
            ErrorCode::GeometryError => "geometry_error",
            ErrorCode::PhysicsError => "physics_error",
            ErrorCode::InvalidOptions => "invalid_options",
            ErrorCode::ReviewRequired => "review_required",
            ErrorCode::StaleSketch => "stale_sketch",
            ErrorCode::ImageProviderUnavailable => "image_provider_unavailable",
            ErrorCode::InvalidImage => "invalid_image",
            ErrorCode::InvalidSpec => "invalid_spec",
            ErrorCode::BudgetExceeded => "budget_exceeded",
            ErrorCode::SessionBudgetExceeded => "session_budget_exceeded",
            ErrorCode::TooManyConcurrentRuns => "too_many_concurrent_runs",
            ErrorCode::Cancelled => "cancelled",
            ErrorCode::UnknownExperiment => "unknown_experiment",
            ErrorCode::DuplicateExperiment => "duplicate_experiment",
            ErrorCode::UnknownVariant => "unknown_variant",
            ErrorCode::VariantAlreadyPublished => "variant_already_published",
            ErrorCode::CandidateNotPublishable => "candidate_not_publishable",
            ErrorCode::IncompatibleInput => "incompatible_input",
            ErrorCode::InvalidManifest => "invalid_manifest",
            ErrorCode::IncompatibleGenerator => "incompatible_generator",
            ErrorCode::DuplicateGenerator => "duplicate_generator",
            ErrorCode::GeneratorNotFound => "generator_not_found",
            ErrorCode::InvalidParameter => "invalid_parameter",
            ErrorCode::MissingSeed => "missing_seed",
            ErrorCode::NativeEntryNotRegistered => "native_entry_not_registered",
            ErrorCode::SandboxUnavailable => "sandbox_unavailable",
            ErrorCode::NetworkUnsupported => "network_unsupported",
            ErrorCode::CandidateTransport => "candidate_transport",
            ErrorCode::ArtifactValidation => "artifact_validation",
            ErrorCode::GeneratorFailed => "generator_failed",
            ErrorCode::DerivativeRecipeMismatch => "derivative_recipe_mismatch",
            ErrorCode::GeneratorStoreError => "generator_store_error",
            ErrorCode::RecipeError => "recipe_error",
            ErrorCode::SandboxCompositionUnsupported => "sandbox_composition_unsupported",
            ErrorCode::InvalidFlow => "invalid_flow",
            ErrorCode::InvalidGalleryInput => "invalid_gallery_input",
            ErrorCode::GalleryNotFound => "gallery_not_found",
            ErrorCode::GalleryBlocked => "gallery_blocked",
            ErrorCode::GalleryStoreError => "gallery_store_error",
            ErrorCode::GalleryInstallFailed => "gallery_install_failed",
            ErrorCode::InvalidFormat => "invalid_format",
            ErrorCode::WorldMismatch => "world_mismatch",
            ErrorCode::Divergence => "divergence",
            ErrorCode::Truncated => "truncated",
            ErrorCode::UnrecordedShots => "unrecorded_shots",
            ErrorCode::IncompatibleKit => "incompatible_kit",
            ErrorCode::FlowIncomplete => "flow_incomplete",
            ErrorCode::PlaytestError => "playtest_error",
            ErrorCode::DoctorError => "doctor_error",
            ErrorCode::DispatchValidationFailed => "dispatch_validation_failed",
            ErrorCode::DispatchExecutionFailed => "dispatch_execution_failed",
            ErrorCode::DispatchKernelError => "dispatch_kernel_error",
            ErrorCode::WorkspaceTooLarge => "workspace_too_large",
            ErrorCode::MissingLevelRef => "missing_level_ref",
            ErrorCode::NoSavedProject => "no_saved_project",
        }
    }

    /// Parse a stable wire string back into its code. Unknown
    /// strings (including other domains' vocabularies) return
    /// `None` — callers decide how to classify them.
    pub fn from_code(code: &str) -> Option<ErrorCode> {
        ErrorCode::ALL.iter().copied().find(|c| c.as_str() == code)
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for ErrorCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ErrorCode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        ErrorCode::from_code(&raw)
            .ok_or_else(|| de::Error::custom(format!("unknown error code: {raw}")))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::ErrorCode;

    /// AC1 uniqueness gate (TASK-336): the exhaustive list carries
    /// each stable string exactly once, every code round-trips
    /// through `as_str`/`from_code`/serde, and reserving a code
    /// without a producer must be an explicit, reviewed act.
    #[test]
    fn all_codes_are_unique_and_round_trip() {
        let mut seen = HashSet::new();
        for code in ErrorCode::ALL {
            let wire = code.as_str();
            assert!(seen.insert(wire), "duplicate error code: {wire}");
            assert_eq!(ErrorCode::from_code(wire), Some(*code), "round-trip: {wire}");
            assert_eq!(wire.to_string(), code.to_string(), "display: {wire}");
            let json = serde_json::to_string(code).expect("code serializes");
            assert_eq!(json, format!("\"{wire}\""), "serde shape: {wire}");
            let parsed: ErrorCode =
                serde_json::from_str(&json).expect("serialized code deserializes");
            assert_eq!(parsed, *code, "serde round-trip: {wire}");
        }
        assert_eq!(seen.len(), ErrorCode::ALL.len());
    }

    #[test]
    fn reserved_codes_are_declared_and_unique() {
        let mut seen: HashSet<&str> = ErrorCode::ALL.iter().map(|c| c.as_str()).collect();
        for code in ErrorCode::RESERVED {
            assert!(
                seen.insert(code.as_str()),
                "reserved code duplicates a live code: {}",
                code.as_str()
            );
            assert!(
                ErrorCode::ALL.contains(code),
                "reserved code missing from ALL: {}",
                code.as_str()
            );
        }
    }

    #[test]
    fn unknown_and_foreign_codes_do_not_parse() {
        assert_eq!(ErrorCode::from_code(""), None);
        assert_eq!(ErrorCode::from_code("InvalidInput"), None);
        // Other domains' vocabularies (evidence machine codes,
        // logic-validation diagnostics) are not error codes.
        assert_eq!(ErrorCode::from_code("ui_only"), None);
        assert_eq!(ErrorCode::from_code("duplicate-node-id"), None);
        let err = serde_json::from_str::<ErrorCode>("\"nope\"")
            .expect_err("unknown code must fail deserialization");
        assert!(err.to_string().contains("unknown error code"), "{err}");
    }

    #[test]
    fn wire_strings_are_snake_case() {
        for code in ErrorCode::ALL {
            let wire = code.as_str();
            assert!(
                wire.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
                "wire string is not snake_case: {wire}"
            );
            assert!(!wire.starts_with('_') && !wire.ends_with('_'), "{wire}");
        }
    }
}
