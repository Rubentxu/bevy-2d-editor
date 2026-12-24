//! Asset Doctor & Motion Doctor (TASK-230, composable-studio C24).
//!
//! A *diagnostic service*, not a tracker or a parallel runtime: it
//! consumes the validation seams each domain already ships —
//! `AuthoredCollider::{validate,is_stale}` + `bake_source` (C17),
//! `AtlasPlan::validate` (C14), `BoneClip::{validate,sample,
//! is_seamless}` (C08), `Skeleton::validate` + FK (C04),
//! `joint_limit_for` roles (C10) sampled through
//! `pose_limit_violations` + `foot_contacts` (C11), strict weights
//! (C07), `Pivot`/`FramePlacement` (C01) and the C22 candidate
//! provenance (`license`, `provider_class`, `fallback_used`) — and
//! turns them into one typed, deterministic report.
//!
//! The report separates two epistemic classes strictly:
//! - **Measured**: an objective defect with a measured value and a
//!   declared threshold (or an exact set-membership failure such as
//!   a dangling reference). Severity `error`. This is the class
//!   C27 fitness consumes as evidence.
//! - **Judgment**: an artistic/style advisory declared by this
//!   doctor (missing joint limits as a warning, naming style, key
//!   density, fake/fallback provenance of a published candidate).
//!   Severity `advisory`, listed in its own section, and it can
//!   never block a correction or be reported as an objective
//!   defect.
//!
//! Corrections are a declared, mechanical subset (renormalize
//! weights, rebake stale colliders, renumber duplicated draw
//! orders) applied only with explicit authorization, committed as
//! undoable `Set*StudioState` document commands, and followed by a
//! re-diagnosis of the corrected document (the focal checks that
//! ran are listed in the outcome). Without authorization the
//! doctor is read-only.
//!
//! Surfaces: this service + the batch `editor-doctor-cli`
//! (`doctor_cli`). GUI panel, SDK/MCP/WebMCP/Code-Mode dispatch:
//! **NOT_RUN** — declared here rather than faked; the shared
//! contract those surfaces would dispatch is the serde report
//! below, and C27 consumes diagnostics through this service.

pub mod asset;
pub mod correct;
pub mod impact;
pub mod motion;

use std::collections::BTreeSet;

use editor_model::atlas::AtlasPlan;
use editor_model::document::SceneDocument;
use editor_model::recipes::RecipeRegistry;
use editor_model::rig_motion::{DEFAULT_CONTACT_TOLERANCE, Terrain};
use editor_model::texture_set::TextureSet;
use serde::{Deserialize, Serialize};

use crate::extension::asset_factory::CandidateRecord;

/// Epistemic class of a finding: objective measurement versus
/// declared artistic judgment. The two classes never mix sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingClass {
    /// Measured against a threshold or exact reference set.
    Measured,
    /// Declared style/process advisory; never an objective defect.
    Judgment,
}

/// Severity carried by a finding. Measured defects are errors;
/// Judgment advisories are advisory by construction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingSeverity {
    /// Objective defect (Measured only).
    Error,
    /// Style/process advisory (Judgment only).
    Advisory,
}

/// Diagnostic category. Stable serde spellings: C27 fitness and the
/// CLI report key on these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoctorCategory {
    /// A `StableId` reference that does not resolve in its registry.
    DanglingReference,
    /// Missing/empty license on a published candidate (C22).
    License,
    /// Collider source edited since bake (`is_stale`, C17).
    GeometryStale,
    /// Source fails to bake at all (pinch / self-intersection, C17).
    GeometryBake,
    /// Stored collider snapshot fails its own `validate()` (C17).
    GeometryInvalid,
    /// Pivot outside `[0, 1]` or inconsistent with its frame (C01).
    Pivot,
    /// Atlas overlap / out-of-sheet / plan-invariant violation (C14).
    Atlas,
    /// Skin weights not normalized (C07) or naming unknown bones.
    SkinWeights,
    /// Duplicate base draw order across slots (C06).
    DrawOrder,
    /// Derivative stale or unpublished (C02 `RecipeRegistry`).
    DerivativeStale,
    /// Pose/clip sample exceeds a declared joint limit (C05/C10/C11).
    JointLimitViolation,
    /// Bone clip internally invalid (C08 `BoneClip::validate`).
    ClipInvalid,
    /// Event/marker duplicate, out of range, or unordered (C08).
    ClipEvents,
    /// Looping clip whose seam is not continuous (C08, Loop only).
    LoopSeam,
    /// Foot in support while dragging horizontally (C11 terrain).
    ContactSliding,
    /// Foot below terrain beyond the penetration tolerance (C11).
    ContactPenetration,
    /// Judgment: non-root bone without any declared joint limit.
    JointLimitMissing,
    /// Judgment: name does not follow the declared snake_case style.
    NamingStyle,
    /// Judgment: key density above the declared style threshold.
    KeyDensity,
    /// Judgment: published candidate provenance is fake/fallback.
    ProvenanceReview,
}

impl DoctorCategory {
    /// Stable snake_case token (the serde spelling).
    pub fn as_str(self) -> &'static str {
        match self {
            DoctorCategory::DanglingReference => "dangling_reference",
            DoctorCategory::License => "license",
            DoctorCategory::GeometryStale => "geometry_stale",
            DoctorCategory::GeometryBake => "geometry_bake",
            DoctorCategory::GeometryInvalid => "geometry_invalid",
            DoctorCategory::Pivot => "pivot",
            DoctorCategory::Atlas => "atlas",
            DoctorCategory::SkinWeights => "skin_weights",
            DoctorCategory::DrawOrder => "draw_order",
            DoctorCategory::DerivativeStale => "derivative_stale",
            DoctorCategory::JointLimitViolation => "joint_limit_violation",
            DoctorCategory::ClipInvalid => "clip_invalid",
            DoctorCategory::ClipEvents => "clip_events",
            DoctorCategory::LoopSeam => "loop_seam",
            DoctorCategory::ContactSliding => "contact_sliding",
            DoctorCategory::ContactPenetration => "contact_penetration",
            DoctorCategory::JointLimitMissing => "joint_limit_missing",
            DoctorCategory::NamingStyle => "naming_style",
            DoctorCategory::KeyDensity => "key_density",
            DoctorCategory::ProvenanceReview => "provenance_review",
        }
    }

    /// Parse a stable token; unknown tokens are an explicit error.
    pub fn from_name(name: &str) -> Result<Self, DoctorError> {
        const ALL: [DoctorCategory; 20] = [
            DoctorCategory::DanglingReference,
            DoctorCategory::License,
            DoctorCategory::GeometryStale,
            DoctorCategory::GeometryBake,
            DoctorCategory::GeometryInvalid,
            DoctorCategory::Pivot,
            DoctorCategory::Atlas,
            DoctorCategory::SkinWeights,
            DoctorCategory::DrawOrder,
            DoctorCategory::DerivativeStale,
            DoctorCategory::JointLimitViolation,
            DoctorCategory::ClipInvalid,
            DoctorCategory::ClipEvents,
            DoctorCategory::LoopSeam,
            DoctorCategory::ContactSliding,
            DoctorCategory::ContactPenetration,
            DoctorCategory::JointLimitMissing,
            DoctorCategory::NamingStyle,
            DoctorCategory::KeyDensity,
            DoctorCategory::ProvenanceReview,
        ];
        ALL.into_iter().find(|c| c.as_str() == name).ok_or_else(|| {
            DoctorError::Invalid(format!(
                "unknown doctor category '{name}' (valid: {})",
                ALL.iter()
                    .map(|c| c.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        })
    }
}

/// Kind of artifact a finding (or an impact query) names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactKind {
    /// Scene entity (`SceneDocument::entities`).
    Entity,
    /// Physics collider (C17).
    Collider,
    /// Rig bone (C04/C10).
    Bone,
    /// Rig slot (C06).
    Slot,
    /// Named skin (C06).
    Skin,
    /// Skeleton (identified by its `name`, the only id it carries).
    Skeleton,
    /// Bone clip (C08, identified by clip name).
    Clip,
    /// Packed atlas frame (C14).
    AtlasFrame,
    /// Atlas sheet (C14, identified by decimal index).
    AtlasSheet,
    /// Recipe definition (C02).
    Recipe,
    /// Derivative binding/record (C02).
    Derivative,
    /// Registry source asset input (C02, bytes key).
    AssetInput,
    /// Asset-factory candidate (C22).
    Candidate,
    /// Texture set (C15, identified by set name).
    TextureSet,
    /// Skinned mesh of a rig studio (C07).
    SkinnedMesh,
}

impl ArtifactKind {
    /// Stable snake_case token.
    pub fn as_str(self) -> &'static str {
        match self {
            ArtifactKind::Entity => "entity",
            ArtifactKind::Collider => "collider",
            ArtifactKind::Bone => "bone",
            ArtifactKind::Slot => "slot",
            ArtifactKind::Skin => "skin",
            ArtifactKind::Skeleton => "skeleton",
            ArtifactKind::Clip => "clip",
            ArtifactKind::AtlasFrame => "atlas_frame",
            ArtifactKind::AtlasSheet => "atlas_sheet",
            ArtifactKind::Recipe => "recipe",
            ArtifactKind::Derivative => "derivative",
            ArtifactKind::AssetInput => "asset_input",
            ArtifactKind::Candidate => "candidate",
            ArtifactKind::TextureSet => "texture_set",
            ArtifactKind::SkinnedMesh => "skinned_mesh",
        }
    }

    /// Parse a stable token; unknown tokens are an explicit error.
    pub fn from_name(name: &str) -> Result<Self, DoctorError> {
        const ALL: [ArtifactKind; 15] = [
            ArtifactKind::Entity,
            ArtifactKind::Collider,
            ArtifactKind::Bone,
            ArtifactKind::Slot,
            ArtifactKind::Skin,
            ArtifactKind::Skeleton,
            ArtifactKind::Clip,
            ArtifactKind::AtlasFrame,
            ArtifactKind::AtlasSheet,
            ArtifactKind::Recipe,
            ArtifactKind::Derivative,
            ArtifactKind::AssetInput,
            ArtifactKind::Candidate,
            ArtifactKind::TextureSet,
            ArtifactKind::SkinnedMesh,
        ];
        ALL.into_iter().find(|k| k.as_str() == name).ok_or_else(|| {
            DoctorError::Invalid(format!(
                "unknown artifact kind '{name}' (valid: {})",
                ALL.iter()
                    .map(|k| k.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        })
    }
}

/// A typed artifact reference: (kind, id). Ids are the domain's own
/// stable ids (clip/skeleton/texture-set names where the domain
/// carries no `StableId`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ArtifactRef {
    /// Artifact kind.
    pub kind: ArtifactKind,
    /// Domain identity of the artifact.
    pub id: String,
}

impl ArtifactRef {
    /// Build a reference from a kind and an id.
    pub fn new(kind: ArtifactKind, id: impl Into<String>) -> Self {
        Self {
            kind,
            id: id.into(),
        }
    }

    /// `kind:id` rendering used in evidence strings.
    pub fn describe(&self) -> String {
        format!("{}:{}", self.kind.as_str(), self.id)
    }
}

impl std::fmt::Display for ArtifactRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.describe())
    }
}

/// The measured quantity behind a Measured finding: the observed
/// value, its unit, and the declared threshold it was judged
/// against (`None` for exact set-membership failures such as a
/// dangling reference, where the threshold is existence itself).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Measurement {
    /// Observed value.
    pub value: f64,
    /// Unit token (`rad`, `units`, `units/s`, `px`, `ms`, …).
    pub unit: String,
    /// Declared threshold; the finding fires beyond it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold: Option<f64>,
}

/// One diagnostic finding. `subkey` is a deterministic tie-break
/// (e.g. the second frame of an overlapping pair, a clip time) so
/// equal inputs always produce byte-identical ordered reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    /// Category.
    pub category: DoctorCategory,
    /// Severity (Error for Measured, Advisory for Judgment).
    pub severity: FindingSeverity,
    /// Epistemic class.
    pub class: FindingClass,
    /// Artifact the finding is about.
    pub artifact: ArtifactRef,
    /// Measured value + threshold, when the check is quantitative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measurement: Option<Measurement>,
    /// What was sampled/checked (the evidence trail).
    pub evidence: String,
    /// Human/agent-readable explanation.
    pub message: String,
    /// Deterministic ordering tie-break within (category, artifact).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subkey: String,
}

impl Finding {
    /// An objective (Measured/Error) finding.
    pub fn measured(
        category: DoctorCategory,
        artifact: ArtifactRef,
        measurement: Option<Measurement>,
        evidence: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            category,
            severity: FindingSeverity::Error,
            class: FindingClass::Measured,
            artifact,
            measurement,
            evidence: evidence.into(),
            message: message.into(),
            subkey: String::new(),
        }
    }

    /// A style/process (Judgment/Advisory) finding.
    pub fn judgment(
        category: DoctorCategory,
        artifact: ArtifactRef,
        measurement: Option<Measurement>,
        evidence: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            category,
            severity: FindingSeverity::Advisory,
            class: FindingClass::Judgment,
            artifact,
            measurement,
            evidence: evidence.into(),
            message: message.into(),
            subkey: String::new(),
        }
    }

    /// Attach the deterministic tie-break.
    pub fn with_subkey(mut self, subkey: impl Into<String>) -> Self {
        self.subkey = subkey.into();
        self
    }
}

/// The full diagnostic report: Measured and Judgment findings in
/// separate, individually sorted sections. Deterministic: the
/// same inputs always yield an equal report (tested).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DoctorReport {
    /// Objective defects, sorted by (category, artifact, subkey).
    pub measured: Vec<Finding>,
    /// Style advisories, sorted the same way. Never blocks.
    pub judgment: Vec<Finding>,
}

impl DoctorReport {
    /// Build a report, sorting both sections deterministically.
    pub fn new(mut measured: Vec<Finding>, mut judgment: Vec<Finding>) -> Self {
        let key = |f: &Finding| {
            (
                f.category.as_str().to_string(),
                f.artifact.kind.as_str().to_string(),
                f.artifact.id.clone(),
                f.subkey.clone(),
                f.message.clone(),
            )
        };
        measured.sort_by_key(key);
        judgment.sort_by_key(key);
        Self { measured, judgment }
    }

    /// Number of Measured (objective-defect) findings.
    pub fn measured_count(&self) -> usize {
        self.measured.len()
    }

    /// Number of Judgment advisories.
    pub fn judgment_count(&self) -> usize {
        self.judgment.len()
    }

    /// True when no Measured defect was found (Judgment advisories
    /// may still be present; they never affect this).
    pub fn is_clean_measured(&self) -> bool {
        self.measured.is_empty()
    }

    /// Measured findings about one artifact.
    pub fn measured_for(&self, artifact: &ArtifactRef) -> Vec<&Finding> {
        self.measured
            .iter()
            .filter(|f| &f.artifact == artifact)
            .collect()
    }

    /// Categories present among Measured findings, sorted unique.
    pub fn measured_categories(&self) -> BTreeSet<DoctorCategory> {
        self.measured.iter().map(|f| f.category).collect()
    }
}

/// Errors of the doctor service itself (bad config, unauthorized
/// shapes, correction state validation). Per-artifact defects are
/// findings, never errors — diagnosis of a broken document is the
/// normal path, not a failure of the doctor.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum DoctorError {
    /// Invalid configuration or argument.
    #[error("invalid doctor input: {0}")]
    Invalid(String),
    /// A corrected state failed its domain validation; nothing was
    /// mutated.
    #[error("corrected state invalid: {0}")]
    CorrectionRejected(String),
}

/// Declared thresholds for every quantitative check. Defaults are
/// the doctor's published policy; callers may tighten them, and the
/// effective values are echoed into each finding's measurement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DoctorConfig {
    /// Declared terrain for contact checks. `None` derives a flat
    /// terrain at the feet's rest height (the C11/C12 bake rule).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terrain: Option<Terrain>,
    /// `|foot_y − terrain|` within this is "in support" (rig units).
    pub contact_tolerance: f32,
    /// Foot below terrain by more than this is penetration (rig
    /// units). Default 1.0: gross-breach policy above C11's 0.25
    /// contact band — sub-unit dips from bob/bake discretization
    /// (e.g. the verified C13 idle) are not objective defects;
    /// callers may tighten it.
    pub penetration_tolerance: f32,
    /// Sliding speed in support above this is sliding (rig units
    /// per second). Measured as forward foot scuff relative to the
    /// root and as uncompensated world glide while the root itself
    /// translates; the backward treadmill motion of an in-place
    /// gait stance (the C11 plant mechanic) is not sliding.
    pub sliding_threshold_units_per_sec: f32,
    /// Loop-seam discontinuity above this (rad for rotation,
    /// rig units for translation, unitless for scale) is a defect.
    pub seam_tolerance: f32,
    /// Samples per clip for joint/contact scans (endpoints included
    /// for non-looping clips).
    pub samples_per_clip: usize,
    /// Judgment only: keys per second per track above this is
    /// flagged as excessive density.
    pub key_density_judgment_per_sec: f32,
}

impl Default for DoctorConfig {
    fn default() -> Self {
        Self {
            terrain: None,
            contact_tolerance: DEFAULT_CONTACT_TOLERANCE,
            penetration_tolerance: 1.0,
            sliding_threshold_units_per_sec: 2.0,
            seam_tolerance: 0.01,
            samples_per_clip: 33,
            key_density_judgment_per_sec: 120.0,
        }
    }
}

impl DoctorConfig {
    /// Validate the declared thresholds (finite, in range).
    pub fn validate(&self) -> Result<(), DoctorError> {
        let bad = |m: String| DoctorError::Invalid(m);
        if !self.contact_tolerance.is_finite() || self.contact_tolerance < 0.0 {
            return Err(bad(format!(
                "contact_tolerance must be finite and >= 0 (got {})",
                self.contact_tolerance
            )));
        }
        if !self.penetration_tolerance.is_finite() || self.penetration_tolerance < 0.0 {
            return Err(bad(format!(
                "penetration_tolerance must be finite and >= 0 (got {})",
                self.penetration_tolerance
            )));
        }
        if !self.sliding_threshold_units_per_sec.is_finite()
            || self.sliding_threshold_units_per_sec < 0.0
        {
            return Err(bad(format!(
                "sliding threshold must be finite and >= 0 (got {})",
                self.sliding_threshold_units_per_sec
            )));
        }
        if !self.seam_tolerance.is_finite() || self.seam_tolerance < 0.0 {
            return Err(bad(format!(
                "seam tolerance must be finite and >= 0 (got {})",
                self.seam_tolerance
            )));
        }
        if self.samples_per_clip < 2 {
            return Err(bad(format!(
                "samples_per_clip must be >= 2 (got {})",
                self.samples_per_clip
            )));
        }
        if !self.key_density_judgment_per_sec.is_finite()
            || self.key_density_judgment_per_sec <= 0.0
        {
            return Err(bad(format!(
                "key density threshold must be finite and > 0 (got {})",
                self.key_density_judgment_per_sec
            )));
        }
        Ok(())
    }
}

/// Everything one diagnosis consumes: the scene document (holding
/// rig/physics/atlas studio states), optionally the C02 recipe
/// registry, C22 candidates, a standalone atlas plan and C15
/// texture sets. Owned clones keep the service free of lifetimes;
/// batch diagnosis is its intended use.
#[derive(Debug, Clone, Default)]
pub struct DoctorSnapshot {
    /// Scene document under diagnosis.
    pub document: Option<SceneDocument>,
    /// C02 registry (staleness + dangling inputs).
    pub recipes: Option<RecipeRegistry>,
    /// C22 candidates (license + provenance checks).
    pub candidates: Vec<CandidateRecord>,
    /// Standalone C14 plan (else the document's atlas studio plan).
    pub atlas_plan: Option<AtlasPlan>,
    /// C15 texture sets (impact graph; no direct findings).
    pub texture_sets: Vec<TextureSet>,
}

impl DoctorSnapshot {
    /// Snapshot wrapping one document only.
    pub fn from_document(document: SceneDocument) -> Self {
        Self {
            document: Some(document),
            ..Self::default()
        }
    }

    /// The atlas plan to check: the explicit one when given, else
    /// the document's atlas-studio plan (cloned; studio states are
    /// read out of the document by value, the repo pattern).
    pub fn effective_atlas_plan(&self) -> Option<AtlasPlan> {
        if let Some(plan) = &self.atlas_plan {
            return Some(plan.clone());
        }
        self.document
            .as_ref()
            .and_then(|d| d.atlas_studio())
            .and_then(|s| s.plan)
    }
}

/// Diagnose a whole snapshot: Asset Doctor checks (references,
/// licenses, geometry, pivots, atlas, weights, draw orders, joint
/// coverage, derivative staleness) plus Motion Doctor checks
/// (seam, events, sampled joints, contacts) over the document's
/// rig studio, when present.
pub fn diagnose(
    snapshot: &DoctorSnapshot,
    config: &DoctorConfig,
) -> Result<DoctorReport, DoctorError> {
    config.validate()?;
    let mut measured = Vec::new();
    let mut judgment = Vec::new();
    asset::check_all(snapshot, config, &mut measured, &mut judgment);
    if let Some(document) = &snapshot.document {
        if let Some(rig) = document.rig_studio() {
            motion::check_rig_studio(&rig, config, &mut measured, &mut judgment);
        }
    }
    Ok(DoctorReport::new(measured, judgment))
}

/// Convenience: diagnose one document under the default config.
pub fn diagnose_document(document: &SceneDocument) -> DoctorReport {
    let snapshot = DoctorSnapshot::from_document(document.clone());
    diagnose(&snapshot, &DoctorConfig::default()).expect("default doctor config is valid")
}

/// Declared snake_case style for names (Judgment checks): lowercase
/// ASCII letter followed by lowercase letters, digits, underscores.
pub(crate) fn is_snake_case_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

pub use correct::{
    CorrectionAuthorization, CorrectionKind, CorrectionOutcome, CorrectionRecord,
    apply_corrections, apply_doctor_command,
};
pub use impact::{DoctorImpact, impact_of};
