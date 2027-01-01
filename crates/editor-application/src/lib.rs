#![deny(missing_docs)]
#![warn(rust_2018_idioms)]
//! Editor application services.
//!
//! See ADR-0031 (EditorSession), ADR-0033 (ProjectStore), ADR-0048 (sync v1).

pub mod adapters;
#[cfg(not(target_arch = "wasm32"))]
pub mod atlas_cli;
pub mod atlas_repack;
#[cfg(not(target_arch = "wasm32"))]
pub mod authoring;
pub mod changeset_service;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod cli_flags;
pub mod design_lens;
pub mod discovery;
pub mod doctor;
#[cfg(not(target_arch = "wasm32"))]
pub mod doctor_cli;
pub mod experiments;
pub mod extension;
pub mod gallery;
pub mod importer_registry;
pub mod localization_service;
// TASK-369: `playtest` is cross-target (verify/inspect/diagnose
// over `gameplay-runtime`, which compiles for wasm32 via
// `editor-bevy`); only its CLI front-end (`playtest_cli`) and the
// document-backed playback construction (the `DocumentPlayback`
// port implementation in `editor-bevy`) stay native.
pub mod playtest;
// TASK-392: the CLI front-end drives playback execution, so it
// follows the `playtest-execution` feature (default on; the
// browser lane and every existing binary keep it).
#[cfg(not(target_arch = "wasm32"))]
pub mod logic_animation;
#[cfg(not(target_arch = "wasm32"))]
pub mod playground;
pub mod playground_graphic;
#[cfg(all(not(target_arch = "wasm32"), feature = "playtest-execution"))]
pub mod playtest_cli;
pub mod ports;
pub mod registry;
pub mod reimport;
pub mod rig_service;
pub mod runtime_delta;
#[cfg(not(target_arch = "wasm32"))]
pub mod scene_cli;
#[cfg(not(target_arch = "wasm32"))]
pub mod scene_service;
pub mod selection_service;
pub mod session;
#[cfg(not(target_arch = "wasm32"))]
pub mod sprite_cli;
pub mod transaction;

pub use adapters::in_memory::InMemoryProjectStore;
#[cfg(not(target_arch = "wasm32"))]
pub use authoring::{AssetFileInfo, EntitySummary, SceneAssetCatalogRow, SceneAssetInfo};
pub use changeset_service::ChangeSetService;
#[cfg(not(target_arch = "wasm32"))]
pub use changeset_service::ChangeSetStoreError;
pub use discovery::{
    CapabilityHit, CompositionPlan, DiscoveredRef, DiscoveryQuery, DiscoveryResult, PieceKind,
    PieceQuery, PieceStatus, PieceTestRef, PlanReport, PlanStep, StepStatus, StepVerdict, discover,
    discover_piece, validate_plan,
};
pub use doctor::{
    ArtifactKind, ArtifactRef, CorrectionAuthorization, CorrectionKind, CorrectionOutcome,
    CorrectionRecord, DiagnosticIdentity, DoctorCategory, DoctorConfig, DoctorError, DoctorImpact,
    DoctorMethod, DoctorQuery, DoctorReport, DoctorSnapshot, Finding, FindingClass,
    FindingSeverity, Measurement, apply_corrections, apply_doctor_command, diagnose,
    diagnose_dangling_references, diagnose_document, document_revision, finding_to_validation_issue,
    impact_of,
};
pub use experiments::{
    CancelOutcome, ExperimentBudget, ExperimentError, ExperimentService, ExperimentSpec,
    ExperimentSummary, ExpireOutcome, GeneratorStepSpec, SessionBudget, SessionUsage, StepInputRef,
    StepSummary, VariantSpec, VariantSummary,
};
pub use gallery::{
    CharacterPreviewInfo, GalleryEntry, GalleryError, GalleryInstantiateOutcome,
    GalleryInstantiateRequest, GalleryKind, GalleryListResult, GalleryManifest, GalleryPreview,
    GalleryPreviewRequest, GalleryQuery, GalleryRemixOutcome, GalleryRemixRequest, GallerySource,
    GallerySummary, character_recipe_for_entry, character_template_for_kit, list_gallery,
    parse_gallery_manifest, preview_gallery_entry,
};
#[cfg(not(target_arch = "wasm32"))]
pub use gallery::{
    describe_gallery_entry, instantiate_gallery_entry, load_gallery_manifests, remix_gallery_entry,
    resolve_entry,
};
#[cfg(not(target_arch = "wasm32"))]
pub use logic_animation::{LogicGraphCatalogRow, LogicGraphInfo};
#[cfg(not(target_arch = "wasm32"))]
pub use playground::{
    PLAYGROUND_NOT_RUN, PlaygroundError, PlaygroundFlow, PlaygroundReport, PlaygroundSession,
    PlaygroundSnapshot, PlaygroundStep, StepFailure, StepOutcome,
};
pub use playground_graphic::{
    GRAPHIC_PLAYGROUND_NOT_RUN, GraphicPlaygroundError, GraphicPlaygroundFlow,
    GraphicPlaygroundReport, GraphicPlaygroundSession, GraphicPlaygroundSnapshot,
    GraphicPlaygroundStep, GraphicStepFailure, GraphicStepOutcome,
};
pub use ports::project_store::{ProjectStore, StoreEntry, StoreError};
pub use registry::UserSchemaRegistry;
pub use rig_service::RigService;
#[cfg(not(target_arch = "wasm32"))]
pub use rig_service::{RigInfo, RigStoreError};
pub use runtime_delta::{ApplyBackPolicy, ApplyBackScope, RuntimeDelta};
#[cfg(not(target_arch = "wasm32"))]
pub use scene_service::{SceneInfo, SceneService, SemanticError};
pub use selection_service::SelectionService;
#[cfg(not(target_arch = "wasm32"))]
pub use selection_service::SelectionStoreError;
pub use session::{CacheEntry, DocumentSelection, EditorSession};
// Re-export session and transaction types from editor_model (the model layer).
// This allows editor-bevy to import these types without a circular dependency.
pub use editor_model::session::HistoryScope;
pub use editor_model::transaction::{
    Applier, ApprovalPolicy, ChangeOrigin, ChangeSet, DiffSummary, EffectsSummary, ResourceRef,
    ValidationReport,
};
// PartialApplyReceipt and PartialApplyWarning are used by the ChangeWorkbench WASM boundary.
pub use editor_model::transaction::{PartialApplyReceipt, PartialApplyWarning};
// editor-application's transaction module provides TransactionKernel and KernelError
// (stateful, impl-specific) but re-exports the trait/types from editor_model.
pub use transaction::{ChangeSetSummary, KernelError, TransactionKernel};

// v0.93 PR1: Importer registry
pub use importer_registry::ImporterRegistry;
pub use localization_service::{
    HudLayoutView, ImportOutcome, LocaleComparison, LocalePseudoPreview, LocalizationService,
    LocalizationServiceError, LocalizationWindowRequest, LocalizationWindowView, MeasurementKind,
    PseudoHudPreview, PseudoPreviewView, SelectedKeyView, WindowKeyRow, hud_review_catalog,
};
