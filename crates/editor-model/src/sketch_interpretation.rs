//! Sketch-to-Scene / Sketch-to-Rig: structured strokes → editable
//! candidates with explicit per-element uncertainty (TASK-253).
//!
//! TASK-252 already converts viewport gestures to World-space
//! semantic refs and proposals; this module is the next step on
//! the same foundations — it interprets *structured* vector
//! strokes (world points, however the caller obtained them: the
//! Semantic Canvas screen door, the SDK/DSL, a file, or an image
//! provider) into platform geometry and IK pose targets, each as
//! an explicitly uncertain, editable candidate element. Nothing
//! is applied here: the output is a [`SketchCandidate`] the
//! caller (human reviewer, agent, GUI) edits and only then turns
//! into a reviewable [`PendingChangeSet`] through
//! [`SketchCandidate::change_set`] — the same TASK-248
//! transactional surface every other proposal uses.
//!
//! ## No new engine (the TASK-253 constraint, honoured)
//!
//! Every conversion reuses an existing one:
//!
//! - screen pixels → World: TASK-252 `stroke_to_world_points`
//!   (screen coordinates are never retained, let alone persisted);
//! - platform shape validation / stroke expansion: C03
//!   `geometry` (`Silhouette::validate`, `stroke_polyline`);
//! - platform physics: C17 `AuthoredCollider::bake` over a
//!   `ColliderSource::Silhouette`, persisted through the existing
//!   Physics Studio store and `Command::SetPhysicsStudioState`
//!   (TASK-241's by-reference collider pattern);
//! - pose validation: the existing C05 solver (`solve_rig`) run
//!   as a probe with the sketched goal moved — the exact write
//!   TASK-252's `ik_goal_change_set` performs, generalized to
//!   several goals in one proposal;
//! - revision stamping: TASK-247 `SemanticRef::for_bone` and
//!   `document_revision`.
//!
//! ## Classification rules (deterministic, declared)
//!
//! A stroke may carry an author [`SketchHint`]:
//!
//! - `Platform` + closed loop (≥ 3 points, `closed` flag or the
//!   stroke returns to its first point): the loop is the platform
//!   boundary — a filled [`Silhouette`], validated, then baked to
//!   a solid collider. An open polyline (≥ 2 points) is expanded
//!   with `stroke_polyline` at the declared platform thickness.
//!   Uncertainty 0.10 (the author declared the intent; only the
//!   thickness/outline is inferred).
//! - `Pose`: the stroke's last point is the desired effector
//!   position. It is matched against the effectors of the IK
//!   goals already on the document's rig instances (FK positions,
//!   identity root — the same space TASK-252 uses). One clear
//!   nearest effector inside the match tolerance → IK candidate,
//!   probed through `solve_rig`. Uncertainty 0.15, raised when
//!   the probe does not reach the target.
//! - `Unknown` (unlabelled): the intent is *inferred*, so the
//!   uncertainty is honest about it —
//!   closed loop → platform-inferred (0.55);
//!   open, mostly-horizontal polyline (x-span ≥ 4× y-span) →
//!   platform-inferred (0.65);
//!   a single distinct point → pose-inferred against the nearest
//!   effector (0.70);
//!   anything else → `Uninterpreted` (0.85): the points are kept
//!   verbatim and **no interpretation is invented**.
//!
//! ## Ambiguity always requires review
//!
//! An element carries `requires_review` when its uncertainty
//! reaches the options threshold, when geometry validation
//! failed, when a pose stroke matches no effector — or matches
//! two effectors near-equally (the ambiguity band: second-best
//! distance minus best ≤ max(1.0, 25% of best)) — or when the IK
//! probe cannot reach the sketched target. [`SketchCandidate::
//! change_set`] refuses typed (`review_required`, listing every
//! pending element) while any element is flagged: an ambiguous
//! sketch can never become a silent single interpretation. The
//! reviewer resolves flags explicitly —
//! [`SketchCandidate::confirm`] for an interpretation that is
//! already built and merely flagged, or
//! [`SketchCandidate::reclassify_as_platform`] /
//! [`SketchCandidate::reclassify_as_pose`] to choose a different
//! reading, which re-runs the same validation and may itself
//! land flagged (unreachable pose) until confirmed.
//!
//! ## Image input and providers (explicitly NOT_RUN here)
//!
//! [`SketchImageProvider`] is the seam an image provider plugs
//! into. **No real provider is wired in this slice**: upstream
//! `ai-proxy` is an LLM proxy server that `editor-model` does
//! not (and must not) depend on, and no vision provider exists in
//! the workspace to call. The shipped [`NoSketchImageProvider`]
//! fails typed (`image_provider_unavailable`), so image input is
//! NOT_RUN — declared, never silently passed. When a real
//! provider is wired (untrusted code only behind effective
//! OpenSandbox, per the task constraint), its output enters as
//! ordinary strokes with hints forcibly downgraded to `Unknown`:
//! provider output is untrusted input subject to the same
//! validation and review rules above, never a bypass.
//!
//! ## Explicitly NOT_RUN / limits
//!
//! - **GUI / WASM / surfaces**: pure-core only, like TASK-252's
//!   module. No viewport capture UI, no SDK/CLI/MCP wiring in
//!   this slice; every type is serde so adapters can carry them
//!   verbatim once wired.
//! - **Platform rendering**: the changeset creates a marker
//!   entity at the platform bounds centre (asset-less Sprite2D
//!   quad, TASK-252's preview fallback) plus the baked collider
//!   that carries the real world-space geometry by reference.
//!   Drawing the silhouette mesh is the Bevy preview's existing
//!   collider/sprite path, not added here.
//! - **Self-intersecting / < 3-point closed loops** stay
//!   `Uninterpreted`-grade evidence (flagged, geometry absent)
//!   instead of being repaired silently.

use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;

use crate::command::Command;
use crate::component::ComponentInstance;
use crate::composition::RigPoint;
use crate::document::{SceneDocument, Vec2};
use crate::error_code::ErrorCode;
use crate::geometry::{
    Affine2D, Bounds, FillRule, GeometryError, Silhouette, StrokeOptions, stroke_polyline,
};
use crate::ids::StableId;
use crate::pending_change_set::{PendingChangeSet, ProposalError};
use crate::physics::{
    AuthoredCollider, BakeOptions, ColliderRole, ColliderSource, CollisionFilter, PhysicsError,
    PhysicsMaterial,
};
use crate::rig::evaluate_fk;
use crate::rig_ik::{DEFAULT_IK_TOLERANCE, IkStatus, solve_rig};
use crate::semantic_canvas::{CanvasError, ScreenPoint, ViewportTransform, stroke_to_world_points};
use crate::semantic_selection::{
    ObservedRevision, ResolutionContext, Selection, SelectionError, SemanticRef, SemanticTarget,
    document_revision, resolve_ref,
};

/// Format version stamped on every [`SketchCandidate`].
pub const SKETCH_FORMAT_VERSION: u32 = 1;
/// Default full thickness (world units) of an open platform stroke.
pub const DEFAULT_PLATFORM_THICKNESS: f32 = 12.0;
/// Default world-unit radius inside which a pose stroke may match
/// an IK effector.
pub const DEFAULT_POSE_MATCH_TOLERANCE: f32 = 24.0;
/// Default uncertainty at/above which an element requires review.
pub const DEFAULT_REVIEW_UNCERTAINTY: f32 = 0.5;

/// Uncertainty of a hinted platform (author-declared intent).
const UNC_HINTED_PLATFORM: f32 = 0.10;
/// Uncertainty of a hinted pose with a clear effector match.
const UNC_HINTED_POSE: f32 = 0.15;
/// Uncertainty of an inferred closed-loop platform.
const UNC_INFERRED_CLOSED_PLATFORM: f32 = 0.55;
/// Uncertainty of an inferred horizontal platform.
const UNC_INFERRED_OPEN_PLATFORM: f32 = 0.65;
/// Uncertainty of an inferred pose (single-point stroke).
const UNC_INFERRED_POSE: f32 = 0.70;
/// Uncertainty of an uninterpreted stroke.
const UNC_UNINTERPRETED: f32 = 0.85;
/// Uncertainty floor for any element whose validation failed or
/// whose reading is ambiguous.
const UNC_AMBIGUOUS: f32 = 0.90;
/// A pose match is ambiguous when the runner-up effector is this
/// much farther than the best, at most: `max(1.0, 25% of best)`.
const AMBIGUITY_ABS: f32 = 1.0;
const AMBIGUITY_REL: f32 = 0.25;

/// Structured sketch-interpretation errors. Selection, proposal,
/// geometry and physics failures forward their existing error
/// objects verbatim (same `{code, message}` contract); the
/// sketch-local variants cover review gating, staleness and the
/// unavailable image provider.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum SketchError {
    /// Forwarded Semantic Canvas conversion failure.
    #[error(transparent)]
    Canvas(#[from] CanvasError),
    /// Forwarded TASK-247 selection failure.
    #[error(transparent)]
    Selection(#[from] SelectionError),
    /// Forwarded TASK-248 proposal-shape failure.
    #[error(transparent)]
    Proposal(#[from] ProposalError),
    /// Forwarded C03 geometry failure (recorded on the element,
    /// surfaced here by reclassification builders).
    #[error(transparent)]
    Geometry(#[from] GeometryError),
    /// Forwarded C17 physics failure.
    #[error(transparent)]
    Physics(#[from] PhysicsError),
    /// Structurally malformed sketch input (empty/duplicate
    /// stroke ids, non-finite points, unknown element, …).
    #[error("invalid sketch input: {0}")]
    InvalidInput(String),
    /// Sketch options out of range.
    #[error("invalid sketch options: {0}")]
    InvalidOptions(String),
    /// A changeset was requested while elements still require
    /// review; carries every pending element id. Nothing is
    /// built — ambiguity is never applied silently.
    #[error("sketch interpretation requires review for element(s): {elements:?}")]
    ReviewRequired {
        /// Element ids still flagged for review.
        elements: Vec<String>,
    },
    /// The document moved since the sketch was interpreted; the
    /// candidate is never silently re-stamped.
    #[error("stale sketch: interpreted against revision {expected}, document is at {actual}")]
    StaleSketch {
        /// Revision the candidate was stamped with.
        expected: String,
        /// Document revision now.
        actual: String,
    },
    /// The picked bone is not the effector of any IK goal on its
    /// rig instance (mirrors TASK-252's `no_ik_goal`).
    #[error("no IK goal for bone '{bone}' in rig instance '{instance}'")]
    NoIkGoal {
        /// Rig instance that was looked up.
        instance: StableId,
        /// Bone that has no IK goal.
        bone: StableId,
    },
    /// No image provider is wired (image input NOT_RUN).
    #[error("no sketch image provider is wired: image input is NOT_RUN in this slice")]
    ImageUnavailable,
    /// Malformed image buffer handed to a provider.
    #[error("invalid sketch image: {0}")]
    InvalidImage(String),
}

impl SketchError {
    /// Stable machine-readable code shared by every surface.
    pub fn code(&self) -> ErrorCode {
        match self {
            SketchError::Canvas(e) => e.code(),
            SketchError::Selection(e) => e.code(),
            SketchError::Proposal(e) => e.code(),
            SketchError::Geometry(_) => ErrorCode::GeometryError,
            SketchError::Physics(_) => ErrorCode::PhysicsError,
            SketchError::InvalidInput(_) => ErrorCode::InvalidInput,
            SketchError::InvalidOptions(_) => ErrorCode::InvalidOptions,
            SketchError::ReviewRequired { .. } => ErrorCode::ReviewRequired,
            SketchError::StaleSketch { .. } => ErrorCode::StaleSketch,
            SketchError::NoIkGoal { .. } => ErrorCode::NoIkGoal,
            SketchError::ImageUnavailable => ErrorCode::ImageProviderUnavailable,
            SketchError::InvalidImage(_) => ErrorCode::InvalidImage,
        }
    }

    /// Human-readable message, identical on every surface.
    pub fn message(&self) -> String {
        match self {
            SketchError::Canvas(e) => e.message(),
            SketchError::Selection(e) => e.message(),
            SketchError::Proposal(e) => e.message(),
            SketchError::Geometry(e) => e.to_string(),
            SketchError::Physics(e) => e.to_string(),
            other => other.to_string(),
        }
    }

    /// The shared `error` object: `{code, message}` plus typed
    /// detail fields. Forwarded failures keep their contract
    /// objects verbatim.
    pub fn error_object(&self) -> serde_json::Value {
        match self {
            SketchError::Canvas(e) => return e.error_object(),
            SketchError::Selection(e) => return e.error_object(),
            SketchError::Proposal(e) => return e.error_object(),
            _ => {}
        }
        let mut error = json!({ "code": self.code().as_str(), "message": self.message() });
        match self {
            SketchError::ReviewRequired { elements } => {
                error["elements"] = json!(elements);
            }
            SketchError::StaleSketch { expected, actual } => {
                error["expected"] = json!(expected);
                error["actual"] = json!(actual);
            }
            SketchError::NoIkGoal { instance, bone } => {
                error["instance"] = json!(instance.as_str());
                error["bone"] = json!(bone.as_str());
            }
            _ => {}
        }
        error
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Input: structured strokes and options
// ─────────────────────────────────────────────────────────────────────────

/// Author-declared intent of a stroke, when the caller knows it.
/// `Unknown` is the default: intent is then inferred by the
/// deterministic rules in the module docs and priced with
/// honestly higher uncertainty.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SketchHint {
    /// The stroke outlines (closed) or traces (open) a platform.
    Platform,
    /// The stroke's last point is a desired effector position.
    Pose,
    /// No declared intent; infer (and charge uncertainty for it).
    #[default]
    Unknown,
}

/// One structured stroke in **World space** (y-up). Screen-space
/// strokes enter through [`SketchStroke::from_screen`], which
/// converts via TASK-252 and retains no pixel. Points are kept
/// verbatim on the produced element (`source_points`) so a
/// reviewer can reclassify without re-drawing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SketchStroke {
    /// Caller-stable stroke identity (unique within one input;
    /// also the element id in the candidate).
    pub id: String,
    /// Author-declared intent, when known.
    #[serde(default)]
    pub hint: SketchHint,
    /// True when the stroke is a closed loop (boundary traced
    /// back to its start), whether or not the first point repeats.
    #[serde(default)]
    pub closed: bool,
    /// World-space points in gesture order.
    pub points: Vec<Vec2>,
}

impl SketchStroke {
    /// Build a world-space stroke from a drawn screen stroke
    /// through `viewport` (TASK-252 conversion; consecutive
    /// duplicates collapse, pixels are not retained).
    pub fn from_screen(
        id: impl Into<String>,
        hint: SketchHint,
        closed: bool,
        viewport: &ViewportTransform,
        stroke: &[ScreenPoint],
    ) -> Result<Self, SketchError> {
        Ok(Self {
            id: id.into(),
            hint,
            closed,
            points: stroke_to_world_points(viewport, stroke)?,
        })
    }
}

/// A complete sketch: the strokes to interpret, in order.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SketchInput {
    /// Structured strokes (may be empty → empty candidate).
    #[serde(default)]
    pub strokes: Vec<SketchStroke>,
}

/// Interpretation tuning. All values are validated before use;
/// the defaults are the module constants.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SketchOptions {
    /// Full thickness (world units, finite > 0) used to expand an
    /// open platform stroke into a filled outline.
    pub platform_thickness: f32,
    /// World-unit radius for matching a pose stroke to an IK
    /// effector (finite ≥ 0).
    pub pose_match_tolerance: f32,
    /// Uncertainty (0..=1) at/above which an element requires
    /// review before it may enter a changeset.
    pub review_uncertainty: f32,
}

impl Default for SketchOptions {
    fn default() -> Self {
        Self {
            platform_thickness: DEFAULT_PLATFORM_THICKNESS,
            pose_match_tolerance: DEFAULT_POSE_MATCH_TOLERANCE,
            review_uncertainty: DEFAULT_REVIEW_UNCERTAINTY,
        }
    }
}

impl SketchOptions {
    fn validate(&self) -> Result<(), SketchError> {
        if !self.platform_thickness.is_finite() || self.platform_thickness <= 0.0 {
            return Err(SketchError::InvalidOptions(format!(
                "platform_thickness must be finite and > 0, got {}",
                self.platform_thickness
            )));
        }
        if !self.pose_match_tolerance.is_finite() || self.pose_match_tolerance < 0.0 {
            return Err(SketchError::InvalidOptions(format!(
                "pose_match_tolerance must be finite and >= 0, got {}",
                self.pose_match_tolerance
            )));
        }
        if !self.review_uncertainty.is_finite() || !(0.0..=1.0).contains(&self.review_uncertainty) {
            return Err(SketchError::InvalidOptions(format!(
                "review_uncertainty must be within 0..=1, got {}",
                self.review_uncertainty
            )));
        }
        Ok(())
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Output: the editable candidate
// ─────────────────────────────────────────────────────────────────────────

/// What an element was interpreted as. `Uninterpreted` means no
/// reading was invented: the stroke may be a trajectory, a
/// scribble, or an intent this slice does not claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SketchElementKind {
    /// Platform geometry (silhouette + baked solid collider).
    Platform,
    /// IK goal target probed through the existing solver.
    IkGoal,
    /// No interpretation claimed; points preserved for review.
    Uninterpreted,
}

/// A validated platform reading: the filled silhouette, its
/// baked solid collider (world-space polygons, TASK-241 pattern)
/// and its bounds. Editable: rebake/replace the collider source
/// through the ordinary Physics Studio authoring path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SketchPlatform {
    /// Validated filled outline in world space.
    pub silhouette: Silhouette,
    /// Baked solid collider over `silhouette`
    /// (`ColliderSource::Silhouette`).
    pub collider: AuthoredCollider,
    /// Axis-aligned bounds of the silhouette.
    pub bounds: Bounds,
}

/// A validated IK pose reading: the effector bone ref (stamped
/// against the document at interpret time), the sketched target
/// in rig space, and what the existing solver actually did with
/// it (status + achieved error — reported truthfully, never
/// rounded up to "reached").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SketchIkTarget {
    /// Effector bone ref, stamped at interpret time.
    pub bone: SemanticRef,
    /// Desired effector position in rig space (world units, y-up).
    pub target: Vec2,
    /// Solver status for the sketched goal.
    pub status: IkStatus,
    /// `|achieved − target|` in rig units under the probe solve.
    pub achieved_error: f32,
}

/// One interpreted stroke: its reading (or lack of one), its
/// explicit uncertainty, whether a reviewer must look at it
/// before it may be applied, and the human-readable reasons
/// behind both — the audit trail of the interpretation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SketchElement {
    /// Element id (the source stroke id).
    pub id: String,
    /// Stroke this element came from.
    pub source_stroke_id: String,
    /// The reading claimed for the stroke.
    pub kind: SketchElementKind,
    /// 0 = author-declared and validated … 1 = no reading.
    /// At/above the options review threshold the element is
    /// flagged (see `requires_review`).
    pub uncertainty: f32,
    /// True while a reviewer must resolve this element before
    /// [`SketchCandidate::change_set`] will build anything.
    pub requires_review: bool,
    /// Why this uncertainty/flag — recorded, never silent.
    pub reasons: Vec<String>,
    /// Original world points, verbatim (post-dedup), so the
    /// element can be reclassified without re-drawing.
    pub source_points: Vec<Vec2>,
    /// Whether the source stroke declared itself a closed loop.
    #[serde(default)]
    pub source_closed: bool,
    /// Platform reading, when one validated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<SketchPlatform>,
    /// IK reading, when one validated (probe-solved).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ik: Option<SketchIkTarget>,
}

/// The editable result of interpreting one sketch against one
/// observed document revision. Apply nothing implicitly: build
/// a changeset with [`Self::change_set`] once every flagged
/// element has been explicitly resolved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SketchCandidate {
    /// [`SKETCH_FORMAT_VERSION`] of this candidate.
    pub format_version: u32,
    /// Document revision the sketch was interpreted against.
    pub base_revision: String,
    /// One element per input stroke, in input order.
    pub elements: Vec<SketchElement>,
}

impl SketchCandidate {
    /// Elements still awaiting reviewer resolution.
    pub fn needs_review(&self) -> Vec<&SketchElement> {
        self.elements.iter().filter(|e| e.requires_review).collect()
    }

    /// Look up one element by id.
    pub fn element(&self, id: &str) -> Option<&SketchElement> {
        self.elements.iter().find(|e| e.id == id)
    }

    fn element_mut(&mut self, id: &str) -> Result<&mut SketchElement, SketchError> {
        self.elements
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| SketchError::InvalidInput(format!("unknown sketch element '{id}'")))
    }

    /// Explicitly accept an already-built interpretation the
    /// reviewer has inspected (e.g. an inferred platform, or an
    /// unreachable-but-intended pose). Records the confirmation
    /// in `reasons`. Fails typed when the element carries no
    /// validated reading — confirming nothing would invent one.
    pub fn confirm(&mut self, id: &str) -> Result<(), SketchError> {
        let element = self.element_mut(id)?;
        if element.platform.is_none() && element.ik.is_none() {
            return Err(SketchError::InvalidInput(format!(
                "element '{id}' has no validated interpretation to confirm; \
                 reclassify it explicitly instead"
            )));
        }
        element.requires_review = false;
        element.reasons.push("confirmed by reviewer".to_string());
        Ok(())
    }

    /// Re-read an element as a platform, running the same
    /// geometry + bake validation as interpretation. Lands
    /// flagged-for-confirmation only if validation fails (then
    /// the typed error is returned and the element is left with
    /// the failure recorded and no geometry).
    pub fn reclassify_as_platform(
        &mut self,
        id: &str,
        options: &SketchOptions,
    ) -> Result<(), SketchError> {
        options.validate()?;
        let (points, closed) = {
            let e = self.element(id).ok_or_else(|| {
                SketchError::InvalidInput(format!("unknown sketch element '{id}'"))
            })?;
            (
                e.source_points.clone(),
                is_closed_loop(&e.source_points, e.source_closed),
            )
        };
        let entity_id = platform_entity_id(id);
        let platform = build_platform(&points, closed, options.platform_thickness, &entity_id, id);
        let element = self.element_mut(id)?;
        element.ik = None;
        match platform {
            Ok(platform) => {
                element.kind = SketchElementKind::Platform;
                element.uncertainty = UNC_HINTED_PLATFORM;
                element.requires_review = false;
                element.platform = Some(platform);
                element.reasons = vec!["reclassified as platform by reviewer".to_string()];
                Ok(())
            }
            Err(err) => {
                element.kind = SketchElementKind::Platform;
                element.platform = None;
                element.uncertainty = UNC_AMBIGUOUS;
                element.requires_review = true;
                element.reasons.push(format!(
                    "platform reclassification failed: {}",
                    err.message()
                ));
                Err(err)
            }
        }
    }

    /// Re-read an element as an IK pose for one explicitly named
    /// effector bone, targeting the stroke's last point. The
    /// bone must carry an IK goal on the instance (never
    /// invented); the probe solve runs against `doc`. An
    /// unreachable target lands flagged until [`Self::confirm`].
    pub fn reclassify_as_pose(
        &mut self,
        doc: &SceneDocument,
        id: &str,
        instance: &StableId,
        bone: &StableId,
    ) -> Result<(), SketchError> {
        let target = {
            let e = self.element(id).ok_or_else(|| {
                SketchError::InvalidInput(format!("unknown sketch element '{id}'"))
            })?;
            *e.source_points.last().ok_or_else(|| {
                SketchError::InvalidInput(format!("element '{id}' has no points to pose"))
            })?
        };
        let ik = probe_ik_target(doc, instance.clone(), bone.clone(), target)?;
        let element = self.element_mut(id)?;
        element.kind = SketchElementKind::IkGoal;
        element.platform = None;
        element.ik = Some(ik);
        if element.ik.as_ref().unwrap().status == IkStatus::Reached {
            element.uncertainty = UNC_HINTED_POSE;
            element.requires_review = false;
            element.reasons = vec!["reclassified as pose by reviewer".to_string()];
        } else {
            element.uncertainty = UNC_AMBIGUOUS;
            element.requires_review = true;
            element.reasons = vec![format!(
                "reclassified as pose by reviewer; probe status {:?} — confirm explicitly",
                element.ik.as_ref().unwrap().status
            )];
        }
        Ok(())
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Interpretation core
// ─────────────────────────────────────────────────────────────────────────

/// Collapse consecutive duplicate points (TASK-252 rule). Does
/// not validate finiteness; callers check first.
fn dedup_consecutive(points: &[Vec2]) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = Vec::with_capacity(points.len());
    for &p in points {
        if out.last() != Some(&p) {
            out.push(p);
        }
    }
    out
}

/// Closed-loop test: the author flag, or the stroke explicitly
/// returns to its first point (≥ 3 distinct points).
fn is_closed_loop(points: &[Vec2], declared_closed: bool) -> bool {
    if declared_closed {
        return points.len() >= 3;
    }
    points.len() >= 4
        && points.first() == points.last()
        && dedup_consecutive(&points[..points.len() - 1]).len() >= 3
}

/// Platform entity id minted for one element in a changeset.
fn platform_entity_id(element_id: &str) -> StableId {
    StableId::new(format!("sketch_{element_id}_platform"))
}

/// Platform collider id baked for one element.
fn platform_collider_id(element_id: &str) -> StableId {
    StableId::new(format!("sketch_{element_id}_collider"))
}

/// Build and validate a platform reading from world points:
/// closed loops are filled boundaries; open strokes are expanded
/// at `thickness` with the existing C03 stroke expansion. The
/// result silhouette is validated and baked to a solid collider
/// through the existing C17 bake (concave outlines decompose).
fn build_platform(
    points: &[Vec2],
    closed: bool,
    thickness: f32,
    entity_id: &StableId,
    element_id: &str,
) -> Result<SketchPlatform, SketchError> {
    let silhouette = if closed {
        let mut contour = points.to_vec();
        if contour.len() > 1 && contour.first() == contour.last() {
            contour.pop();
        }
        let sil = Silhouette::single(contour, FillRule::NonZero);
        sil.validate()?;
        sil.normalized()
    } else {
        stroke_polyline(points, false, &StrokeOptions::new(thickness))?.normalized()
    };
    let bounds = silhouette.bounds().ok_or_else(|| {
        SketchError::InvalidInput(format!(
            "platform element '{element_id}' produced an empty silhouette"
        ))
    })?;
    let collider = AuthoredCollider::bake(
        platform_collider_id(element_id),
        Some(entity_id.clone()),
        ColliderRole::Solid,
        PhysicsMaterial::default(),
        CollisionFilter::default(),
        ColliderSource::Silhouette(silhouette.clone()),
        BakeOptions {
            simplify_tolerance: None,
            decompose_convex: true,
        },
    )?;
    collider.validate()?;
    Ok(SketchPlatform {
        silhouette,
        collider,
        bounds,
    })
}

/// One IK effector currently on the document: owning instance,
/// effector bone, FK position (identity root).
struct EffectorSite {
    instance: StableId,
    bone: StableId,
    position: Vec2,
}

fn effector_sites(doc: &SceneDocument) -> Vec<EffectorSite> {
    let Some(state) = doc.rig_studio() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for instance in &state.instances {
        let Some(def) = state
            .definitions
            .iter()
            .find(|d| d.id == instance.definition_id)
        else {
            continue;
        };
        let Ok(fk) = evaluate_fk(&def.skeleton, Some(&instance.pose)) else {
            continue;
        };
        for goal in &instance.ik_goals {
            if let Some(affine) = fk.get(&goal.effector) {
                out.push(EffectorSite {
                    instance: instance.id.clone(),
                    bone: goal.effector.clone(),
                    position: Vec2::new(affine.e, affine.f),
                });
            }
        }
    }
    out
}

fn distance(a: Vec2, b: Vec2) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

/// Probe one IK goal through the existing solver: clone the rig
/// state, move this instance's goal for `bone` to `target`,
/// solve once, and report the solver's own status/error for
/// that goal. A bone with no IK goal is typed
/// [`SketchError::NoIkGoal`] — chains are never invented.
fn probe_ik_target(
    doc: &SceneDocument,
    instance_id: StableId,
    bone_id: StableId,
    target: Vec2,
) -> Result<SketchIkTarget, SketchError> {
    let mut state = doc
        .rig_studio()
        .ok_or_else(|| SketchError::Selection(SelectionError::NoRigState))?;
    let definition = state
        .definitions
        .iter()
        .find(|d| {
            state
                .instances
                .iter()
                .any(|i| i.id == instance_id && i.definition_id == d.id)
        })
        .cloned()
        .ok_or_else(|| {
            SketchError::Selection(SelectionError::UnknownInstance(instance_id.clone()))
        })?;
    let instance = state
        .instances
        .iter_mut()
        .find(|i| i.id == instance_id)
        .expect("instance located above");
    let goal_index = instance
        .ik_goals
        .iter()
        .position(|g| g.effector == bone_id)
        .ok_or_else(|| SketchError::NoIkGoal {
            instance: instance_id.clone(),
            bone: bone_id.clone(),
        })?;
    instance.ik_goals[goal_index].target = RigPoint::new(target.x, target.y);
    let goals = instance.ik_goals.clone();
    let pose = instance.pose.clone();
    let solution = solve_rig(
        &definition.skeleton,
        Some(&pose),
        &Affine2D::identity(),
        &goals,
        &[],
        DEFAULT_IK_TOLERANCE,
    )
    .map_err(|e| SketchError::InvalidInput(format!("IK probe solve failed: {e}")))?;
    let report = &solution.ik[goal_index];
    Ok(SketchIkTarget {
        bone: SemanticRef::for_bone(doc, instance_id, bone_id),
        target,
        status: report.status,
        achieved_error: report.error,
    })
}

/// Classify a pose reading against the document's effectors.
/// Returns the element fields; ambiguity (no match, or two
/// near-equal matches) always lands flagged with both readings
/// named in `reasons` — never a coin flip.
fn pose_element(
    stroke: &SketchStroke,
    points: &[Vec2],
    doc: &SceneDocument,
    options: &SketchOptions,
    base_uncertainty: f32,
    inferred: bool,
) -> SketchElement {
    let target = *points.last().expect("non-empty points checked by caller");
    let label = if inferred { "inferred pose" } else { "pose" };
    let sites = effector_sites(doc);
    let mut ranked: Vec<(f32, &EffectorSite)> = sites
        .iter()
        .map(|s| (distance(target, s.position), s))
        .filter(|(d, _)| *d <= options.pose_match_tolerance)
        .collect();
    ranked.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    let mut element = SketchElement {
        id: stroke.id.clone(),
        source_stroke_id: stroke.id.clone(),
        kind: SketchElementKind::Uninterpreted,
        uncertainty: UNC_AMBIGUOUS,
        requires_review: true,
        reasons: Vec::new(),
        source_points: points.to_vec(),
        source_closed: stroke.closed,
        platform: None,
        ik: None,
    };
    match ranked.split_first() {
        None => {
            let nearest = sites
                .iter()
                .map(|s| distance(target, s.position))
                .fold(f32::INFINITY, f32::min);
            element.reasons.push(format!(
                "{label}: no IK effector within {} world units of ({}, {}); nearest is {nearest:.1} away",
                options.pose_match_tolerance, target.x, target.y
            ));
            element
        }
        Some((&(best_dist, best), rest)) => {
            let ambiguous = rest.first().is_some_and(|(second_dist, _)| {
                second_dist - best_dist <= AMBIGUITY_ABS.max(AMBIGUITY_REL * best_dist)
            });
            if ambiguous {
                let second = rest[0].1;
                element.reasons.push(format!(
                    "{label}: ambiguous — effectors {} (in {}) and {} (in {}) are both \
                     within tolerance at distances {best_dist:.1} and {:.1}; \
                     reviewer must choose",
                    best.bone, best.instance, second.bone, second.instance, rest[0].0
                ));
                return element;
            }
            match probe_ik_target(doc, best.instance.clone(), best.bone.clone(), target) {
                Ok(ik) => {
                    element.kind = SketchElementKind::IkGoal;
                    let reached = ik.status == IkStatus::Reached;
                    element.uncertainty = if reached {
                        base_uncertainty
                    } else {
                        UNC_AMBIGUOUS
                    };
                    element.requires_review =
                        !reached || base_uncertainty >= options.review_uncertainty;
                    element.reasons.push(format!(
                        "{label}: effector {} in instance {} at distance {best_dist:.1}; \
                         probe status {:?}, achieved error {:.3}{}",
                        best.bone,
                        best.instance,
                        ik.status,
                        ik.achieved_error,
                        if reached {
                            ""
                        } else {
                            " — unreachable as sketched, confirm explicitly"
                        }
                    ));
                    element.ik = Some(ik);
                    element
                }
                Err(err) => {
                    element
                        .reasons
                        .push(format!("{label}: IK probe failed: {}", err.message()));
                    element
                }
            }
        }
    }
}

/// Classify one platform reading (hinted or inferred).
fn platform_element(
    stroke: &SketchStroke,
    points: &[Vec2],
    options: &SketchOptions,
    uncertainty: f32,
    inferred: bool,
) -> SketchElement {
    let closed = is_closed_loop(points, stroke.closed);
    let label = if inferred {
        "inferred platform"
    } else {
        "platform"
    };
    let mut element = SketchElement {
        id: stroke.id.clone(),
        source_stroke_id: stroke.id.clone(),
        kind: SketchElementKind::Platform,
        uncertainty,
        requires_review: uncertainty >= options.review_uncertainty,
        reasons: Vec::new(),
        source_points: points.to_vec(),
        source_closed: stroke.closed,
        platform: None,
        ik: None,
    };
    let entity_id = platform_entity_id(&stroke.id);
    match build_platform(
        points,
        closed,
        options.platform_thickness,
        &entity_id,
        &stroke.id,
    ) {
        Ok(platform) => {
            element.reasons.push(format!(
                "{label}: {} stroke validated as silhouette (area {:.1}), collider '{}' baked solid",
                if closed { "closed" } else { "open" },
                platform.collider.area(),
                platform.collider.id
            ));
            element.platform = Some(platform);
        }
        Err(err) => {
            element.uncertainty = UNC_AMBIGUOUS;
            element.requires_review = true;
            element.reasons.push(format!(
                "{label}: geometry rejected: {} — no geometry claimed",
                err.message()
            ));
        }
    }
    element
}

fn uninterpreted_element(stroke: &SketchStroke, points: &[Vec2], reason: String) -> SketchElement {
    SketchElement {
        id: stroke.id.clone(),
        source_stroke_id: stroke.id.clone(),
        kind: SketchElementKind::Uninterpreted,
        uncertainty: UNC_UNINTERPRETED,
        requires_review: true,
        reasons: vec![reason],
        source_points: points.to_vec(),
        source_closed: stroke.closed,
        platform: None,
        ik: None,
    }
}

/// Mostly-horizontal test for inferred open platforms:
/// x-span at least 4× the y-span (and non-zero).
fn mostly_horizontal(points: &[Vec2]) -> bool {
    let min_x = points.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
    let max_x = points.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
    let min_y = points.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
    let max_y = points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
    let span_x = max_x - min_x;
    span_x > 0.0 && span_x >= 4.0 * (max_y - min_y)
}

/// Interpret one sketch against the document as observed now.
/// Pure: builds the candidate, mutates nothing, applies nothing.
pub fn interpret_sketch(
    doc: &SceneDocument,
    input: &SketchInput,
    options: &SketchOptions,
) -> Result<SketchCandidate, SketchError> {
    options.validate()?;
    let mut seen: Vec<&str> = Vec::with_capacity(input.strokes.len());
    for stroke in &input.strokes {
        if stroke.id.trim().is_empty() {
            return Err(SketchError::InvalidInput(
                "stroke id must be non-empty".to_string(),
            ));
        }
        if seen.contains(&stroke.id.as_str()) {
            return Err(SketchError::InvalidInput(format!(
                "duplicate stroke id '{}'",
                stroke.id
            )));
        }
        seen.push(&stroke.id);
        for p in &stroke.points {
            if !p.x.is_finite() || !p.y.is_finite() {
                return Err(SketchError::InvalidInput(format!(
                    "stroke '{}' has a non-finite point ({}, {})",
                    stroke.id, p.x, p.y
                )));
            }
        }
    }

    let mut elements = Vec::with_capacity(input.strokes.len());
    for stroke in &input.strokes {
        let points = dedup_consecutive(&stroke.points);
        let element = if points.is_empty() {
            uninterpreted_element(
                stroke,
                &points,
                "empty stroke: no points, no reading claimed".to_string(),
            )
        } else {
            match stroke.hint {
                SketchHint::Platform => {
                    if is_closed_loop(&points, stroke.closed) {
                        platform_element(stroke, &points, options, UNC_HINTED_PLATFORM, false)
                    } else if points.len() >= 2 {
                        platform_element(stroke, &points, options, UNC_HINTED_PLATFORM, false)
                    } else {
                        let mut e = uninterpreted_element(
                            stroke,
                            &points,
                            "hinted platform from a single point: no outline to validate"
                                .to_string(),
                        );
                        e.kind = SketchElementKind::Platform;
                        e.uncertainty = UNC_AMBIGUOUS;
                        e
                    }
                }
                SketchHint::Pose => {
                    pose_element(stroke, &points, doc, options, UNC_HINTED_POSE, false)
                }
                SketchHint::Unknown => {
                    if is_closed_loop(&points, stroke.closed) {
                        platform_element(
                            stroke,
                            &points,
                            options,
                            UNC_INFERRED_CLOSED_PLATFORM,
                            true,
                        )
                    } else if points.len() >= 2 && mostly_horizontal(&points) {
                        platform_element(stroke, &points, options, UNC_INFERRED_OPEN_PLATFORM, true)
                    } else if points.len() == 1 {
                        pose_element(stroke, &points, doc, options, UNC_INFERRED_POSE, true)
                    } else {
                        uninterpreted_element(
                            stroke,
                            &points,
                            "unlabelled non-horizontal open stroke: intent not claimed \
                             (trajectory, decoration, or platform edge?) — reviewer must choose"
                                .to_string(),
                        )
                    }
                }
            }
        };
        elements.push(element);
    }

    Ok(SketchCandidate {
        format_version: SKETCH_FORMAT_VERSION,
        base_revision: document_revision(doc),
        elements,
    })
}

// ─────────────────────────────────────────────────────────────────────────
// Candidate → reviewable proposal
// ─────────────────────────────────────────────────────────────────────────

impl SketchCandidate {
    /// Turn a fully-resolved candidate into one reviewable
    /// Agent [`PendingChangeSet`]:
    ///
    /// - one `CreateEntity` per platform (marker entity at the
    ///   bounds centre, TASK-252 preview fallback components)
    ///   plus one `SetPhysicsStudioState` adding every baked
    ///   collider by reference to its entity (TASK-241 pattern);
    /// - one `SetRigStudioState` when any IK element is present,
    ///   with every sketched goal moved and the pose re-solved
    ///   through the existing solver before the state is written
    ///   (generalizing TASK-252's single-goal builder).
    ///
    /// Refusals, all typed and before anything is built: any
    /// element still `requires_review` ([`SketchError::ReviewRequired`]
    /// listing them all — ambiguity is never applied silently);
    /// a document that moved since interpretation
    /// ([`SketchError::StaleSketch`]); platform entity/collider
    /// ids already present in `doc`; a stale bone ref. The
    /// proposal's base guard is the candidate's stamped revision
    /// and its selection carries the IK bone refs, so the
    /// TASK-248 transactional validate/apply path re-checks all
    /// of it again. Nothing here applies anything.
    pub fn change_set(
        &self,
        doc: &SceneDocument,
        change_id: &str,
        submitted_at_ms: u64,
    ) -> Result<PendingChangeSet, SketchError> {
        if self.format_version != SKETCH_FORMAT_VERSION {
            return Err(SketchError::InvalidInput(format!(
                "unsupported sketch candidate format version {} (expected {})",
                self.format_version, SKETCH_FORMAT_VERSION
            )));
        }
        let pending: Vec<String> = self
            .elements
            .iter()
            .filter(|e| e.requires_review)
            .map(|e| e.id.clone())
            .collect();
        if !pending.is_empty() {
            return Err(SketchError::ReviewRequired { elements: pending });
        }
        let actual = document_revision(doc);
        if actual != self.base_revision {
            return Err(SketchError::StaleSketch {
                expected: self.base_revision.clone(),
                actual,
            });
        }
        if self.elements.is_empty() {
            return Err(SketchError::InvalidInput(
                "sketch candidate has no elements; nothing to propose".to_string(),
            ));
        }

        let mut ops: Vec<serde_json::Value> = Vec::new();
        let mut rationale_parts: Vec<String> = Vec::new();

        // Platforms: marker entities + one physics-studio write.
        let mut new_colliders: Vec<AuthoredCollider> = Vec::new();
        for element in &self.elements {
            let Some(platform) = &element.platform else {
                continue;
            };
            let entity_id = platform_entity_id(&element.id);
            if doc.entities.iter().any(|e| e.id == entity_id) {
                return Err(SketchError::InvalidInput(format!(
                    "platform entity '{entity_id}' already exists in the document"
                )));
            }
            if platform.collider.id != platform_collider_id(&element.id) {
                return Err(SketchError::InvalidInput(format!(
                    "element '{}' collider id '{}' does not match its baked identity; \
                     re-interpret or reclassify before proposing",
                    element.id, platform.collider.id
                )));
            }
            let center = platform.bounds.center();
            let command = Command::CreateEntity {
                id: entity_id.clone(),
                name: format!("Sketch platform {}", element.id),
                components: vec![
                    ComponentInstance {
                        type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
                        values: json!({
                            "translation": {"x": center.x, "y": center.y},
                            "rotation": 0.0,
                            "scale": {"x": 1.0, "y": 1.0},
                        }),
                    },
                    ComponentInstance {
                        type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
                        values: json!({
                            "asset": "",
                            "color": {"r": 0.35, "g": 0.75, "b": 1.0, "a": 1.0},
                            "anchor": "Center",
                        }),
                    },
                ],
            };
            ops.push(serde_json::to_value(&command).expect("command serializes"));
            rationale_parts.push(format!(
                "platform {} (collider {}, area {:.1})",
                element.id,
                platform.collider.id,
                platform.collider.area()
            ));
            new_colliders.push(platform.collider.clone());
        }
        if !new_colliders.is_empty() {
            let mut physics = doc.physics_studio().unwrap_or_default();
            for collider in &new_colliders {
                if physics.get_collider(&collider.id).is_some() {
                    return Err(SketchError::InvalidInput(format!(
                        "collider '{}' already exists in the document physics studio",
                        collider.id
                    )));
                }
                physics.add_collider(collider.clone())?;
            }
            physics.validate()?;
            ops.push(
                serde_json::to_value(Command::SetPhysicsStudioState {
                    state: Some(physics),
                })
                .expect("command serializes"),
            );
        }

        // IK goals: one rig-studio write, goals applied in order,
        // pose re-solved per goal exactly as TASK-252 does.
        let mut bone_refs: Vec<SemanticRef> = Vec::new();
        let ik_elements: Vec<&SketchElement> =
            self.elements.iter().filter(|e| e.ik.is_some()).collect();
        if !ik_elements.is_empty() {
            let mut state = doc
                .rig_studio()
                .ok_or_else(|| SketchError::Selection(SelectionError::NoRigState))?;
            for element in &ik_elements {
                let ik = element.ik.as_ref().expect("filtered above");
                let (instance_id, bone_id) = match &ik.bone.target {
                    SemanticTarget::Bone { instance, bone } => (instance.clone(), bone.clone()),
                    other => {
                        return Err(SketchError::InvalidInput(format!(
                            "element '{}' IK bone ref is {}, expected bone",
                            element.id,
                            other.kind()
                        )));
                    }
                };
                resolve_ref(doc, &ResolutionContext::default(), &ik.bone)?;
                let definition = state
                    .definitions
                    .iter()
                    .find(|d| {
                        state
                            .instances
                            .iter()
                            .any(|i| i.id == instance_id && i.definition_id == d.id)
                    })
                    .cloned()
                    .ok_or_else(|| {
                        SketchError::Selection(SelectionError::UnknownInstance(instance_id.clone()))
                    })?;
                let instance = state
                    .instances
                    .iter_mut()
                    .find(|i| i.id == instance_id)
                    .expect("instance located above");
                let goal_index = instance
                    .ik_goals
                    .iter()
                    .position(|g| g.effector == bone_id)
                    .ok_or_else(|| SketchError::NoIkGoal {
                        instance: instance_id.clone(),
                        bone: bone_id.clone(),
                    })?;
                instance.ik_goals[goal_index].target = RigPoint::new(ik.target.x, ik.target.y);
                let goals = instance.ik_goals.clone();
                let pose = instance.pose.clone();
                let solution = solve_rig(
                    &definition.skeleton,
                    Some(&pose),
                    &Affine2D::identity(),
                    &goals,
                    &[],
                    DEFAULT_IK_TOLERANCE,
                )
                .map_err(|e| {
                    SketchError::InvalidInput(format!(
                        "IK solve for element '{}' failed: {e}",
                        element.id
                    ))
                })?;
                if let Some(inst) = state.instances.iter_mut().find(|i| i.id == instance_id) {
                    inst.pose = solution.pose;
                }
                bone_refs.push(ik.bone.clone());
                rationale_parts.push(format!(
                    "IK goal {} -> bone {bone_id} in instance {instance_id} at ({}, {})",
                    element.id, ik.target.x, ik.target.y
                ));
            }
            state.refresh_compat_view();
            state.validate().map_err(|e| {
                SketchError::InvalidInput(format!("rig studio state invalid after IK: {e}"))
            })?;
            ops.push(
                serde_json::to_value(Command::SetRigStudioState { state: Some(state) })
                    .expect("command serializes"),
            );
        }

        if ops.is_empty() {
            return Err(SketchError::InvalidInput(
                "sketch candidate produced no operations (every element lacks \
                 a validated reading); resolve flagged elements first"
                    .to_string(),
            ));
        }
        let cs = PendingChangeSet {
            id: change_id.to_string(),
            origin: crate::transaction::ChangeOrigin::Agent,
            actor: crate::principal::Principal::Agent("sketch-interpreter".to_string()),
            rationale: format!(
                "sketch interpretation ({} element(s)): {}",
                self.elements.len(),
                rationale_parts.join("; ")
            ),
            ops,
            submitted_at_ms,
            base_revision: Some(ObservedRevision::new(self.base_revision.clone())),
            selection: if bone_refs.is_empty() {
                None
            } else {
                Some(Selection::new(bone_refs))
            },
        };
        cs.validate_shape()?;
        Ok(cs)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Image provider seam (NOT_RUN: no real provider wired)
// ─────────────────────────────────────────────────────────────────────────

/// An image handed to a [`SketchImageProvider`]: raw RGBA pixels,
/// row-major, row 0 = top (the AlphaImage convention). Validated
/// for shape before any provider sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SketchImage {
    /// Image width in pixels (> 0).
    pub width: u32,
    /// Image height in pixels (> 0).
    pub height: u32,
    /// RGBA bytes, `width * height * 4` long.
    pub rgba: Vec<u8>,
}

impl SketchImage {
    fn validate(&self) -> Result<(), SketchError> {
        if self.width == 0 || self.height == 0 {
            return Err(SketchError::InvalidImage(format!(
                "image dimensions must be positive, got {}x{}",
                self.width, self.height
            )));
        }
        let expected = (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| SketchError::InvalidImage("image dimensions overflow".to_string()))?;
        if self.rgba.len() != expected {
            return Err(SketchError::InvalidImage(format!(
                "rgba buffer has {} bytes, expected {expected} for {}x{}",
                self.rgba.len(),
                self.width,
                self.height
            )));
        }
        Ok(())
    }
}

/// Seam for an image-capable sketch provider. A conforming
/// provider runs any untrusted computation only behind effective
/// OpenSandbox and returns *structured strokes*; it never
/// returns geometry, colliders, or goals directly — the core
/// re-validates everything through the same interpretation path
/// as hand-drawn vector input, with hints forcibly downgraded
/// to [`SketchHint::Unknown`] (see [`interpret_sketch_image`]).
pub trait SketchImageProvider {
    /// Extract structured strokes (world-space points) from an image.
    fn interpret_image(&self, image: &SketchImage) -> Result<Vec<SketchStroke>, SketchError>;
}

/// The provider shipped in this slice: none. Image input is
/// NOT_RUN; calling it fails typed instead of pretending.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoSketchImageProvider;

impl SketchImageProvider for NoSketchImageProvider {
    fn interpret_image(&self, _image: &SketchImage) -> Result<Vec<SketchStroke>, SketchError> {
        Err(SketchError::ImageUnavailable)
    }
}

/// Interpret an image through a provider: validate the buffer,
/// collect strokes, downgrade every provider-claimed hint to
/// `Unknown` (provider output is untrusted; inferred intent
/// always pays the inference uncertainty and review rules), then
/// run the ordinary vector interpretation.
pub fn interpret_sketch_image(
    doc: &SceneDocument,
    provider: &dyn SketchImageProvider,
    image: &SketchImage,
    options: &SketchOptions,
) -> Result<SketchCandidate, SketchError> {
    image.validate()?;
    let mut strokes = provider.interpret_image(image)?;
    for stroke in &mut strokes {
        stroke.hint = SketchHint::Unknown;
    }
    interpret_sketch(doc, &SketchInput { strokes }, options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Entity;
    use crate::ids::LocalId;
    use crate::rig::evaluate_fk;
    use crate::rig_studio::RigStudioState;
    use crate::rig_templates::{RigTemplateKind, RigTemplateParams};
    use std::collections::BTreeMap;

    fn stroke(id: &str, hint: SketchHint, closed: bool, points: &[(f32, f32)]) -> SketchStroke {
        SketchStroke {
            id: id.to_string(),
            hint,
            closed,
            points: points.iter().map(|&(x, y)| Vec2::new(x, y)).collect(),
        }
    }

    fn rect_stroke(id: &str, hint: SketchHint) -> SketchStroke {
        stroke(
            id,
            hint,
            true,
            &[(0.0, 0.0), (200.0, 0.0), (200.0, 40.0), (0.0, 40.0)],
        )
    }

    fn rig_doc() -> (SceneDocument, StableId, StableId, StableId) {
        // (doc, instance, effector-of-ik-goal, root bone)
        let state = RigStudioState::from_template(
            RigTemplateKind::Biped,
            &RigTemplateParams {
                size: 180.0,
                segments: 2,
                limb_pairs: 0,
                limb_segments: 0,
            },
            42,
        )
        .expect("template rig");
        let instance = state.selected_instance.clone().expect("selected");
        let effector = state.ik_goals[0].effector.clone();
        let root_bone = state.skeleton.bones[0].id.clone();
        let mut doc = SceneDocument::default();
        doc.set_rig_studio(Some(state));
        (doc, instance, effector, root_bone)
    }

    fn fk_position(doc: &SceneDocument, bone: &StableId) -> Vec2 {
        let state = doc.rig_studio().expect("rig");
        state.world_positions(None).expect("fk")[bone]
    }

    #[test]
    fn hinted_closed_platform_validates_and_builds_changeset() {
        let doc = SceneDocument::default();
        let input = SketchInput {
            strokes: vec![rect_stroke("p1", SketchHint::Platform)],
        };
        let candidate = interpret_sketch(&doc, &input, &SketchOptions::default()).unwrap();
        assert_eq!(candidate.format_version, SKETCH_FORMAT_VERSION);
        assert_eq!(candidate.base_revision, document_revision(&doc));
        let el = candidate.element("p1").unwrap();
        assert_eq!(el.kind, SketchElementKind::Platform);
        assert!(!el.requires_review, "hinted platform: {el:?}");
        assert!((el.uncertainty - 0.10).abs() < 1e-6);
        let platform = el.platform.as_ref().expect("geometry");
        platform.silhouette.validate().expect("silhouette valid");
        platform.collider.validate().expect("collider valid");
        assert!(
            (platform.collider.area() - 8000.0).abs() < 1.0,
            "area {}",
            platform.collider.area()
        );
        assert_eq!(
            platform.collider.owner_entity,
            Some(platform_entity_id("p1"))
        );

        let cs = candidate
            .change_set(&doc, "cs-sketch-1", 1)
            .expect("changeset");
        assert_eq!(cs.origin, crate::transaction::ChangeOrigin::Agent);
        assert_eq!(cs.actor, crate::principal::Principal::Agent("sketch-interpreter".to_string()));
        assert_eq!(cs.ops.len(), 2, "entity + physics studio");
        let typed = cs.typed_ops().unwrap();
        assert!(
            matches!(typed[0], Command::CreateEntity { .. }),
            "{:?}",
            typed[0]
        );
        let Command::SetPhysicsStudioState {
            state: Some(physics),
        } = &typed[1]
        else {
            panic!("expected SetPhysicsStudioState, got {:?}", typed[1]);
        };
        let collider = physics
            .get_collider(&platform_collider_id("p1"))
            .expect("baked");
        assert_eq!(collider.role, ColliderRole::Solid);
        cs.validate_against(&doc, &ResolutionContext::default())
            .expect("validates against observed doc");
    }

    #[test]
    fn hinted_open_platform_expands_stroke_outline() {
        let doc = SceneDocument::default();
        let input = SketchInput {
            strokes: vec![stroke(
                "ledge",
                SketchHint::Platform,
                false,
                &[(0.0, 10.0), (100.0, 10.0), (200.0, 30.0)],
            )],
        };
        let candidate = interpret_sketch(&doc, &input, &SketchOptions::default()).unwrap();
        let el = candidate.element("ledge").unwrap();
        assert_eq!(el.kind, SketchElementKind::Platform);
        assert!(!el.requires_review);
        let platform = el.platform.as_ref().expect("geometry");
        // Length ~202 × thickness 12 ≈ 2424 (caps/joins shave a little).
        let area = platform.collider.area();
        assert!(area > 1800.0 && area < 2700.0, "stroke area {area}");
        assert!(platform.bounds.width() > 190.0);
    }

    #[test]
    fn hinted_pose_matches_effector_and_solves() {
        let (doc, instance, effector, _root) = rig_doc();
        let eff_pos = fk_position(&doc, &effector);
        // Near the effector's current FK position: inside the
        // match tolerance and trivially reachable.
        let target = Vec2::new(eff_pos.x + 10.0, eff_pos.y + 5.0);
        let input = SketchInput {
            strokes: vec![stroke(
                "pose1",
                SketchHint::Pose,
                false,
                &[(eff_pos.x, eff_pos.y), (target.x, target.y)],
            )],
        };
        let candidate = interpret_sketch(&doc, &input, &SketchOptions::default()).unwrap();
        let el = candidate.element("pose1").unwrap();
        assert_eq!(el.kind, SketchElementKind::IkGoal, "{el:?}");
        assert!(!el.requires_review);
        let ik = el.ik.as_ref().unwrap();
        assert_eq!(ik.status, IkStatus::Reached);
        assert!(ik.achieved_error < 0.1, "error {}", ik.achieved_error);
        assert_eq!(ik.target, target);
        match &ik.bone.target {
            SemanticTarget::Bone {
                instance: i,
                bone: b,
            } => {
                assert_eq!(*i, instance);
                assert_eq!(*b, effector);
            }
            other => panic!("expected bone ref, got {other:?}"),
        }

        let cs = candidate
            .change_set(&doc, "cs-pose-1", 2)
            .expect("changeset");
        assert_eq!(cs.ops.len(), 1);
        let typed = cs.typed_ops().unwrap();
        let Command::SetRigStudioState {
            state: Some(new_state),
        } = &typed[0]
        else {
            panic!("expected SetRigStudioState, got {:?}", typed[0]);
        };
        let inst = new_state
            .instances
            .iter()
            .find(|i| i.id == instance)
            .unwrap();
        let def = new_state
            .definitions
            .iter()
            .find(|d| d.id == inst.definition_id)
            .unwrap();
        let fk = evaluate_fk(&def.skeleton, Some(&inst.pose)).unwrap();
        let eff = fk.get(&effector).unwrap();
        let dist = ((eff.e - target.x).powi(2) + (eff.f - target.y).powi(2)).sqrt();
        assert!(
            dist < 0.5,
            "effector should reach sketched target, dist {dist}"
        );
        cs.validate_against(&doc, &ResolutionContext::default())
            .expect("validates against observed doc");
    }

    #[test]
    fn platform_and_pose_in_one_candidate_build_one_changeset() {
        let (mut doc, _instance, effector, _root) = rig_doc();
        let eff_pos = fk_position(&doc, &effector);
        let target = Vec2::new(eff_pos.x - 8.0, eff_pos.y + 4.0);
        let input = SketchInput {
            strokes: vec![
                rect_stroke("ground", SketchHint::Platform),
                stroke("arm", SketchHint::Pose, false, &[(target.x, target.y)]),
            ],
        };
        let candidate = interpret_sketch(&doc, &input, &SketchOptions::default()).unwrap();
        assert!(
            candidate.needs_review().is_empty(),
            "{:?}",
            candidate.needs_review()
        );
        let cs = candidate
            .change_set(&doc, "cs-both-1", 3)
            .expect("changeset");
        // platform entity + physics state + rig state.
        assert_eq!(cs.ops.len(), 3);
        let typed = cs.typed_ops().unwrap();
        assert!(matches!(typed[0], Command::CreateEntity { .. }));
        assert!(matches!(typed[1], Command::SetPhysicsStudioState { .. }));
        assert!(matches!(typed[2], Command::SetRigStudioState { .. }));
        cs.validate_against(&doc, &ResolutionContext::default())
            .expect("validates against observed doc");
        let _ = &mut doc;
    }

    #[test]
    fn unknown_open_horizontal_is_inferred_and_flagged_until_confirmed() {
        let doc = SceneDocument::default();
        let input = SketchInput {
            strokes: vec![stroke(
                "scribble-line",
                SketchHint::Unknown,
                false,
                &[(0.0, 0.0), (150.0, 4.0), (300.0, 0.0)],
            )],
        };
        let mut candidate = interpret_sketch(&doc, &input, &SketchOptions::default()).unwrap();
        let el = candidate.element("scribble-line").unwrap();
        assert_eq!(el.kind, SketchElementKind::Platform);
        assert!(el.platform.is_some());
        assert!(
            el.requires_review,
            "inferred intent must be reviewed: {el:?}"
        );
        assert_eq!(candidate.needs_review().len(), 1);

        let err = candidate
            .change_set(&doc, "cs-x", 1)
            .expect_err("review gate");
        assert_eq!(err.code().as_str(), "review_required");
        assert_eq!(err.error_object()["elements"], json!(["scribble-line"]));

        candidate.confirm("scribble-line").unwrap();
        assert!(candidate.needs_review().is_empty());
        let cs = candidate
            .change_set(&doc, "cs-x", 1)
            .expect("after confirm");
        cs.validate_against(&doc, &ResolutionContext::default())
            .unwrap();
    }

    #[test]
    fn unknown_closed_loop_is_inferred_platform_flagged() {
        let doc = SceneDocument::default();
        let input = SketchInput {
            strokes: vec![rect_stroke("blob", SketchHint::Unknown)],
        };
        let candidate = interpret_sketch(&doc, &input, &SketchOptions::default()).unwrap();
        let el = candidate.element("blob").unwrap();
        assert_eq!(el.kind, SketchElementKind::Platform);
        assert!(el.platform.is_some());
        assert!(el.requires_review, "inferred closed loop: {el:?}");
        assert!(
            el.reasons.iter().any(|r| r.contains("inferred platform")),
            "{:?}",
            el.reasons
        );
    }

    #[test]
    fn unknown_diagonal_is_uninterpreted_and_reclassifiable_only_explicitly() {
        let (doc, instance, effector, _root) = rig_doc();
        let eff_pos = fk_position(&doc, &effector);
        let input = SketchInput {
            strokes: vec![stroke(
                "diag",
                SketchHint::Unknown,
                false,
                &[(0.0, 0.0), (eff_pos.x, eff_pos.y)],
            )],
        };
        let mut candidate = interpret_sketch(&doc, &input, &SketchOptions::default()).unwrap();
        let el = candidate.element("diag").unwrap();
        assert_eq!(el.kind, SketchElementKind::Uninterpreted, "{el:?}");
        assert!(el.requires_review);
        assert!(el.platform.is_none() && el.ik.is_none());

        // Confirming nothing must fail: no silent invention.
        let err = candidate.confirm("diag").expect_err("nothing to confirm");
        assert_eq!(err.code().as_str(), "invalid_input");
        assert_eq!(
            candidate.change_set(&doc, "cs-d", 1).unwrap_err().code().as_str(),
            "review_required"
        );

        // Explicit reviewer choice: pose, targeting the last point.
        candidate
            .reclassify_as_pose(&doc, "diag", &instance, &effector)
            .unwrap();
        let el = candidate.element("diag").unwrap();
        assert_eq!(el.kind, SketchElementKind::IkGoal);
        assert!(!el.requires_review, "{el:?}");
        let cs = candidate
            .change_set(&doc, "cs-d", 1)
            .expect("after reclassify");
        cs.validate_against(&doc, &ResolutionContext::default())
            .unwrap();

        // A bone with no IK goal can never be posed into existence.
        let err = candidate
            .reclassify_as_pose(&doc, "diag", &instance, &_root)
            .expect_err("root has no goal");
        assert_eq!(err.code().as_str(), "no_ik_goal");
    }

    #[test]
    fn diagonal_scribble_reclassifies_as_platform() {
        let doc = SceneDocument::default();
        let input = SketchInput {
            strokes: vec![stroke(
                "slope",
                SketchHint::Unknown,
                false,
                &[(0.0, 0.0), (80.0, 60.0), (160.0, 120.0)],
            )],
        };
        let mut candidate = interpret_sketch(&doc, &input, &SketchOptions::default()).unwrap();
        assert_eq!(
            candidate.element("slope").unwrap().kind,
            SketchElementKind::Uninterpreted
        );
        candidate
            .reclassify_as_platform("slope", &SketchOptions::default())
            .unwrap();
        let el = candidate.element("slope").unwrap();
        assert_eq!(el.kind, SketchElementKind::Platform);
        assert!(el.platform.is_some());
        assert!(!el.requires_review);
        candidate.change_set(&doc, "cs-s", 1).expect("changeset");
    }

    #[test]
    fn ambiguous_pose_two_effectors_at_same_spot_requires_review() {
        let (mut doc, instance, effector, _root) = rig_doc();
        // Second instance of the same rig at the same pose: both
        // effectors sit at the identical FK position, so a sketch
        // there matches two effectors equally — ambiguous.
        let mut state = doc.rig_studio().unwrap();
        let mut twin = state.instances[0].clone();
        twin.id = StableId::new("rig_twin");
        state.instances.push(twin);
        doc.set_rig_studio(Some(state));
        let eff_pos = fk_position(&doc, &effector);
        let input = SketchInput {
            strokes: vec![stroke(
                "pose-amb",
                SketchHint::Pose,
                false,
                &[(eff_pos.x, eff_pos.y)],
            )],
        };
        let candidate = interpret_sketch(&doc, &input, &SketchOptions::default()).unwrap();
        let el = candidate.element("pose-amb").unwrap();
        assert_eq!(el.kind, SketchElementKind::Uninterpreted, "{el:?}");
        assert!(el.requires_review);
        assert!(el.ik.is_none(), "ambiguity must not pick a winner: {el:?}");
        assert!(
            el.reasons.iter().any(|r| r.contains("ambiguous")),
            "{:?}",
            el.reasons
        );
        assert_eq!(
            candidate.change_set(&doc, "cs-amb", 1).unwrap_err().code().as_str(),
            "review_required"
        );
        let _ = instance;
    }

    #[test]
    fn unreachable_pose_is_reported_truthfully_and_flagged() {
        let (doc, _instance, _effector, _root) = rig_doc();
        let options = SketchOptions {
            pose_match_tolerance: 100_000.0,
            ..SketchOptions::default()
        };
        let input = SketchInput {
            strokes: vec![stroke("far", SketchHint::Pose, false, &[(5000.0, 5000.0)])],
        };
        let mut candidate = interpret_sketch(&doc, &input, &options).unwrap();
        let el = candidate.element("far").unwrap();
        assert_eq!(el.kind, SketchElementKind::IkGoal, "{el:?}");
        let ik = el.ik.as_ref().unwrap();
        assert_eq!(ik.status, IkStatus::UnreachableTooFar);
        assert!(ik.achieved_error > 100.0, "error {}", ik.achieved_error);
        assert!(el.requires_review, "unreachable as sketched: {el:?}");
        // Explicit confirmation accepts the stretched pose.
        candidate.confirm("far").unwrap();
        assert!(!candidate.element("far").unwrap().requires_review);
    }

    #[test]
    fn pose_with_no_matching_effector_is_flagged_with_nearest_distance() {
        let doc = SceneDocument::default(); // no rig at all
        let input = SketchInput {
            strokes: vec![stroke(
                "ghost-pose",
                SketchHint::Pose,
                false,
                &[(10.0, 10.0)],
            )],
        };
        let candidate = interpret_sketch(&doc, &input, &SketchOptions::default()).unwrap();
        let el = candidate.element("ghost-pose").unwrap();
        assert_eq!(el.kind, SketchElementKind::Uninterpreted, "{el:?}");
        assert!(el.requires_review);
        assert!(el.reasons[0].contains("no IK effector"), "{:?}", el.reasons);
    }

    #[test]
    fn self_intersecting_hinted_platform_is_rejected_not_repaired() {
        let doc = SceneDocument::default();
        let bowtie = stroke(
            "bowtie",
            SketchHint::Platform,
            true,
            &[(0.0, 0.0), (100.0, 100.0), (100.0, 0.0), (0.0, 100.0)],
        );
        let input = SketchInput {
            strokes: vec![bowtie],
        };
        let candidate = interpret_sketch(&doc, &input, &SketchOptions::default()).unwrap();
        let el = candidate.element("bowtie").unwrap();
        assert_eq!(el.kind, SketchElementKind::Platform);
        assert!(el.platform.is_none(), "no geometry claimed: {el:?}");
        assert!(el.requires_review);
        assert!(
            el.reasons.iter().any(|r| r.contains("geometry rejected")),
            "{:?}",
            el.reasons
        );
    }

    #[test]
    fn stale_candidate_is_refused_typed() {
        let mut doc = SceneDocument::default();
        doc.entities.push(Entity {
            id: StableId::new("seed"),
            local_id: LocalId::new("seed"),
            name: "Seed".to_string(),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        });
        let input = SketchInput {
            strokes: vec![rect_stroke("p1", SketchHint::Platform)],
        };
        let candidate = interpret_sketch(&doc, &input, &SketchOptions::default()).unwrap();
        doc.entities[0].name = "Moved".to_string();
        let err = candidate
            .change_set(&doc, "cs-stale", 1)
            .expect_err("stale");
        assert_eq!(err.code().as_str(), "stale_sketch");
        assert_eq!(err.error_object()["actual"], document_revision(&doc));
    }

    #[test]
    fn malformed_inputs_fail_typed() {
        let doc = SceneDocument::default();
        // Duplicate stroke ids.
        let dup = SketchInput {
            strokes: vec![
                rect_stroke("a", SketchHint::Platform),
                rect_stroke("a", SketchHint::Platform),
            ],
        };
        assert_eq!(
            interpret_sketch(&doc, &dup, &SketchOptions::default())
                .unwrap_err()
                .code().as_str(),
            "invalid_input"
        );
        // Non-finite point.
        let nan = SketchInput {
            strokes: vec![stroke(
                "n",
                SketchHint::Platform,
                true,
                &[(f32::NAN, 0.0), (1.0, 1.0), (2.0, 0.0)],
            )],
        };
        assert_eq!(
            interpret_sketch(&doc, &nan, &SketchOptions::default())
                .unwrap_err()
                .code().as_str(),
            "invalid_input"
        );
        // Empty id.
        let empty_id = SketchInput {
            strokes: vec![rect_stroke("  ", SketchHint::Platform)],
        };
        assert_eq!(
            interpret_sketch(&doc, &empty_id, &SketchOptions::default())
                .unwrap_err()
                .code().as_str(),
            "invalid_input"
        );
        // Bad options.
        let bad = SketchOptions {
            platform_thickness: 0.0,
            ..Default::default()
        };
        assert_eq!(
            interpret_sketch(&doc, &empty_id, &bad).unwrap_err().code().as_str(),
            "invalid_options"
        );
        // Empty candidate proposes nothing.
        let empty =
            interpret_sketch(&doc, &SketchInput::default(), &SketchOptions::default()).unwrap();
        assert!(empty.elements.is_empty());
        assert_eq!(
            empty.change_set(&doc, "cs-empty", 1).unwrap_err().code().as_str(),
            "invalid_input"
        );
    }

    #[test]
    fn screen_strokes_convert_to_world_candidate_without_pixels() {
        let doc = SceneDocument::default();
        let vp = ViewportTransform::new(0.0, 0.0, 800.0, 600.0, 0.0, 0.0, 1.0).unwrap();
        // World rect (0,0)-(200,40) drawn through the viewport.
        let corners = [
            Vec2::new(0.0, 0.0),
            Vec2::new(200.0, 0.0),
            Vec2::new(200.0, 40.0),
            Vec2::new(0.0, 40.0),
        ];
        let screen: Vec<ScreenPoint> = corners
            .iter()
            .map(|w| vp.world_to_screen(*w).unwrap())
            .collect();
        let drawn =
            SketchStroke::from_screen("s1", SketchHint::Platform, true, &vp, &screen).unwrap();
        let candidate = interpret_sketch(
            &doc,
            &SketchInput {
                strokes: vec![drawn],
            },
            &SketchOptions::default(),
        )
        .unwrap();
        let el = candidate.element("s1").unwrap();
        assert_eq!(el.kind, SketchElementKind::Platform);
        assert!(!el.requires_review);
        assert_eq!(el.source_points, corners.to_vec());
        // Nothing screen-shaped leaks into the candidate wire form
        // beyond world points: client x for world 0 is 400.
        let wire = serde_json::to_string(&candidate).unwrap();
        assert!(wire.contains("\"x\":0.0"), "{wire}");
    }

    struct FakeProvider(Vec<SketchStroke>);
    impl SketchImageProvider for FakeProvider {
        fn interpret_image(&self, _image: &SketchImage) -> Result<Vec<SketchStroke>, SketchError> {
            Ok(self.0.clone())
        }
    }

    #[test]
    fn image_without_provider_is_typed_not_run() {
        let doc = SceneDocument::default();
        let image = SketchImage {
            width: 2,
            height: 1,
            rgba: vec![0u8; 8],
        };
        let err = interpret_sketch_image(
            &doc,
            &NoSketchImageProvider,
            &image,
            &SketchOptions::default(),
        )
        .expect_err("no provider wired");
        assert_eq!(err.code().as_str(), "image_provider_unavailable");
        // Malformed buffer is rejected before the provider runs.
        let bad = SketchImage {
            width: 2,
            height: 2,
            rgba: vec![0u8; 3],
        };
        let err = interpret_sketch_image(
            &doc,
            &NoSketchImageProvider,
            &bad,
            &SketchOptions::default(),
        )
        .expect_err("invalid image");
        assert_eq!(err.code().as_str(), "invalid_image");
    }

    #[test]
    fn provider_output_is_untrusted_hint_downgraded_and_reviewed() {
        let doc = SceneDocument::default();
        // The provider *claims* a hinted platform; the core must
        // downgrade it to inferred → flagged for review.
        let provider = FakeProvider(vec![rect_stroke("img1", SketchHint::Platform)]);
        let image = SketchImage {
            width: 1,
            height: 1,
            rgba: vec![255u8; 4],
        };
        let candidate =
            interpret_sketch_image(&doc, &provider, &image, &SketchOptions::default()).unwrap();
        let el = candidate.element("img1").unwrap();
        assert_eq!(el.kind, SketchElementKind::Platform);
        assert!(el.platform.is_some());
        assert!(
            el.requires_review,
            "provider intent never bypasses review: {el:?}"
        );
        assert_eq!(
            candidate.change_set(&doc, "cs-img", 1).unwrap_err().code().as_str(),
            "review_required"
        );
    }

    #[test]
    fn duplicate_platform_entity_id_in_doc_fails_typed() {
        let mut doc = SceneDocument::default();
        doc.entities.push(Entity {
            id: platform_entity_id("p1"),
            local_id: LocalId::new("seed"),
            name: "Preexisting".to_string(),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        });
        let input = SketchInput {
            strokes: vec![rect_stroke("p1", SketchHint::Platform)],
        };
        let candidate = interpret_sketch(&doc, &input, &SketchOptions::default()).unwrap();
        let err = candidate
            .change_set(&doc, "cs-dup", 1)
            .expect_err("id collision");
        assert_eq!(err.code().as_str(), "invalid_input");
    }
}
