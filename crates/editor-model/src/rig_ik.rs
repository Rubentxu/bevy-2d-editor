//! Two-bone IK and rig constraints (TASK-211, composable-studio C05).
//!
//! Inverse layer on top of the C04 rig
//! ([`Skeleton`](crate::rig::Skeleton) / [`Pose`](crate::rig::Pose) /
//! [`evaluate_fk`](crate::rig::evaluate_fk)): given a world-space
//! target for a two-bone chain, produce *rotation overrides* for the
//! chain's root and middle bones that [`evaluate_fk`] and the Bevy
//! preview seam (`editor-bevy::rig::apply_rig_pose`) apply unchanged.
//! This module never re-evaluates FK differently: every length,
//! frame and achieved position it reports comes from the single C04
//! [`evaluate_fk_with_root`](crate::rig::evaluate_fk_with_root]), so
//! headless and preview consumers stay on one definition. Equivalence
//! pure-vs-Bevy for an IK-produced pose is asserted by
//! `editor-bevy --test rig_ik`.
//!
//! ## Solver choice: analytic two-bone, no CCD/FABRIK
//!
//! The adopted proposal allowed CCD/FABRIK "if justified". No
//! concrete consumer in the roadmap needs chains longer than the
//! analytic case (C06 slots/skins anchor to bones; C12's Studio
//! manipulates end-effector goals on rig chains whose authored
//! length is two bones for limbs): CCD/FABRIK would add iteration,
//! convergence tolerance and pole drift for no covered consumer, so
//! they are **not implemented** — deliberately, and revisitably. The
//! analytic solution is exact (law of cosines), deterministic and
//! branch-stable under the bend-sign rule below.
//!
//! ## Chain, frames and exactness domain
//!
//! [`IkGoal`] names `root → middle → effector` (each bone the parent
//! of the next; anything else is [`IkError::InvalidChain`]). Joint
//! positions are the bones' pivot world positions under FK;
//! segment lengths `L1`/`L2` are the pivot-to-pivot and
//! pivot-to-effector distances under the *base* pose (so rest-pose
//! scale on the chain is honored). The effector point is
//! `effector_local` in the effector bone's local space (default the
//! origin); the effector bone's own rotation is taken from the base
//! pose, never solved.
//!
//! The solve runs in world space and converts world angle deltas
//! back to local rotation deltas via the sign of the ancestor
//! determinant (mirrored ancestors flip the apparent sense). It is
//! **exact under similarity ancestor transforms** (rotation /
//! translation / uniform scale — the normal rig case). Under
//! anisotropic ancestor scale no pure local rotations reproduce a
//! rigid world solution; the solver still returns the world-space
//! answer and reports the *actual* FK-achieved position and error,
//! so the inexactness is surfaced, never hidden.
//!
//! ## Reachability, bend and limits (fail loud, never invent)
//!
//! - Beyond `L1 + L2` (or inside the dead zone `< |L1 − L2|`), the
//!   goal is clamped to the nearest reachable point on the
//!   root→target line and the result status is
//!   [`IkStatus::UnreachableTooFar`] / [`IkStatus::UnreachableTooNear`]
//!   with the achieved point and error — no silent angle invention.
//! - Bend side is explicit: [`BendDirection::Positive`] puts the
//!   middle joint counter-clockwise of root→target,
//!   [`BendDirection::Negative`] clockwise, and
//!   [`BendDirection::Pole`] picks the side of a world pole point
//!   (collinear pole falls back to Positive, documented here).
//! - [`JointLimit`] bounds a bone's solved rotation *relative to its
//!   rest rotation* (the binding-pose convention rigs author
//!   against). A clamped joint sticks at its limit — sweeping a
//!   target across the limit moves the angle continuously onto the
//!   limit, never flipping sign (asserted in tests). Limit clamping
//!   is reported via [`IkStatus::Limited`]/`clamped_bones`, and the
//!   middle joint re-aims at the clamped target after a root clamp.
//! - Degenerate targets exactly at the root joint are solved with
//!   the base upper-arm direction (folded pose when `L1 == L2`).
//!   Zero-length segments are rejected ([`IkError::DegenerateChain`]).
//!
//! ## Constraints and the evaluation pipeline
//!
//! [`solve_rig`] is the one pipeline, in this fixed order:
//!
//! 1. **Base pose** (caller-supplied, or rest).
//! 2. **IK goals in declared order** — each goal sees the pose
//!     produced by the previous goals (frames re-read via FK).
//! 3. **Constraints in declared order** — each reads FK of the pose
//!     so far and merges its overrides field-wise:
//!     - [`Constraint::Transform`] copies selected local TRS channels
//!       (translation / rotation / scale) from a source bone's
//!       effective local transform to a target bone's, blended by
//!       weight (rotation along the shortest arc). This is a
//!       *local-space* copy — parent spaces are the bones' own —
//!       documented here so C12 authors against it knowingly.
//!     - [`Constraint::Path`] pulls a bone's joint (pivot world
//!       position) toward the point at a given arc distance along a
//!       C03 path (flattened internally, parametrized by
//!       [`Path2D::point_at_distance`](crate::geometry::Path2D::point_at_distance)),
//!       blended by weight, and writes back the equivalent local
//!       translation through the parent world affine.
//! 4. **Final FK validation** — merged transforms (e.g. a blended
//!     scale crossing zero) fail loudly instead of evaluating.
//!
//! Constraint bones must exist; weights must be finite in `[0, 1]`;
//! transform-constraint dependencies (target copies source) must be
//! acyclic — a cycle (including self-copy) is
//! [`IkError::ConstraintCycle`], never an unbounded evaluation.
//! Path constraints read no bone, so they cannot close a cycle.
//!
//! ## Determinism and surface parity
//!
//! Same inputs → identical overrides (pure `f32` math, BTree-ordered
//! pose maps; asserted by double-execution tests). All types are
//! serde-serializable. Surface parity statement: the pure model API
//! above **is** the surface of this slice — GUI/SDK/DSL/CLI/MCP/
//! WebMCP/Code Mode ops are **NOT_RUN** (declared, not passed): the
//! human Studio that manipulates IK goals is C12/TASK-218, and until
//! it consumes this model there is no surface to expose parity
//! through (mirrors the C01/C03/C04 stance). The Bevy preview path
//! is covered by the focal equivalence test named above.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

use crate::composition::RigPoint;
use crate::document::Vec2;
use crate::geometry::{Affine2D, GeometryError, Path2D};
use crate::ids::StableId;
use crate::rig::{
    BoneOverride, Pose, RigError, Skeleton, evaluate_fk_with_root,
};

/// Default reachability tolerance (rig units) for [`IkStatus::Reached`]
/// when a caller does not declare one.
pub const DEFAULT_IK_TOLERANCE: f32 = 1e-3;

/// Errors from IK solving and constraint validation/evaluation.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum IkError {
    /// The skeleton/pose failed C04 validation.
    #[error("rig error: {0}")]
    Rig(#[from] RigError),
    /// A geometry operation failed (path flattening, singular
    /// ancestor affine).
    #[error("geometry error: {0}")]
    Geometry(#[from] GeometryError),
    /// A goal or constraint names a bone the skeleton does not carry.
    #[error("unknown bone: {0}")]
    UnknownBone(StableId),
    /// The goal bones are not a parent→child→grandchild chain.
    #[error("invalid IK chain: {0}")]
    InvalidChain(String),
    /// A chain segment has zero (or non-finite) length.
    #[error("degenerate IK chain: {0}")]
    DegenerateChain(String),
    /// The target point is non-finite.
    #[error("invalid IK target")]
    InvalidTarget,
    /// Tolerance must be finite and positive.
    #[error("invalid IK tolerance: {0}")]
    InvalidTolerance(f32),
    /// A joint limit is non-finite or its min exceeds its max.
    #[error("invalid joint limit for bone {bone}: {detail}")]
    InvalidLimit {
        /// Bone carrying the limit.
        bone: StableId,
        /// Human-readable detail.
        detail: String,
    },
    /// Constraint weight outside `[0, 1]` or non-finite.
    #[error("invalid constraint weight: {0}")]
    InvalidWeight(f32),
    /// A malformed constraint (no channels selected, negative path
    /// distance, empty path, …).
    #[error("invalid constraint: {0}")]
    InvalidConstraint(String),
    /// Transform constraints depend on each other cyclically. The
    /// vector is the offending dependency chain in walk order.
    #[error("constraint dependency cycle: {}", cycle_names(.0))]
    ConstraintCycle(Vec<StableId>),
}

fn cycle_names(chain: &[StableId]) -> String {
    chain
        .iter()
        .map(|id| id.as_str())
        .collect::<Vec<_>>()
        .join(" -> ")
}

/// A bone's allowed rotation range, **relative to its rest
/// rotation** (radians, counter-clockwise in y-up rig space). Either
/// bound may be absent (unbounded on that side). Applied to the
/// *solved* local rotation by IK; a bone whose solved rotation
/// crosses a bound sticks at the bound (continuity contract in the
/// module docs).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct JointLimit {
    /// Minimum solved rotation minus rest rotation (radians).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_rel_rad: Option<f32>,
    /// Maximum solved rotation minus rest rotation (radians).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_rel_rad: Option<f32>,
}

impl JointLimit {
    /// A symmetric limit `±max_abs_rad` about the rest rotation.
    pub fn symmetric(max_abs_rad: f32) -> Self {
        Self {
            min_rel_rad: Some(-max_abs_rad),
            max_rel_rad: Some(max_abs_rad),
        }
    }

    fn validate(&self, bone: &StableId) -> Result<(), IkError> {
        let bad = |detail: &str| IkError::InvalidLimit {
            bone: bone.clone(),
            detail: detail.to_string(),
        };
        if let Some(m) = self.min_rel_rad {
            if !m.is_finite() {
                return Err(bad("min_rel_rad must be finite"));
            }
        }
        if let Some(m) = self.max_rel_rad {
            if !m.is_finite() {
                return Err(bad("max_rel_rad must be finite"));
            }
        }
        if let (Some(lo), Some(hi)) = (self.min_rel_rad, self.max_rel_rad) {
            if lo > hi {
                return Err(bad("min_rel_rad exceeds max_rel_rad"));
            }
        }
        Ok(())
    }

    fn clamp_rel(&self, rel: f32) -> f32 {
        let mut v = rel;
        if let Some(lo) = self.min_rel_rad {
            v = v.max(lo);
        }
        if let Some(hi) = self.max_rel_rad {
            v = v.min(hi);
        }
        v
    }
}

/// Which side of the root→target line the middle joint bends to.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BendDirection {
    /// Middle joint counter-clockwise of root→target (y-up).
    Positive,
    /// Middle joint clockwise of root→target (y-up).
    Negative,
    /// Side chosen by a world-space pole point: the middle joint
    /// bends toward the pole's side. A pole collinear with
    /// root→target falls back to [`BendDirection::Positive`].
    Pole(RigPoint),
}

/// One analytic two-bone IK goal in world (rig) space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IkGoal {
    /// Chain root bone (its rotation is solved).
    pub root: StableId,
    /// Middle bone (child of `root`; its rotation is solved).
    pub middle: StableId,
    /// Effector bone (child of `middle`; not itself rotated).
    pub effector: StableId,
    /// Effector point in the effector bone's local space
    /// (rig units, y-up). Default `(0, 0)` — the bone origin.
    #[serde(default = "default_effector_local")]
    pub effector_local: RigPoint,
    /// Desired effector position in world (rig) space.
    pub target: RigPoint,
    /// Bend side of the middle joint.
    #[serde(default)]
    pub bend: BendDirection,
    /// Optional limit on the root bone's solved rotation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_limit: Option<JointLimit>,
    /// Optional limit on the middle bone's solved rotation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub middle_limit: Option<JointLimit>,
}

fn default_effector_local() -> RigPoint {
    RigPoint::new(0.0, 0.0)
}

impl Default for BendDirection {
    fn default() -> Self {
        BendDirection::Positive
    }
}

impl IkGoal {
    /// A goal with the effector at the effector bone's origin and
    /// positive bend.
    pub fn new(
        root: StableId,
        middle: StableId,
        effector: StableId,
        target: RigPoint,
    ) -> Self {
        Self {
            root,
            middle,
            effector,
            effector_local: RigPoint::new(0.0, 0.0),
            target,
            bend: BendDirection::Positive,
            root_limit: None,
            middle_limit: None,
        }
    }
}

/// Outcome classification of one IK solve. Reachability is judged
/// against the caller-declared tolerance; `Limited` (a joint limit
/// clamped the pose and the target was missed beyond tolerance)
/// outranks the reachability classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IkStatus {
    /// Effector reached the target within tolerance.
    Reached,
    /// Target beyond `L1 + L2`; pose stretched toward it.
    UnreachableTooFar,
    /// Target inside the dead zone `< |L1 − L2|`; pose folded to the
    /// nearest reachable distance.
    UnreachableTooNear,
    /// A joint limit clamped the pose; target missed beyond tolerance.
    Limited,
}

/// The result of one [`solve_two_bone_ik_with_root`] call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IkResult {
    /// Full pose (base pose with root/middle rotation overrides
    /// merged) ready for [`evaluate_fk`](crate::rig::evaluate_fk) or
    /// Bevy `apply_rig_pose` unchanged.
    pub pose: Pose,
    /// Outcome class.
    pub status: IkStatus,
    /// Requested world target.
    pub target: RigPoint,
    /// Nearest reachable world point the pose aimed at (target
    /// clamped to `[|L1−L2|, L1+L2]` along root→target).
    pub clamped_target: RigPoint,
    /// Effector world position under the returned pose (real FK,
    /// never the analytic ideal).
    pub achieved: RigPoint,
    /// `|achieved − target|` in rig units.
    pub error: f32,
    /// Bones whose solved rotation was clamped by a joint limit,
    /// in chain order (root before middle).
    pub clamped_bones: Vec<StableId>,
}

/// Which local TRS channels a [`Constraint::Transform`] copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransformChannels {
    /// Copy translation.
    pub translation: bool,
    /// Copy rotation.
    pub rotation: bool,
    /// Copy scale.
    pub scale: bool,
}

impl TransformChannels {
    /// All three channels.
    pub fn all() -> Self {
        Self {
            translation: true,
            rotation: true,
            scale: true,
        }
    }

    /// Rotation only.
    pub fn rotation_only() -> Self {
        Self {
            translation: false,
            rotation: true,
            scale: false,
        }
    }

    fn any(&self) -> bool {
        self.translation || self.rotation || self.scale
    }
}

/// One constraint, applied in declared order after IK (see the
/// module pipeline). Weights are finite and within `[0, 1]`;
/// `0` is a no-op blend, `1` a full copy/pull.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Constraint {
    /// Copy selected local TRS channels from `source`'s effective
    /// local transform to `target`, blended by `weight`.
    Transform {
        /// Bone read (its effective local transform).
        source: StableId,
        /// Bone written.
        target: StableId,
        /// Channels copied.
        channels: TransformChannels,
        /// Blend weight in `[0, 1]`.
        weight: f32,
    },
    /// Pull `bone`'s joint (pivot world position) toward the point
    /// at arc distance `distance` along `path` (world/rig space,
    /// flattened at `flatten_tolerance`), blended by `weight`.
    Path {
        /// Bone whose joint is pulled (its local translation is
        /// rewritten through the parent world affine).
        bone: StableId,
        /// Path in world (rig) space.
        path: Path2D,
        /// Arc distance from the path start (rig units; clamped to
        /// `[0, path_length]` by the geometry query).
        distance: f32,
        /// Blend weight in `[0, 1]`.
        weight: f32,
        /// Flattening tolerance for curve paths (rig units).
        flatten_tolerance: f32,
    },
}

impl Constraint {
    /// A transform-copy constraint.
    pub fn transform(
        source: StableId,
        target: StableId,
        channels: TransformChannels,
        weight: f32,
    ) -> Self {
        Constraint::Transform {
            source,
            target,
            channels,
            weight,
        }
    }

    /// A path-pull constraint.
    pub fn path(
        bone: StableId,
        path: Path2D,
        distance: f32,
        weight: f32,
        flatten_tolerance: f32,
    ) -> Self {
        Constraint::Path {
            bone,
            path,
            distance,
            weight,
            flatten_tolerance,
        }
    }
}

/// The result of [`solve_rig`]: final pose, per-goal IK reports and
/// the final FK world affines.
#[derive(Debug, Clone, PartialEq)]
pub struct RigSolution {
    /// Pose after IK goals and constraints, in pipeline order.
    pub pose: Pose,
    /// One report per IK goal, in declared order.
    pub ik: Vec<IkResult>,
    /// Final FK (bone-local → world) under [`RigSolution::pose`].
    pub world: BTreeMap<StableId, Affine2D>,
}

// ─────────────────────────────────────────────────────────────────────────
// Small vector/angle helpers (RigPoint/Vec2 are plain pairs by design)
// ─────────────────────────────────────────────────────────────────────────

fn sub(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x - b.x, a.y - b.y)
}
fn add(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x + b.x, a.y + b.y)
}
fn mul(a: Vec2, s: f32) -> Vec2 {
    Vec2::new(a.x * s, a.y * s)
}
fn len(a: Vec2) -> f32 {
    (a.x * a.x + a.y * a.y).sqrt()
}
fn cross(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}
fn dir_of(v: Vec2) -> Vec2 {
    let l = len(v);
    if l > 0.0 {
        mul(v, 1.0 / l)
    } else {
        Vec2::new(1.0, 0.0)
    }
}
fn unit_at(angle: f32) -> Vec2 {
    let (s, c) = crate::det_math::sin_cos(angle);
    Vec2::new(c, s)
}

/// Wrap an angle to `[-π, π)`.
fn wrap_angle(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (a + PI).rem_euclid(TAU) - PI
}

fn rig_to_vec2(p: RigPoint) -> Vec2 {
    Vec2::new(p.x, p.y)
}
fn vec2_to_rig(p: Vec2) -> RigPoint {
    RigPoint::new(p.x, p.y)
}

/// Merge `ov` field-wise into the pose entry for `bone` (absent
/// fields of `ov` keep the entry's existing override).
fn merge_override(pose: &mut Pose, bone: StableId, ov: BoneOverride) {
    let entry = pose.overrides.entry(bone).or_default();
    if ov.translation.is_some() {
        entry.translation = ov.translation;
    }
    if ov.rotation_rad.is_some() {
        entry.rotation_rad = ov.rotation_rad;
    }
    if ov.scale.is_some() {
        entry.scale = ov.scale;
    }
    if ov.pivot.is_some() {
        entry.pivot = ov.pivot;
    }
}

fn parent_world(
    skeleton: &Skeleton,
    bone: &StableId,
    world: &BTreeMap<StableId, Affine2D>,
    root: &Affine2D,
) -> Affine2D {
    match skeleton.bone(bone).and_then(|b| b.parent.clone()) {
        Some(parent) => world[&parent],
        None => *root,
    }
}

fn check_weight(weight: f32) -> Result<(), IkError> {
    if !weight.is_finite() || !(0.0..=1.0).contains(&weight) {
        return Err(IkError::InvalidWeight(weight));
    }
    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────
// Two-bone analytic IK
// ─────────────────────────────────────────────────────────────────────────

/// Solve one two-bone goal under the identity rig root. See
/// [`solve_two_bone_ik_with_root`].
pub fn solve_two_bone_ik(
    skeleton: &Skeleton,
    base_pose: Option<&Pose>,
    goal: &IkGoal,
    tolerance: f32,
) -> Result<IkResult, IkError> {
    solve_two_bone_ik_with_root(
        skeleton,
        base_pose,
        &Affine2D::identity(),
        goal,
        tolerance,
    )
}

/// Solve one analytic two-bone IK goal over `base_pose`: frames and
/// segment lengths come from FK of the base pose under `root`, the
/// returned pose is the base pose with root/middle rotation
/// overrides merged in. `tolerance` (rig units, finite and positive)
/// judges [`IkStatus::Reached`]. See the module docs for bend,
/// reachability, limit and exactness semantics.
pub fn solve_two_bone_ik_with_root(
    skeleton: &Skeleton,
    base_pose: Option<&Pose>,
    root: &Affine2D,
    goal: &IkGoal,
    tolerance: f32,
) -> Result<IkResult, IkError> {
    if !tolerance.is_finite() || tolerance <= 0.0 {
        return Err(IkError::InvalidTolerance(tolerance));
    }
    if !goal.target.x.is_finite() || !goal.target.y.is_finite() {
        return Err(IkError::InvalidTarget);
    }
    if let Some(limit) = &goal.root_limit {
        limit.validate(&goal.root)?;
    }
    if let Some(limit) = &goal.middle_limit {
        limit.validate(&goal.middle)?;
    }
    // Chain shape: root → middle → effector by parentage.
    skeleton
        .bone(&goal.root)
        .ok_or_else(|| IkError::UnknownBone(goal.root.clone()))?;
    let middle_bone = skeleton
        .bone(&goal.middle)
        .ok_or_else(|| IkError::UnknownBone(goal.middle.clone()))?;
    let effector_bone = skeleton
        .bone(&goal.effector)
        .ok_or_else(|| IkError::UnknownBone(goal.effector.clone()))?;
    if middle_bone.parent.as_ref() != Some(&goal.root) {
        return Err(IkError::InvalidChain(format!(
            "middle bone {} is not a child of root bone {}",
            goal.middle, goal.root
        )));
    }
    if effector_bone.parent.as_ref() != Some(&goal.middle) {
        return Err(IkError::InvalidChain(format!(
            "effector bone {} is not a child of middle bone {}",
            goal.effector, goal.middle
        )));
    }
    let world = evaluate_fk_with_root(skeleton, base_pose, root)?;
    let root_local = skeleton.effective_local(&goal.root, base_pose)?;
    let middle_local = skeleton.effective_local(&goal.middle, base_pose)?;
    let p0 = world[&goal.root].apply(rig_to_vec2(root_local.pivot));
    let p1 = world[&goal.middle].apply(rig_to_vec2(middle_local.pivot));
    let p_eff = world[&goal.effector].apply(rig_to_vec2(goal.effector_local));
    let l1 = len(sub(p1, p0));
    let l2 = len(sub(p_eff, p1));
    if !l1.is_finite() || l1 <= 0.0 {
        return Err(IkError::DegenerateChain(format!(
            "root→middle segment of {} has zero length under the base pose",
            goal.root
        )));
    }
    if !l2.is_finite() || l2 <= 0.0 {
        return Err(IkError::DegenerateChain(format!(
            "middle→effector segment of {} has zero length under the base pose",
            goal.effector
        )));
    }

    // Ancestor mirror sense: a local CCW delta appears in world as
    // sign(det) · delta under similarity transforms.
    let ancestor = parent_world(skeleton, &goal.root, &world, root);
    let det = ancestor.determinant();
    if !det.is_finite() || det == 0.0 {
        return Err(IkError::Geometry(GeometryError::Degenerate(
            "singular ancestor affine above the IK root".to_string(),
        )));
    }
    let sense: f32 = if det > 0.0 { 1.0 } else { -1.0 };

    let target = rig_to_vec2(goal.target);
    let to_target = sub(target, p0);
    let d_raw = len(to_target);
    let bend_sign: f32 = match goal.bend {
        BendDirection::Positive => 1.0,
        BendDirection::Negative => -1.0,
        BendDirection::Pole(pole) => {
            if cross(to_target, sub(rig_to_vec2(pole), p0)) < 0.0 {
                -1.0
            } else {
                1.0
            }
        }
    };

    let max_reach = l1 + l2;
    let min_reach = (l1 - l2).abs();
    let too_far = d_raw > max_reach;
    let too_near = d_raw < min_reach;
    let d = d_raw.clamp(min_reach, max_reach);
    let u = if d_raw > 1e-6 {
        mul(to_target, 1.0 / d_raw)
    } else {
        dir_of(sub(p1, p0))
    };
    let clamped_target = add(p0, mul(u, d));

    // Elbow by the law of cosines; the D≈0 (folded) case puts the
    // elbow perpendicular at distance L1 from the root.
    let (a_along, h) = if d < 1e-6 {
        (0.0, l1)
    } else {
        let a = (l1 * l1 - l2 * l2 + d * d) / (2.0 * d);
        (a, (l1 * l1 - a * a).max(0.0).sqrt())
    };
    let perp = Vec2::new(-u.y, u.x);
    let elbow = add(add(p0, mul(u, a_along)), mul(perp, bend_sign * h));

    let phi1_base = crate::det_math::atan2(sub(p1, p0).y, sub(p1, p0).x);
    let phi2_base = crate::det_math::atan2(sub(p_eff, p1).y, sub(p_eff, p1).x);
    let phi1_des = crate::det_math::atan2(sub(elbow, p0).y, sub(elbow, p0).x);

    let rest_root_rot = skeleton.bone(&goal.root).unwrap().rest.rotation_rad;
    let rest_middle_rot = skeleton.bone(&goal.middle).unwrap().rest.rotation_rad;
    let mut clamped_bones: Vec<StableId> = Vec::new();

    // Root joint: world delta → local delta → limit clamp.
    let delta1_local = sense * wrap_angle(phi1_des - phi1_base);
    let root_abs_des = root_local.rotation_rad + delta1_local;
    let root_abs = match &goal.root_limit {
        Some(limit) => {
            let rel = limit.clamp_rel(root_abs_des - rest_root_rot);
            let abs = rest_root_rot + rel;
            if abs != root_abs_des {
                clamped_bones.push(goal.root.clone());
            }
            abs
        }
        None => root_abs_des,
    };
    let delta1_final = root_abs - root_local.rotation_rad;
    let phi1_new = phi1_base + sense * delta1_final;
    let p1_new = add(p0, mul(unit_at(phi1_new), l1));

    // Middle joint re-aims at the clamped target from where the
    // (possibly clamped) root actually puts the middle joint.
    let to_clamped = sub(clamped_target, p1_new);
    let phi2_des = if len(to_clamped) > 1e-6 {
        crate::det_math::atan2(to_clamped.y, to_clamped.x)
    } else {
        phi2_base + sense * delta1_final
    };
    let bend_base_rel = wrap_angle(phi2_base - phi1_base);
    let bend_des_rel = wrap_angle(phi2_des - phi1_new);
    let delta2_local = sense * wrap_angle(bend_des_rel - bend_base_rel);
    let middle_abs_des = middle_local.rotation_rad + delta2_local;
    let middle_abs = match &goal.middle_limit {
        Some(limit) => {
            let rel = limit.clamp_rel(middle_abs_des - rest_middle_rot);
            let abs = rest_middle_rot + rel;
            if abs != middle_abs_des {
                clamped_bones.push(goal.middle.clone());
            }
            abs
        }
        None => middle_abs_des,
    };

    let mut pose = match base_pose {
        Some(p) => p.clone(),
        None => Pose::new("ik"),
    };
    merge_override(&mut pose, goal.root.clone(), BoneOverride::rotation(root_abs));
    merge_override(
        &mut pose,
        goal.middle.clone(),
        BoneOverride::rotation(middle_abs),
    );

    // Achieved position always from real FK of the returned pose.
    let solved_world = evaluate_fk_with_root(skeleton, Some(&pose), root)?;
    let achieved_v = solved_world[&goal.effector].apply(rig_to_vec2(goal.effector_local));
    let error = len(sub(achieved_v, target));
    let status = if !clamped_bones.is_empty() && error > tolerance {
        IkStatus::Limited
    } else if too_far && error > tolerance {
        IkStatus::UnreachableTooFar
    } else if too_near && error > tolerance {
        IkStatus::UnreachableTooNear
    } else {
        IkStatus::Reached
    };

    Ok(IkResult {
        pose,
        status,
        target: goal.target,
        clamped_target: vec2_to_rig(clamped_target),
        achieved: vec2_to_rig(achieved_v),
        error,
        clamped_bones,
    })
}

// ─────────────────────────────────────────────────────────────────────────
// Constraints
// ─────────────────────────────────────────────────────────────────────────

fn require_bone(skeleton: &Skeleton, id: &StableId) -> Result<(), IkError> {
    if skeleton.bone(id).is_none() {
        return Err(IkError::UnknownBone(id.clone()));
    }
    Ok(())
}

/// Validate a constraint set before any evaluation: known bones,
/// weights in range, channel/path sanity, and acyclic transform
/// dependencies (target → source edges). A self-copy is a cycle of
/// length one.
pub fn validate_constraints(
    skeleton: &Skeleton,
    constraints: &[Constraint],
) -> Result<(), IkError> {
    let mut edges: BTreeMap<StableId, Vec<StableId>> = BTreeMap::new();
    for c in constraints {
        match c {
            Constraint::Transform {
                source,
                target,
                channels,
                weight,
            } => {
                require_bone(skeleton, source)?;
                require_bone(skeleton, target)?;
                check_weight(*weight)?;
                if !channels.any() {
                    return Err(IkError::InvalidConstraint(
                        "transform constraint selects no channels".to_string(),
                    ));
                }
                edges.entry(target.clone()).or_default().push(source.clone());
            }
            Constraint::Path {
                bone,
                distance,
                weight,
                flatten_tolerance,
                ..
            } => {
                require_bone(skeleton, bone)?;
                check_weight(*weight)?;
                if !distance.is_finite() || *distance < 0.0 {
                    return Err(IkError::InvalidConstraint(format!(
                        "path distance must be finite and non-negative, got {distance}"
                    )));
                }
                if !flatten_tolerance.is_finite() || *flatten_tolerance <= 0.0 {
                    return Err(IkError::InvalidTolerance(*flatten_tolerance));
                }
            }
        }
    }
    // Dependency cycle check (DFS with an explicit stack; rigs are
    // small). Edge direction: target depends on source.
    let mut state: BTreeMap<StableId, u8> = BTreeMap::new(); // 1=in stack, 2=done
    let mut stack: Vec<StableId> = Vec::new();
    fn visit(
        node: &StableId,
        edges: &BTreeMap<StableId, Vec<StableId>>,
        state: &mut BTreeMap<StableId, u8>,
        stack: &mut Vec<StableId>,
    ) -> Result<(), IkError> {
        match state.get(node).copied().unwrap_or(0) {
            2 => return Ok(()),
            1 => {
                let mut chain: Vec<StableId> = stack.clone();
                chain.push(node.clone());
                return Err(IkError::ConstraintCycle(chain));
            }
            _ => {}
        }
        state.insert(node.clone(), 1);
        stack.push(node.clone());
        if let Some(deps) = edges.get(node) {
            for dep in deps.clone() {
                visit(&dep, edges, state, stack)?;
            }
        }
        stack.pop();
        state.insert(node.clone(), 2);
        Ok(())
    }
    for node in edges.keys().cloned().collect::<Vec<_>>() {
        visit(&node, &edges, &mut state, &mut stack)?;
    }
    Ok(())
}

fn lerp(a: f32, b: f32, w: f32) -> f32 {
    a + (b - a) * w
}

/// Apply constraints in declared order over `base_pose` (FK → read
/// current pose → merge overrides, per constraint). The merged pose
/// is FK-validated before returning. See the module pipeline docs.
pub fn apply_constraints(
    skeleton: &Skeleton,
    base_pose: Option<&Pose>,
    root: &Affine2D,
    constraints: &[Constraint],
) -> Result<Pose, IkError> {
    validate_constraints(skeleton, constraints)?;
    let mut pose = match base_pose {
        Some(p) => p.clone(),
        None => Pose::new("constraints"),
    };
    for c in constraints {
        match c {
            Constraint::Transform {
                source,
                target,
                channels,
                weight,
            } => {
                let src = skeleton.effective_local(source, Some(&pose))?;
                let tgt = skeleton.effective_local(target, Some(&pose))?;
                let mut ov = BoneOverride::default();
                if channels.translation {
                    ov.translation = Some(RigPoint::new(
                        lerp(tgt.translation.x, src.translation.x, *weight),
                        lerp(tgt.translation.y, src.translation.y, *weight),
                    ));
                }
                if channels.rotation {
                    let delta = wrap_angle(src.rotation_rad - tgt.rotation_rad);
                    ov.rotation_rad = Some(tgt.rotation_rad + delta * *weight);
                }
                if channels.scale {
                    ov.scale = Some(Vec2::new(
                        lerp(tgt.scale.x, src.scale.x, *weight),
                        lerp(tgt.scale.y, src.scale.y, *weight),
                    ));
                }
                merge_override(&mut pose, target.clone(), ov);
            }
            Constraint::Path {
                bone,
                path,
                distance,
                weight,
                flatten_tolerance,
            } => {
                let world = evaluate_fk_with_root(skeleton, Some(&pose), root)?;
                let local = skeleton.effective_local(bone, Some(&pose))?;
                let current = world[bone].apply(rig_to_vec2(local.pivot));
                let (on_path, _) = path
                    .point_at_distance(*flatten_tolerance, *distance)?
                    .ok_or_else(|| {
                        IkError::InvalidConstraint("path has no points".to_string())
                    })?;
                let blended = add(current, mul(sub(on_path, current), *weight));
                let parent = parent_world(skeleton, bone, &world, root);
                let local_t = parent.inverse()?.apply(blended);
                merge_override(
                    &mut pose,
                    bone.clone(),
                    BoneOverride::translation(vec2_to_rig(local_t)),
                );
            }
        }
    }
    // Final validation: catches e.g. a blended scale crossing zero.
    evaluate_fk_with_root(skeleton, Some(&pose), root)?;
    Ok(pose)
}

/// The full C05 pipeline: base pose → IK goals in declared order →
/// constraints in declared order → final FK. See module docs.
pub fn solve_rig(
    skeleton: &Skeleton,
    base_pose: Option<&Pose>,
    root: &Affine2D,
    goals: &[IkGoal],
    constraints: &[Constraint],
    tolerance: f32,
) -> Result<RigSolution, IkError> {
    validate_constraints(skeleton, constraints)?;
    let mut pose = match base_pose {
        Some(p) => p.clone(),
        None => Pose::new("rig"),
    };
    let mut ik: Vec<IkResult> = Vec::with_capacity(goals.len());
    for goal in goals {
        let result = solve_two_bone_ik_with_root(
            skeleton,
            Some(&pose),
            root,
            goal,
            tolerance,
        )?;
        pose = result.pose.clone();
        ik.push(result);
    }
    let pose = apply_constraints(skeleton, Some(&pose), root, constraints)?;
    let world = evaluate_fk_with_root(skeleton, Some(&pose), root)?;
    Ok(RigSolution { pose, ik, world })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Path2D;
    use crate::rig::{Bone, BoneLocalTransform, evaluate_fk};
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

    /// Declared assertion tolerance for positions (rig units).
    const POS_TOL: f32 = 1e-3;
    /// Declared assertion tolerance for angles (radians).
    const ANG_TOL: f32 = 1e-4;

    fn sid(s: &str) -> StableId {
        StableId::new(s)
    }
    fn trs(x: f32, y: f32, rot: f32) -> BoneLocalTransform {
        BoneLocalTransform {
            translation: RigPoint::new(x, y),
            rotation_rad: rot,
            scale: Vec2::new(1.0, 1.0),
            pivot: RigPoint::new(0.0, 0.0),
        }
    }
    /// root(0,0) → upper(l1,0) → fore(l2,0), all unrotated at rest.
    fn chain(l1: f32, l2: f32) -> Skeleton {
        let mut sk = Skeleton::new("arm");
        sk.add_bone(Bone::root(sid("root"), "Root", trs(0.0, 0.0, 0.0)))
            .unwrap();
        sk.add_bone(Bone::new(
            sid("upper"),
            "Upper",
            Some(sid("root")),
            trs(l1, 0.0, 0.0),
        ))
        .unwrap();
        sk.add_bone(Bone::new(
            sid("fore"),
            "Fore",
            Some(sid("upper")),
            trs(l2, 0.0, 0.0),
        ))
        .unwrap();
        sk
    }
    fn goal(target: RigPoint) -> IkGoal {
        IkGoal::new(sid("root"), sid("upper"), sid("fore"), target)
    }
    fn approx(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() <= tol
    }
    fn fore_origin(sk: &Skeleton, pose: &Pose) -> Vec2 {
        evaluate_fk(sk, Some(pose)).unwrap()[&sid("fore")].apply(Vec2::new(0.0, 0.0))
    }

    #[test]
    fn reachable_345_known_angles_and_position() {
        // L1=3, L2=4, target at distance 5: the triangle is right at
        // the elbow (3²+4²=5²): root angle = atan2(2.4, 1.8),
        // middle relative angle = −90°.
        let sk = chain(3.0, 4.0);
        let g = goal(RigPoint::new(5.0, 0.0));
        let r = solve_two_bone_ik(&sk, None, &g, POS_TOL).unwrap();
        assert_eq!(r.status, IkStatus::Reached, "got {:?}", r.status);
        let root_rot = r.pose.overrides[&sid("root")].rotation_rad.unwrap();
        let mid_rot = r.pose.overrides[&sid("upper")].rotation_rad.unwrap();
        let expected_root = crate::det_math::atan2(2.4, 1.8);
        assert!(approx(root_rot, expected_root, ANG_TOL), "root rot {root_rot} vs {expected_root}");
        assert!(approx(mid_rot, -FRAC_PI_2, ANG_TOL), "mid rot {mid_rot} vs -90°");
        assert!(approx(r.achieved.x, 5.0, POS_TOL) && approx(r.achieved.y, 0.0, POS_TOL), "achieved {:?}", r.achieved);
        assert!(r.error <= POS_TOL, "error {}", r.error);
        let fore = fore_origin(&sk, &r.pose);
        assert!(approx(fore.x, 5.0, POS_TOL) && approx(fore.y, 0.0, POS_TOL), "FK fore {fore:?}");
        assert!(r.clamped_bones.is_empty());
    }

    #[test]
    fn unreachable_too_far_is_diagnosed_and_stretched() {
        let sk = chain(3.0, 4.0);
        let g = goal(RigPoint::new(100.0, 0.0));
        let r = solve_two_bone_ik(&sk, None, &g, POS_TOL).unwrap();
        assert_eq!(r.status, IkStatus::UnreachableTooFar);
        assert!(approx(r.clamped_target.x, 7.0, POS_TOL) && approx(r.clamped_target.y, 0.0, POS_TOL), "clamped {:?}", r.clamped_target);
        assert!(approx(r.achieved.x, 7.0, POS_TOL) && approx(r.achieved.y, 0.0, POS_TOL), "achieved {:?}", r.achieved);
        assert!(approx(r.error, 93.0, POS_TOL), "error {}", r.error);
        // Straight pose: both rotations stay at rest value 0.
        assert!(approx(r.pose.overrides[&sid("root")].rotation_rad.unwrap(), 0.0, ANG_TOL));
        assert!(approx(r.pose.overrides[&sid("upper")].rotation_rad.unwrap(), 0.0, ANG_TOL));
    }

    #[test]
    fn unreachable_too_near_is_diagnosed_and_folded() {
        let sk = chain(3.0, 4.0);
        // |L1−L2| = 1 > 0.5: inside the dead zone.
        let g = goal(RigPoint::new(0.5, 0.0));
        let r = solve_two_bone_ik(&sk, None, &g, POS_TOL).unwrap();
        assert_eq!(r.status, IkStatus::UnreachableTooNear);
        assert!(approx(r.clamped_target.x, 1.0, POS_TOL) && approx(r.clamped_target.y, 0.0, POS_TOL), "clamped {:?}", r.clamped_target);
        assert!(approx(r.achieved.x, 1.0, POS_TOL) && approx(r.achieved.y, 0.0, POS_TOL), "achieved {:?}", r.achieved);
        assert!(approx(r.error, 0.5, POS_TOL), "error {}", r.error);
    }

    #[test]
    fn bend_signs_and_pole_pick_opposite_elbows() {
        let sk = chain(3.0, 4.0);
        let mut g_pos = goal(RigPoint::new(5.0, 0.0));
        let r_pos = solve_two_bone_ik(&sk, None, &g_pos.clone(), POS_TOL).unwrap();
        let elbow_pos = {
            let w = evaluate_fk(&sk, Some(&r_pos.pose)).unwrap();
            w[&sid("upper")].apply(Vec2::new(0.0, 0.0))
        };
        assert!(elbow_pos.y > 1.0, "positive bend elbow {elbow_pos:?}");

        g_pos.bend = BendDirection::Negative;
        let r_neg = solve_two_bone_ik(&sk, None, &g_pos, POS_TOL).unwrap();
        let elbow_neg = {
            let w = evaluate_fk(&sk, Some(&r_neg.pose)).unwrap();
            w[&sid("upper")].apply(Vec2::new(0.0, 0.0))
        };
        assert!(elbow_neg.y < -1.0, "negative bend elbow {elbow_neg:?}");
        assert!(approx(elbow_pos.x, elbow_neg.x, POS_TOL) && approx(elbow_pos.y, -elbow_neg.y, POS_TOL));

        // Pole below the root→target line selects the negative bend.
        let mut g_pole = goal(RigPoint::new(5.0, 0.0));
        g_pole.bend = BendDirection::Pole(RigPoint::new(0.0, -10.0));
        let r_pole = solve_two_bone_ik(&sk, None, &g_pole, POS_TOL).unwrap();
        assert_eq!(r_pole.pose, r_neg.pose, "pole below must reproduce the negative-bend pose");
        assert_eq!(r_pole.status, IkStatus::Reached);
    }

    #[test]
    fn limit_clamp_is_continuous_in_target_sweep() {
        // Middle limit ±80° about rest. Unconstrained bend reaches
        // −90° at distance 5 and −180° near distance 1, so the sweep
        // must stick at −80° without sign flips or jumps.
        let sk = chain(3.0, 4.0);
        let lim = PI * 80.0 / 180.0;
        let mut prev: Option<f32> = None;
        let mut saw_limit = false;
        // Start just inside full extension: at exactly L1+L2 the
        // bend-angle derivative is singular (square-root), so no
        // fixed step bounds the first interval — the continuity
        // contract under test is the approach to and stick at the
        // limit, from an already-bent pose onward.
        let mut d = 6.9f32;
        while d >= 0.99 {
            let mut g = goal(RigPoint::new(d, 0.0));
            g.middle_limit = Some(JointLimit::symmetric(lim));
            let r = solve_two_bone_ik(&sk, None, &g, POS_TOL).unwrap();
            let mid = r.pose.overrides[&sid("upper")].rotation_rad.unwrap();
            assert!(mid <= 1e-4, "d={d}: middle angle flipped sign: {mid}");
            assert!(mid >= -lim - ANG_TOL, "d={d}: middle angle below limit: {mid}");
            if let Some(p) = prev {
                assert!(mid <= p + 1e-5, "d={d}: angle not monotone: {p} -> {mid}");
                assert!((p - mid).abs() <= 0.1, "d={d}: angle jump {p} -> {mid}");
            }
            if approx(mid, -lim, 1e-3) {
                saw_limit = true;
                assert_eq!(r.status, IkStatus::Limited, "d={d}: at limit must report Limited");
                assert_eq!(r.clamped_bones, vec![sid("upper")], "d={d}");
                assert!(r.error > POS_TOL, "d={d}: limited pose must miss the target");
            }
            prev = Some(mid);
            d -= 0.05;
        }
        assert!(saw_limit, "sweep must actually reach the limit");
    }

    #[test]
    fn determinism_double_execution_identical() {
        let sk = chain(3.0, 4.0);
        let g = goal(RigPoint::new(4.0, 2.0));
        let a = solve_two_bone_ik(&sk, None, &g, POS_TOL).unwrap();
        let b = solve_two_bone_ik(&sk, None, &g, POS_TOL).unwrap();
        assert_eq!(a, b);

        let cons = vec![Constraint::transform(
            sid("root"),
            sid("fore"),
            TransformChannels::rotation_only(),
            0.5,
        )];
        let s1 = solve_rig(&sk, None, &Affine2D::identity(), &[g.clone()], &cons, POS_TOL).unwrap();
        let s2 = solve_rig(&sk, None, &Affine2D::identity(), &[g], &cons, POS_TOL).unwrap();
        assert_eq!(s1.pose, s2.pose);
        assert_eq!(s1.ik, s2.ik);
    }

    fn two_roots() -> Skeleton {
        let mut sk = Skeleton::new("pair");
        sk.add_bone(Bone::root(sid("src"), "Src", BoneLocalTransform {
            translation: RigPoint::new(10.0, 20.0),
            rotation_rad: FRAC_PI_2,
            scale: Vec2::new(2.0, 3.0),
            pivot: RigPoint::new(0.0, 0.0),
        }))
        .unwrap();
        sk.add_bone(Bone::root(sid("tgt"), "Tgt", trs(0.0, 0.0, 0.0)))
            .unwrap();
        sk
    }

    #[test]
    fn transform_constraint_weights_0_half_1_known_values() {
        let sk = two_roots();
        let cases = [
            (0.0f32, 0.0f32, 1.0f32, 1.0f32, 0.0f32, 0.0f32),
            (0.5, FRAC_PI_4, 1.5, 2.0, 5.0, 10.0),
            (1.0, FRAC_PI_2, 2.0, 3.0, 10.0, 20.0),
        ];
        for (w, rot, sx, sy, tx, ty) in cases {
            let cons = vec![Constraint::transform(
                sid("src"),
                sid("tgt"),
                TransformChannels::all(),
                w,
            )];
            let pose = apply_constraints(&sk, None, &Affine2D::identity(), &cons).unwrap();
            let eff = sk.effective_local(&sid("tgt"), Some(&pose)).unwrap();
            assert!(approx(eff.rotation_rad, rot, ANG_TOL), "w={w} rot {} vs {rot}", eff.rotation_rad);
            assert!(approx(eff.scale.x, sx, POS_TOL) && approx(eff.scale.y, sy, POS_TOL), "w={w} scale {:?}", eff.scale);
            assert!(approx(eff.translation.x, tx, POS_TOL) && approx(eff.translation.y, ty, POS_TOL), "w={w} trans {:?}", eff.translation);
        }
        // Rotation-only channel leaves translation/scale at rest.
        let cons = vec![Constraint::transform(
            sid("src"),
            sid("tgt"),
            TransformChannels::rotation_only(),
            1.0,
        )];
        let pose = apply_constraints(&sk, None, &Affine2D::identity(), &cons).unwrap();
        let eff = sk.effective_local(&sid("tgt"), Some(&pose)).unwrap();
        assert!(approx(eff.rotation_rad, FRAC_PI_2, ANG_TOL));
        assert!(approx(eff.translation.x, 0.0, POS_TOL) && approx(eff.scale.x, 1.0, POS_TOL));
    }

    fn hand_skeleton() -> Skeleton {
        let mut sk = Skeleton::new("hand");
        sk.add_bone(Bone::root(sid("base"), "Base", trs(0.0, 0.0, 0.0)))
            .unwrap();
        sk.add_bone(Bone::new(
            sid("hand"),
            "Hand",
            Some(sid("base")),
            trs(1.0, 1.0, 0.0),
        ))
        .unwrap();
        sk
    }
    fn hand_joint(sk: &Skeleton, pose: &Pose) -> Vec2 {
        evaluate_fk(sk, Some(pose)).unwrap()[&sid("hand")].apply(Vec2::new(0.0, 0.0))
    }

    #[test]
    fn path_constraint_straight_and_corner_known_distances() {
        let sk = hand_skeleton();
        let straight = Path2D::from_points(
            &[Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0)],
            false,
        );
        // Weight 1 at distance 4: joint lands exactly at (4, 0).
        let cons = vec![Constraint::path(sid("hand"), straight.clone(), 4.0, 1.0, 0.01)];
        let pose = apply_constraints(&sk, None, &Affine2D::identity(), &cons).unwrap();
        let j = hand_joint(&sk, &pose);
        assert!(approx(j.x, 4.0, POS_TOL) && approx(j.y, 0.0, POS_TOL), "joint {j:?}");
        // Weight 0.5 blends halfway from the rest joint (1, 1).
        let cons = vec![Constraint::path(sid("hand"), straight, 4.0, 0.5, 0.01)];
        let pose = apply_constraints(&sk, None, &Affine2D::identity(), &cons).unwrap();
        let j = hand_joint(&sk, &pose);
        assert!(approx(j.x, 2.5, POS_TOL) && approx(j.y, 0.5, POS_TOL), "joint {j:?}");

        // Corner path: total length 7; distance 5 is (3, 2) exactly.
        let corner = Path2D::from_points(
            &[Vec2::new(0.0, 0.0), Vec2::new(3.0, 0.0), Vec2::new(3.0, 4.0)],
            false,
        );
        assert!(approx(corner.path_length(0.01).unwrap(), 7.0, POS_TOL));
        let (p, t) = corner.point_at_distance(0.01, 5.0).unwrap().unwrap();
        assert!(approx(p.x, 3.0, POS_TOL) && approx(p.y, 2.0, POS_TOL), "point {p:?}");
        assert!(approx(t.x, 0.0, POS_TOL) && approx(t.y, 1.0, POS_TOL), "tangent {t:?}");
        // Beyond the end clamps to the path end.
        let (p, _) = corner.point_at_distance(0.01, 99.0).unwrap().unwrap();
        assert!(approx(p.x, 3.0, POS_TOL) && approx(p.y, 4.0, POS_TOL), "point {p:?}");
    }

    #[test]
    fn path_constraint_on_flattened_curve_halfway_is_apex() {
        // Symmetric quadratic Bézier (0,0) ctrl (5,10) end (10,0):
        // the arc midpoint is the t=0.5 curve point (5, 5). The
        // flattened polyline approximates it within the declared
        // 0.25 rig-unit tolerance below.
        let sk = hand_skeleton();
        let mut curve = Path2D::new();
        curve.move_to(Vec2::new(0.0, 0.0));
        curve.quad_to(Vec2::new(5.0, 10.0), Vec2::new(10.0, 0.0));
        let total = curve.path_length(0.01).unwrap();
        let cons = vec![Constraint::path(
            sid("hand"),
            curve,
            total * 0.5,
            1.0,
            0.01,
        )];
        let pose = apply_constraints(&sk, None, &Affine2D::identity(), &cons).unwrap();
        let j = hand_joint(&sk, &pose);
        assert!(
            approx(j.x, 5.0, 0.25) && approx(j.y, 5.0, 0.25),
            "joint {j:?} must sit at the flattened-curve arc midpoint (5,5) ±0.25"
        );
    }

    #[test]
    fn errors_unknown_bone_bad_chain_cycle_and_weight() {
        let sk = chain(3.0, 4.0);
        // Unknown chain bone.
        let bad = IkGoal::new(sid("ghost"), sid("upper"), sid("fore"), RigPoint::new(1.0, 0.0));
        assert!(matches!(
            solve_two_bone_ik(&sk, None, &bad, POS_TOL),
            Err(IkError::UnknownBone(_))
        ));
        // Effector that is not the middle's child.
        let bad = IkGoal::new(sid("root"), sid("upper"), sid("root"), RigPoint::new(1.0, 0.0));
        assert!(matches!(
            solve_two_bone_ik(&sk, None, &bad, POS_TOL),
            Err(IkError::InvalidChain(_))
        ));
        // Unknown constraint bone.
        let cons = vec![Constraint::transform(
            sid("ghost"),
            sid("fore"),
            TransformChannels::all(),
            1.0,
        )];
        assert!(matches!(
            apply_constraints(&sk, None, &Affine2D::identity(), &cons),
            Err(IkError::UnknownBone(_))
        ));
        // Weight out of range.
        let cons = vec![Constraint::transform(
            sid("root"),
            sid("fore"),
            TransformChannels::all(),
            1.5,
        )];
        assert!(matches!(
            apply_constraints(&sk, None, &Affine2D::identity(), &cons),
            Err(IkError::InvalidWeight(w)) if approx(w, 1.5, 1e-6)
        ));
        // Dependency cycle: upper copies fore, fore copies upper.
        let cons = vec![
            Constraint::transform(sid("fore"), sid("upper"), TransformChannels::all(), 1.0),
            Constraint::transform(sid("upper"), sid("fore"), TransformChannels::all(), 1.0),
        ];
        assert!(matches!(
            apply_constraints(&sk, None, &Affine2D::identity(), &cons),
            Err(IkError::ConstraintCycle(_))
        ));
        // Self-copy is a cycle too.
        let cons = vec![Constraint::transform(
            sid("fore"),
            sid("fore"),
            TransformChannels::all(),
            1.0,
        )];
        assert!(matches!(
            apply_constraints(&sk, None, &Affine2D::identity(), &cons),
            Err(IkError::ConstraintCycle(_))
        ));
    }

    #[test]
    fn goal_and_constraint_serde_roundtrip() {
        let mut g = goal(RigPoint::new(5.0, 0.0));
        g.bend = BendDirection::Pole(RigPoint::new(1.0, -2.0));
        g.middle_limit = Some(JointLimit {
            min_rel_rad: Some(-1.0),
            max_rel_rad: None,
        });
        let json = serde_json::to_string(&g).unwrap();
        let back: IkGoal = serde_json::from_str(&json).unwrap();
        assert_eq!(back, g);

        let cons = vec![
            Constraint::transform(sid("root"), sid("fore"), TransformChannels::all(), 0.5),
            Constraint::path(
                sid("fore"),
                Path2D::from_points(&[Vec2::new(0.0, 0.0), Vec2::new(3.0, 4.0)], false),
                2.5,
                0.25,
                0.1,
            ),
        ];
        let json = serde_json::to_string(&cons).unwrap();
        let back: Vec<Constraint> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, cons);
    }
}
