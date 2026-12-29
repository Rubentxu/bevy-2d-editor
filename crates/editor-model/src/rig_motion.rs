//! Procedural motion generators and secondary dynamics
//! (TASK-217, composable-studio C11).
//!
//! Pure, deterministic generators that turn a C04
//! [`Skeleton`](crate::rig::Skeleton) plus its C10 semantic roles
//! ([`BoneRoleKind`](crate::rig::BoneRoleKind) /
//! [`Side`](crate::rig::Side) / `limb_index`) into posed motion:
//! each generator is a pure function of time `sample(t_ms) ->
//! Pose` in the C04 sense — the same evaluation headless consumers
//! and the Bevy preview seam (`editor-bevy::rig::apply_rig_pose` /
//! `apply_bone_clip`) apply unchanged. No bone is ever looked up by
//! name: limbs, arms, spine segments, wings and tails are
//! discovered by role + side + limb index, so the generators work
//! on every C10 template (and on hand-authored rigs that carry the
//! same roles).
//!
//! ## Generators delivered
//!
//! - **Idle** breathing/sway over Spine/Chest/Neck/Head roles.
//! - **Walk / run gaits** for biped and quadruped role layouts
//!   (any rig whose `Foot`/`Paw` bones close a two-bone chain):
//!   foot targets are procedural (stance = planted on the declared
//!   terrain moving backwards at root speed; swing = lifted arc)
//!   and each leg is solved with the C05 analytic IK under the
//!   bundle's joint limits, so stance contact holds *by
//!   construction* up to IK tolerance. Phase offsets are by
//!   limb/side (biped alternation; quadruped walk = diagonal
//!   pairs, run = bound pairs). Period is derived:
//!   `period = effective_stride / speed`, with the stride clamped
//!   to the shortest leg's reachable amplitude and the pelvis
//!   lowered by the derived `hip_drop` so knees stay bent and
//!   every stance target stays inside `L1 + L2`.
//! - **Jump + land**: one-shot arc — crouch anticipation (feet
//!   planted via IK), airborne tuck (root arc + foot targets
//!   blended from planted to tucked and back), landing
//!   compression (feet planted, root dips and recovers).
//! - **Crouch**: parametric amount; feet stay planted (IK) while
//!   the root drops.
//! - **Throw**: windup → release → follow-through key curves over
//!   the throwing arm (by side), spine twist and weight shift; a
//!   C08 `release` event fires exactly once on forward crossing.
//! - **Swim** (aquatic vertebrae + caudal fins), **slither**
//!   (serpentine vertebrae + tail) and **fly** (avian `Wing*`
//!   roles): travelling-wave / flap cycles by role and segment
//!   index, reproducible per period.
//! - **Climb** (partial contact, declared): in-place vertical
//!   treadmill against a wall plane `x = wall_x`. Feet plant on
//!   the plane (IK targets during stance, peeled off during
//!   swing) — that contact is asserted exactly. Hands follow an
//!   alternating overhead-reach rotation pose with **no plant
//!   guarantee**: with symmetric hip/shoulder x-offsets on the
//!   front-view templates, no single plane keeps all four limbs
//!   inside the C10 joint limits across a full cycle (the
//!   near-side limbs fold past thigh/shin limits), so four-limb
//!   wall planting is NOT_RUN (see the vault note below) and the
//!   delivered climb is the honest subset: feet-contact +
//!   reach pose. The plane is infinite (no top edge/grip model).
//! - **Reach / look-at** are not cyclic generators but pose
//!   functions: [`reach_pose`] resolves a role effector (hand/paw)
//!   to a world target through C05 under bundle limits and
//!   reports the C05 status when unreachable/limited;
//!   [`look_at_pose`] rotates neck + head toward a world target
//!   clamped by their joint limits and reports the real angular
//!   error. See their docs.
//! - **Secondary motion**: [`SecondarySim`] spring-damper chains
//!   (`Tail` / `Antenna` / `Leaf` roles) driven by root angular
//!   velocity, integrated with a declared fixed `dt`
//!   (semi-implicit Euler, no wall clock — same drive sequence
//!   replays bit-identically).
//!
//! ## Contact and terrain model (declared, no fake physics)
//!
//! Contact is defined against a declared [`Terrain`] height
//! function — a flat line or a 1D heightfield (polyline samples,
//! optionally derived from a C03 [`Path2D`](crate::geometry::Path2D)).
//! The contact point is the end-effector bone's origin (the point
//! C05 IK solves for), so for the shipped templates the declared
//! terrain of a flat ground is the feet/paws rest-origin height
//! (ankle height, e.g. `0.04·H` on the biped). There is **no
//! gravity and no solid-platform collision** in this product
//! (known declared limits D1/D3 of `gameplay-runtime`): the jump
//! arc is procedural generator content, and the integration test
//! in `editor-bevy` proves the Bevy root never comes back down
//! after the gameplay jump impulse — world-space re-contact
//! after a gameplay jump is therefore **NOT_RUN** by D1, while
//! rig-space landing contact (generator pose at clip end) is
//! asserted exactly.
//!
//! ## Limits, baking, determinism
//!
//! Every rotation a generator writes is clamped to the resolved
//! joint limits (bundle map when supplied, else the C10
//! [`joint_limit_for`](crate::rig_templates::joint_limit_for)
//! table); [`pose_limit_violations`] lets tests scan a whole
//! cycle. [`MotionGenerator::bake`] produces C08
//! [`BoneClip`](crate::bone_clip::BoneClip) keys at `1000/fps` ms
//! steps with the generator's markers/events re-attached (C08's
//! own bake drops them): exact at baked instants, linear between
//! — the equivalence verdict and measured tolerances live in
//! `tests/motion_generators.rs`. Cyclic generators wrap `t` by
//! their period; one-shot generators clamp `t` to
//! `[0, duration]`.
//!
//! ## NOT_RUN (declared, owned by sister tasks)
//!
//! - **Vault**: no honest model fits without an obstacle: a vault
//!   needs a vertical face, a top edge and a hand-plant contact
//!   on that edge; the declared terrain here is a *height
//!   function* `y(x)` (single-valued), which cannot represent an
//!   obstacle face/edge, and inventing one-off poses without
//!   contact would be a fake PASS. NOT_RUN until an obstacle
//!   contact model exists (C12/C13 surface decision).
//! - **C09 registration**: C09 candidates are `(seed, parameters)
//!   -> bytes` with no skeleton input; these generators are
//!   functions over a caller-supplied skeleton + limits, so
//!   registering them would force synthesizing a template rig
//!   inside the generator (one manifest per kind × template).
//!   NOT_RUN deliberately — the shared pure contract here is
//!   what C12 (Rigging/Animation Studio) and C13 (Blueprint)
//!   will expose; see the TASK-217 report.
//! - **GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode parity**: NOT_RUN
//!   (C12/C13 own those surfaces, same stance as C04–C10).

use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::{PI, TAU};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::bone_clip::{BoneClip, BoneClipError, BoneTrack, ClipEvent, ClipMarker, Easing, LoopMode, RotationKey, ScaleKey, TranslationKey};
use crate::composition::RigPoint;
use crate::document::Vec2;
use crate::geometry::{Affine2D, Path2D};
use crate::ids::StableId;
use crate::rig::{BoneRoleKind, Pose, RigError, Side, Skeleton, evaluate_fk};
use crate::rig_ik::{BendDirection, IkError, IkGoal, IkResult, JointLimit, solve_two_bone_ik};
use crate::rig_templates::joint_limit_for;

/// Default tolerance (rig units) for contact assertions against
/// the declared terrain when a caller does not declare one.
pub const DEFAULT_CONTACT_TOLERANCE: f32 = 0.25;

/// Fraction of the throw duration at which the release event
/// fires (windup ends, arm whips forward).
pub const THROW_RELEASE_FRACTION: f32 = 0.45;

/// Errors from motion-generator construction, sampling, bake,
/// reach/look-at solving and secondary simulation. Typed and
/// loud: missing roles, invalid parameters and IK failures are
/// never silently papered over with a rest pose.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum MotionError {
    /// The skeleton/pose failed C04 validation.
    #[error("rig error: {0}")]
    Rig(#[from] RigError),
    /// A C05 IK solve failed (invalid chain, degenerate segment…).
    #[error("ik error: {0}")]
    Ik(#[from] IkError),
    /// Baking produced an invalid C08 clip.
    #[error("bone clip error: {0}")]
    Clip(#[from] BoneClipError),
    /// A generator parameter is outside its declared valid range.
    #[error("invalid motion parameter: {0}")]
    InvalidParam(String),
    /// The skeleton carries no bone for a role the generator
    /// needs (e.g. walk on a rig without Foot/Paw effectors).
    #[error("missing required bone role: {0}")]
    MissingRole(String),
    /// Sample time is non-finite.
    #[error("invalid sample time: {0}")]
    InvalidTime(f32),
    /// The declared terrain is malformed (too few samples,
    /// non-increasing x, non-finite…).
    #[error("invalid terrain: {0}")]
    InvalidTerrain(String),
}

// ─────────────────────────────────────────────────────────────────────────
// Terrain: declared 1D height function for contact
// ─────────────────────────────────────────────────────────────────────────

/// A declared ground height function `height_at(x)` in rig
/// space, defined at the effector-origin contact point (see the
/// module docs). `Polyline` samples must be finite with strictly
/// increasing `x`; heights extrapolate flat beyond both ends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Terrain {
    /// Constant height `y`.
    Flat(f32),
    /// `(x, height)` samples sorted by strictly increasing `x`.
    Polyline(Vec<RigPoint>),
}

impl Terrain {
    /// A flat terrain at height `y` (rig units). For the shipped
    /// templates this is the ankle-height line of the rest pose
    /// (e.g. `0.04·H` on the default biped).
    pub fn flat(y: f32) -> Self {
        Terrain::Flat(y)
    }

    /// Build a heightfield from `(x, height)` samples. Requires
    /// at least two finite samples with strictly increasing `x`.
    pub fn from_height_samples(samples: &[(f32, f32)]) -> Result<Self, MotionError> {
        if samples.len() < 2 {
            return Err(MotionError::InvalidTerrain(format!(
                "heightfield needs at least 2 samples (got {})",
                samples.len()
            )));
        }
        let mut points: Vec<RigPoint> = Vec::with_capacity(samples.len());
        for &(x, y) in samples {
            if !x.is_finite() || !y.is_finite() {
                return Err(MotionError::InvalidTerrain(
                    "heightfield samples must be finite".to_string(),
                ));
            }
            if let Some(last) = points.last() {
                if x <= last.x {
                    return Err(MotionError::InvalidTerrain(format!(
                        "heightfield x must strictly increase ({last} then {x})",
                        last = last.x
                    )));
                }
            }
            points.push(RigPoint::new(x, y));
        }
        Ok(Terrain::Polyline(points))
    }

    /// Derive a heightfield from a C03 path: flatten it, take the
    /// first contour, sort its points by `x` and keep, per
    /// distinct `x`, the minimum `y` (the ground line). Requires
    /// at least two distinct finite `x` values. A ground path is
    /// expected to be x-monotone; sorting makes the derivation
    /// total, and vertical segments collapse to their lower
    /// point by the minimum rule (declared).
    pub fn from_path(path: &Path2D, flatten_tolerance: f32) -> Result<Self, MotionError> {
        let flat = path.flatten(flatten_tolerance).map_err(|e| {
            MotionError::InvalidTerrain(format!("path flattening failed: {e}"))
        })?;
        let Some(first) = flat.into_iter().next() else {
            return Err(MotionError::InvalidTerrain(
                "path has no contour to derive terrain from".to_string(),
            ));
        };
        let mut points: Vec<RigPoint> = first
            .points
            .iter()
            .map(|p| RigPoint::new(p.x, p.y))
            .collect();
        points.sort_by(|a, b| a.x.total_cmp(&b.x));
        let mut deduped: Vec<RigPoint> = Vec::new();
        for p in points {
            if !p.x.is_finite() || !p.y.is_finite() {
                return Err(MotionError::InvalidTerrain(
                    "path terrain points must be finite".to_string(),
                ));
            }
            match deduped.last_mut() {
                Some(last) if last.x == p.x => {
                    if p.y < last.y {
                        last.y = p.y;
                    }
                }
                _ => deduped.push(p),
            }
        }
        if deduped.len() < 2 {
            return Err(MotionError::InvalidTerrain(format!(
                "path yields {} distinct terrain x values (need at least 2)",
                deduped.len()
            )));
        }
        Ok(Terrain::Polyline(deduped))
    }

    /// The declared terrain height at rig-space `x` (linear
    /// interpolation; flat extrapolation beyond the ends).
    pub fn height_at(&self, x: f32) -> f32 {
        match self {
            Terrain::Flat(y) => *y,
            Terrain::Polyline(points) => {
                if x <= points[0].x {
                    return points[0].y;
                }
                if x >= points[points.len() - 1].x {
                    return points[points.len() - 1].y;
                }
                for pair in points.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    if x >= a.x && x <= b.x {
                        let u = (x - a.x) / (b.x - a.x);
                        return a.y + (b.y - a.y) * u;
                    }
                }
                points[points.len() - 1].y
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Parameters (serde-serializable; validated at construction)
// ─────────────────────────────────────────────────────────────────────────

/// Idle breathing/sway parameters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct IdleParams {
    /// Breathing cycle period in milliseconds (finite, > 0).
    pub period_ms: f32,
    /// Amplitude multiplier over the declared subtle defaults
    /// (finite, >= 0; joint limits still clamp every rotation).
    pub amplitude: f32,
}

impl Default for IdleParams {
    fn default() -> Self {
        Self {
            period_ms: 4000.0,
            amplitude: 1.0,
        }
    }
}

/// Gait (walk/run) parameters shared by both gaits; the kind
/// selects stance fraction, bob and arm-swing amplitudes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GaitParams {
    /// Root speed in rig units/second (finite, > 0). Frequency
    /// is derived: `period = effective_stride / speed`.
    pub speed: f32,
    /// Desired root distance per gait cycle in rig units;
    /// `0` derives `1.15 × longest leg` (walk) / `1.9 ×` (run),
    /// base on the skeleton. The effective stride is clamped to
    /// the shortest leg's reachable amplitude (see module docs).
    pub stride_length: f32,
    /// Facing / travel direction sign: `+1.0` (+x) or `-1.0`.
    pub facing: f32,
}

impl Default for GaitParams {
    fn default() -> Self {
        Self {
            speed: 200.0,
            stride_length: 0.0,
            facing: 1.0,
        }
    }
}

/// Jump-and-land one-shot parameters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct JumpParams {
    /// Total clip duration in milliseconds (takeoff + airborne +
    /// land), finite and > 0.
    pub duration_ms: f32,
    /// Arc apex height in rig units above the rest root height;
    /// `0` derives `0.38 × shortest leg length`.
    pub height: f32,
    /// Facing sign (`+1.0` / `-1.0`): which leg tucks forward.
    pub facing: f32,
}

impl Default for JumpParams {
    fn default() -> Self {
        Self {
            duration_ms: 1000.0,
            height: 0.0,
            facing: 1.0,
        }
    }
}

/// Crouch pose parameters (one-shot envelope in/out).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CrouchParams {
    /// Crouch amount in `[0, 1]` (0 = standing, 1 = full drop).
    pub amount: f32,
    /// Envelope duration in milliseconds (finite, > 0); the
    /// pose peaks at the midpoint and returns at the end.
    pub duration_ms: f32,
    /// Maximum root drop as a fraction of the shortest leg
    /// length at `amount = 1` (finite, in `(0, 0.8]`).
    pub max_drop_frac: f32,
}

impl Default for CrouchParams {
    fn default() -> Self {
        Self {
            amount: 1.0,
            duration_ms: 900.0,
            max_drop_frac: 0.38,
        }
    }
}

/// Throw one-shot parameters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ThrowParams {
    /// Total duration in milliseconds (finite, > 0).
    pub duration_ms: f32,
    /// Throwing arm side (the other arm counter-swings).
    pub side: Side,
    /// Facing sign (`+1.0` / `-1.0`).
    pub facing: f32,
}

impl Default for ThrowParams {
    fn default() -> Self {
        Self {
            duration_ms: 1200.0,
            side: Side::Right,
            facing: 1.0,
        }
    }
}

/// Swim (aquatic spine wave) parameters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SwimParams {
    /// Wave period in milliseconds (finite, > 0).
    pub period_ms: f32,
    /// Base vertebra rotation amplitude in radians (finite,
    /// >= 0; joint limits still clamp). Grows toward the tail.
    pub amplitude_rad: f32,
    /// Number of wavelengths along the body chain (finite, > 0).
    pub wave_cycles: f32,
}

impl Default for SwimParams {
    fn default() -> Self {
        Self {
            period_ms: 1200.0,
            amplitude_rad: 0.18,
            wave_cycles: 0.8,
        }
    }
}

/// Slither (serpentine lateral wave) parameters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SlitherParams {
    /// Wave period in milliseconds (finite, > 0).
    pub period_ms: f32,
    /// Base vertebra rotation amplitude in radians (finite,
    /// >= 0). Grows toward the tail tip.
    pub amplitude_rad: f32,
    /// Number of wavelengths along the body chain (finite, > 0).
    pub wave_cycles: f32,
}

impl Default for SlitherParams {
    fn default() -> Self {
        Self {
            period_ms: 1100.0,
            amplitude_rad: 0.22,
            wave_cycles: 0.9,
        }
    }
}

/// Fly (avian wing flap) parameters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FlyParams {
    /// Flap period in milliseconds (finite, > 0).
    pub period_ms: f32,
    /// Multiplier over the declared per-role flap amplitudes
    /// (finite, >= 0; joint limits still clamp).
    pub amplitude_scale: f32,
}

impl Default for FlyParams {
    fn default() -> Self {
        Self {
            period_ms: 650.0,
            amplitude_scale: 1.0,
        }
    }
}

/// Climb (wall treadmill) parameters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ClimbParams {
    /// Limb-cycle period in milliseconds (finite, > 0).
    pub period_ms: f32,
    /// Wall plane `x` in rig space; `0` derives the plane from
    /// rest geometry (`hip centre + facing × 0.32 × mean leg
    /// length`). Feet plant on the plane; hands reach overhead
    /// without a plant guarantee (see module docs).
    pub wall_x: f32,
    /// Facing sign toward the wall (`+1.0` / `-1.0`).
    pub facing: f32,
}

impl Default for ClimbParams {
    fn default() -> Self {
        Self {
            period_ms: 1700.0,
            wall_x: 0.0,
            facing: 1.0,
        }
    }
}

/// Secondary spring-damper parameters. Integration is
/// semi-implicit Euler at the declared fixed `fixed_dt` — the
/// simulation never reads a clock, so a recorded drive sequence
/// replays bit-identically.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SecondaryParams {
    /// Spring stiffness `k` in 1/s² (finite, > 0).
    pub stiffness: f32,
    /// Damping `c` in 1/s (finite, >= 0).
    pub damping: f32,
    /// Fixed integration step in seconds (finite, in `(0, 0.1]`).
    pub fixed_dt: f32,
    /// Equilibrium angle per unit root angular velocity per
    /// segment index (segment `i` targets
    /// `−follow_gain × (i+1) × root_angular_velocity`).
    pub follow_gain: f32,
}

impl Default for SecondaryParams {
    fn default() -> Self {
        Self {
            stiffness: 90.0,
            damping: 7.0,
            fixed_dt: 1.0 / 120.0,
            follow_gain: 0.18,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Small math helpers (shared with contact/limit queries)
// ─────────────────────────────────────────────────────────────────────────

fn to_rig(v: Vec2) -> RigPoint {
    RigPoint::new(v.x, v.y)
}

fn origin_of(world: &BTreeMap<StableId, Affine2D>, id: &StableId) -> RigPoint {
    to_rig(world[id].apply(Vec2::new(0.0, 0.0)))
}

/// World direction angle of the bone-local +x axis under `affine`
/// (exact for similarity transforms; anisotropic ancestor scale
/// distorts it — same declared domain as C05 IK).
fn world_angle_of(affine: &Affine2D) -> f32 {
    crate::det_math::atan2(affine.b, affine.a)
}

fn wrap_angle(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

fn smoothstep(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// Piecewise smoothstep key curve over `(u, value)` keys with
/// strictly increasing `u` in `[0, 1]` (clamped at both ends).
fn key_curve(keys: &[(f32, f32)], u: f32) -> f32 {
    if u <= keys[0].0 {
        return keys[0].1;
    }
    for pair in keys.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if u <= b.0 {
            let span = (b.0 - a.0).max(f32::MIN_POSITIVE);
            return a.1 + (b.1 - a.1) * smoothstep((u - a.0) / span);
        }
    }
    keys[keys.len() - 1].1
}

fn check_positive(name: &str, v: f32) -> Result<(), MotionError> {
    if !v.is_finite() || v <= 0.0 {
        return Err(MotionError::InvalidParam(format!(
            "{name} must be finite and > 0 (got {v})"
        )));
    }
    Ok(())
}

fn check_non_negative(name: &str, v: f32) -> Result<(), MotionError> {
    if !v.is_finite() || v < 0.0 {
        return Err(MotionError::InvalidParam(format!(
            "{name} must be finite and >= 0 (got {v})"
        )));
    }
    Ok(())
}

fn check_facing(v: f32) -> Result<f32, MotionError> {
    if (v - 1.0).abs() <= 1e-6 {
        Ok(1.0)
    } else if (v + 1.0).abs() <= 1e-6 {
        Ok(-1.0)
    } else {
        Err(MotionError::InvalidParam(format!(
            "facing must be +1.0 or -1.0 (got {v})"
        )))
    }
}

/// Resolve the effective joint limits for every bone of
/// `skeleton`: the bundle entry when `bundle_limits` carries one,
/// otherwise the C10 [`joint_limit_for`] table by role+side.
/// Bones with no entry either way (roots/generic) stay absent =
/// unlimited. This is the one resolution rule generators and
/// queries share.
pub fn resolve_joint_limits(
    skeleton: &Skeleton,
    bundle_limits: Option<&BTreeMap<StableId, JointLimit>>,
) -> BTreeMap<StableId, JointLimit> {
    let mut resolved: BTreeMap<StableId, JointLimit> = BTreeMap::new();
    for bone in &skeleton.bones {
        let limit = bundle_limits
            .and_then(|m| m.get(&bone.id).copied())
            .or_else(|| joint_limit_for(bone.role, bone.side));
        if let Some(limit) = limit {
            resolved.insert(bone.id.clone(), limit);
        }
    }
    resolved
}

fn clamp_to_limit(limit: Option<&JointLimit>, rel: f32) -> f32 {
    match limit {
        None => rel,
        Some(l) => {
            let mut v = rel;
            if let Some(lo) = l.min_rel_rad {
                v = v.max(lo);
            }
            if let Some(hi) = l.max_rel_rad {
                v = v.min(hi);
            }
            v
        }
    }
}

/// One joint-limit violation found by [`pose_limit_violations`].
#[derive(Debug, Clone, PartialEq)]
pub struct LimitViolation {
    /// Bone whose rotation exceeds its limit.
    pub bone: StableId,
    /// Effective rotation minus rest rotation (radians).
    pub rotation_rel_rad: f32,
    /// The violated limit (relative to rest).
    pub limit: JointLimit,
}

/// Scan a pose against a joint-limit map (bundle-style: only
/// bones present in the map are checked): every bone's effective
/// local rotation relative to its rest rotation must lie inside
/// its [`JointLimit`]. Generators clamp by construction; this
/// query is the independent scan tests/C12 run over full cycles.
pub fn pose_limit_violations(
    skeleton: &Skeleton,
    pose: &Pose,
    limits: &BTreeMap<StableId, JointLimit>,
) -> Result<Vec<LimitViolation>, MotionError> {
    skeleton.validate()?;
    pose.validate_against(skeleton)?;
    let mut violations: Vec<LimitViolation> = Vec::new();
    for bone in &skeleton.bones {
        let Some(limit) = limits.get(&bone.id) else {
            continue;
        };
        let effective = skeleton.effective_local(&bone.id, Some(pose))?;
        let rel = effective.rotation_rad - bone.rest.rotation_rad;
        let clamped = clamp_to_limit(Some(limit), rel);
        if (clamped - rel).abs() > 1e-6 {
            violations.push(LimitViolation {
                bone: bone.id.clone(),
                rotation_rel_rad: rel,
                limit: *limit,
            });
        }
    }
    Ok(violations)
}

/// One foot/paw contact measurement against the declared
/// terrain: effector-origin world position (pure FK), the
/// terrain height at that `x`, and the signed error.
#[derive(Debug, Clone, PartialEq)]
pub struct FootContact {
    /// End-effector bone (`Foot`/`Paw` role).
    pub foot: StableId,
    /// Effector-origin world position under the pose (FK).
    pub position: RigPoint,
    /// Declared terrain height at `position.x`.
    pub terrain_height: f32,
    /// `position.y − terrain_height` (rig units).
    pub error: f32,
    /// Whether `|error| <= tolerance` for the queried tolerance.
    pub in_contact: bool,
}

/// Measure every `Foot`/`Paw` end effector of `skeleton` under
/// `pose` against `terrain` (pure FK, C04's one evaluation).
/// `in_contact` is judged at `tolerance` (rig units).
pub fn foot_contacts(
    skeleton: &Skeleton,
    pose: &Pose,
    terrain: &Terrain,
    tolerance: f32,
) -> Result<Vec<FootContact>, MotionError> {
    if !tolerance.is_finite() || tolerance < 0.0 {
        return Err(MotionError::InvalidParam(format!(
            "contact tolerance must be finite and >= 0 (got {tolerance})"
        )));
    }
    let world = evaluate_fk(skeleton, Some(pose))?;
    let mut contacts: Vec<FootContact> = Vec::new();
    for bone in &skeleton.bones {
        if bone.role != BoneRoleKind::Foot && bone.role != BoneRoleKind::Paw {
            continue;
        }
        let position = origin_of(&world, &bone.id);
        let terrain_height = terrain.height_at(position.x);
        let error = position.y - terrain_height;
        contacts.push(FootContact {
            foot: bone.id.clone(),
            position,
            terrain_height,
            error,
            in_contact: error.abs() <= tolerance,
        });
    }
    contacts.sort_by(|a, b| a.foot.cmp(&b.foot));
    Ok(contacts)
}

// ─────────────────────────────────────────────────────────────────────────
// Role-based chain discovery (legs and arms)
// ─────────────────────────────────────────────────────────────────────────

/// A two-bone chain `root → middle → effector` discovered purely
/// by roles: `effector` is a `Foot`/`Paw` (leg) or `Hand` (arm)
/// bone; `middle`/`root` are its parent/grandparent. Rest
/// geometry is precomputed from FK so generators never re-derive
/// lengths per sample.
#[derive(Debug, Clone, PartialEq)]
struct BoneChain {
    /// Chain root bone (solved rotation).
    root: StableId,
    /// Middle bone (solved rotation).
    middle: StableId,
    /// End-effector bone (position target point = its origin).
    effector: StableId,
    /// Effector role + side + limb index (phase/bend rules key
    /// on these, never on names).
    role: BoneRoleKind,
    side: Side,
    limb_index: u32,
    segment_index: u32,
    /// Roles of root/middle bones (knee-bend rule keys on them).
    root_role: BoneRoleKind,
    middle_role: BoneRoleKind,
    /// Rest world positions (identity root) of the chain root
    /// joint and the effector origin.
    rest_root_pos: RigPoint,
    rest_effector_pos: RigPoint,
    /// Rest distance root-joint → effector (= L1 + L2).
    length: f32,
}

fn discover_chains(
    skeleton: &Skeleton,
    effector_roles: &[BoneRoleKind],
) -> Result<Vec<BoneChain>, MotionError> {
    skeleton.validate()?;
    let world = evaluate_fk(skeleton, None)?;
    let mut chains: Vec<BoneChain> = Vec::new();
    for bone in &skeleton.bones {
        if !effector_roles.contains(&bone.role) {
            continue;
        }
        let (Some(middle_id), Some(root_id)) = (
            bone.parent.clone(),
            bone.parent
                .as_ref()
                .and_then(|m| skeleton.bone(m))
                .and_then(|m| m.parent.clone()),
        ) else {
            continue;
        };
        let (Some(middle), Some(root)) = (
            skeleton.bone(&middle_id),
            skeleton.bone(&root_id),
        ) else {
            continue;
        };
        let rest_root_pos = origin_of(&world, &root.id);
        let rest_effector_pos = origin_of(&world, &bone.id);
        let dx = rest_effector_pos.x - rest_root_pos.x;
        let dy = rest_effector_pos.y - rest_root_pos.y;
        chains.push(BoneChain {
            root: root.id.clone(),
            middle: middle.id.clone(),
            effector: bone.id.clone(),
            role: bone.role,
            side: bone.side,
            limb_index: bone.limb_index,
            segment_index: bone.segment_index,
            root_role: root.role,
            middle_role: middle.role,
            rest_root_pos,
            rest_effector_pos,
            length: (dx * dx + dy * dy).sqrt(),
        });
    }
    Ok(chains)
}

/// Knee/kink bend sign for a leg chain under `facing`: biped
/// knees and quadruped hind legs bend toward facing (`+` CCW of
/// the downward chain direction); quadruped front legs and
/// avian/reptile visible joints bend away (`-`). Role-based rule,
/// declared here once.
fn leg_bend(chain: &BoneChain, facing: f32) -> BendDirection {
    let base = match chain.role {
        BoneRoleKind::Foot if chain.root_role == BoneRoleKind::Thigh => 1.0,
        BoneRoleKind::Paw if chain.limb_index == 0 => 1.0,
        BoneRoleKind::Paw | BoneRoleKind::Foot => -1.0,
        _ => 1.0,
    };
    if base * facing > 0.0 {
        BendDirection::Positive
    } else {
        BendDirection::Negative
    }
}

/// Elbow flexion sign (rotation offset that flexes): left `+`,
/// right `-`, per the C10 forearm limit table.
fn flex_sign(side: Side) -> f32 {
    match side {
        Side::Right => -1.0,
        _ => 1.0,
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Pose builder: every written rotation clamped to resolved limits
// ─────────────────────────────────────────────────────────────────────────

struct PoseBuilder<'a> {
    skeleton: &'a Skeleton,
    limits: &'a BTreeMap<StableId, JointLimit>,
    pose: Pose,
}

impl<'a> PoseBuilder<'a> {
    fn new(skeleton: &'a Skeleton, limits: &'a BTreeMap<StableId, JointLimit>, name: &str) -> Self {
        Self {
            skeleton,
            limits,
            pose: Pose::new(name.to_string()),
        }
    }

    fn rest_rotation(&self, bone: &StableId) -> f32 {
        self.skeleton
            .bone(bone)
            .map(|b| b.rest.rotation_rad)
            .unwrap_or(0.0)
    }

    /// Current effective rotation: this builder's override when
    /// set, else the bone's rest rotation.
    fn rotation_of(&self, bone: &StableId) -> f32 {
        self.pose
            .overrides
            .get(bone)
            .and_then(|o| o.rotation_rad)
            .unwrap_or_else(|| self.rest_rotation(bone))
    }

    /// Clamp an absolute local rotation to the bone's resolved
    /// limit (relative to rest), sticking at the bound.
    fn clamp_rotation(&self, bone: &StableId, rotation_rad: f32) -> f32 {
        let rest = self.rest_rotation(bone);
        let rel = clamp_to_limit(self.limits.get(bone), rotation_rad - rest);
        rest + rel
    }

    fn set_rotation(&mut self, bone: StableId, rotation_rad: f32) {
        let clamped = self.clamp_rotation(&bone, rotation_rad);
        self.pose
            .overrides
            .entry(bone)
            .or_default()
            .rotation_rad = Some(clamped);
    }

    fn add_rotation(&mut self, bone: &StableId, delta_rad: f32) {
        let next = self.rotation_of(bone) + delta_rad;
        self.set_rotation(bone.clone(), next);
    }

    fn set_translation(&mut self, bone: StableId, translation: RigPoint) {
        self.pose
            .overrides
            .entry(bone)
            .or_default()
            .translation = Some(translation);
    }

    /// Absolute translation = rest translation + `offset`.
    fn offset_translation(&mut self, bone: &StableId, offset: Vec2) {
        if let Some(b) = self.skeleton.bone(bone) {
            let t = b.rest.translation;
            let abs = RigPoint::new(t.x + offset.x, t.y + offset.y);
            self.set_translation(bone.clone(), abs);
        }
    }

    /// Set scale override to rest scale × per-axis `factor`.
    fn scale_by(&mut self, bone: &StableId, factor: Vec2) {
        if let Some(b) = self.skeleton.bone(bone) {
            let s = Vec2::new(b.rest.scale.x * factor.x, b.rest.scale.y * factor.y);
            self.pose
                .overrides
                .entry(bone.clone())
                .or_default()
                .scale = Some(s);
        }
    }

    /// Solve one chain to `target` (rig space, identity root)
    /// through C05 under the resolved limits, merging the solved
    /// rotations into this builder's pose. The returned
    /// [`IkResult`] reports reached/limited/unreachable honestly.
    fn solve_chain(
        &mut self,
        chain: &BoneChain,
        target: RigPoint,
        bend: BendDirection,
        tolerance: f32,
    ) -> Result<IkResult, MotionError> {
        let goal = IkGoal {
            root: chain.root.clone(),
            middle: chain.middle.clone(),
            effector: chain.effector.clone(),
            effector_local: RigPoint::new(0.0, 0.0),
            target,
            bend,
            root_limit: self.limits.get(&chain.root).copied(),
            middle_limit: self.limits.get(&chain.middle).copied(),
        };
        let result = solve_two_bone_ik(self.skeleton, Some(&self.pose), &goal, tolerance)?;
        self.pose = result.pose.clone();
        Ok(result)
    }
}

fn bones_with_role<'a>(skeleton: &'a Skeleton, role: BoneRoleKind) -> Vec<&'a crate::rig::Bone> {
    skeleton.bones_by_role(role)
}

// ─────────────────────────────────────────────────────────────────────────
// MotionGenerator: one pure sample(t) per kind
// ─────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
struct GaitDerived {
    /// Effective period (ms) = effective stride / speed.
    period_ms: f32,
    /// Half-amplitude of foot travel in x (rig units).
    half_amp_x: f32,
    /// Pelvis drop below rest height that keeps stance targets
    /// reachable.
    hip_drop: f32,
    /// Feet stance fraction of the cycle.
    stance_fraction: f32,
    /// Phase offset per leg effector id.
    phase_offsets: BTreeMap<StableId, f32>,
}

#[derive(Debug, Clone, PartialEq)]
struct JumpDerived {
    duration_ms: f32,
    height: f32,
    anticipate_drop: f32,
    land_drop: f32,
}

#[derive(Debug, Clone, PartialEq)]
struct ClimbDerived {
    wall_x: f32,
    root_offset_x: f32,
    phase_offsets: BTreeMap<StableId, f32>,
}

#[derive(Debug, Clone, PartialEq)]
enum MotionKind {
    Idle(IdleParams),
    Gait {
        params: GaitParams,
        run: bool,
        terrain: Terrain,
        derived: GaitDerived,
    },
    Jump {
        params: JumpParams,
        terrain: Terrain,
        derived: JumpDerived,
    },
    Crouch {
        params: CrouchParams,
        terrain: Terrain,
        max_drop: f32,
    },
    Throw(ThrowParams),
    Swim(SwimParams),
    Slither(SlitherParams),
    Fly(FlyParams),
    Climb {
        params: ClimbParams,
        derived: ClimbDerived,
    },
}

/// A parametric procedural motion generator over one skeleton:
/// pure `sample(t_ms)` poses (C04), C08 baking, support-phase
/// queries and the generator's markers/events. Construct through
/// the per-kind constructors, passing the template bundle's
/// joint limits when available (`Some(&bundle.joint_limits)`) or
/// `None` to resolve limits from the C10 role table.
#[derive(Debug, Clone, PartialEq)]
pub struct MotionGenerator {
    skeleton: Skeleton,
    limits: BTreeMap<StableId, JointLimit>,
    legs: Vec<BoneChain>,
    arms: Vec<BoneChain>,
    root_bone: Option<StableId>,
    rig_height_span: f32,
    kind: MotionKind,
}

impl MotionGenerator {
    fn base(
        skeleton: &Skeleton,
        bundle_limits: Option<&BTreeMap<StableId, JointLimit>>,
    ) -> Result<Self, MotionError> {
        skeleton.validate()?;
        let limits = resolve_joint_limits(skeleton, bundle_limits);
        let legs = discover_chains(skeleton, &[BoneRoleKind::Foot, BoneRoleKind::Paw])?;
        let arms = discover_chains(skeleton, &[BoneRoleKind::Hand])?;
        let root_bone = skeleton
            .bones
            .iter()
            .find(|b| b.role == BoneRoleKind::Root)
            .map(|b| b.id.clone())
            .or_else(|| skeleton.roots().first().map(|b| b.id.clone()));
        let rig_height_span = {
            let world = evaluate_fk(skeleton, None)?;
            let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
            for affine in world.values() {
                let p = affine.apply(Vec2::new(0.0, 0.0));
                lo = lo.min(p.y);
                hi = hi.max(p.y);
            }
            if hi.is_finite() && lo.is_finite() && hi > lo {
                hi - lo
            } else {
                1.0
            }
        };
        Ok(Self {
            skeleton: skeleton.clone(),
            limits,
            legs,
            arms,
            root_bone,
            rig_height_span,
            kind: MotionKind::Idle(IdleParams::default()),
        })
    }

    fn require_legs(&self) -> Result<(), MotionError> {
        if self.legs.is_empty() {
            return Err(MotionError::MissingRole(
                "Foot/Paw end effector closing a two-bone leg chain".to_string(),
            ));
        }
        Ok(())
    }

    fn shortest_leg(&self) -> f32 {
        self.legs
            .iter()
            .map(|l| l.length)
            .fold(f32::INFINITY, f32::min)
    }

    fn longest_leg(&self) -> f32 {
        self.legs
            .iter()
            .map(|l| l.length)
            .fold(0.0_f32, f32::max)
    }

    /// The skeleton this generator was built over.
    pub fn skeleton(&self) -> &Skeleton {
        &self.skeleton
    }

    /// The resolved joint limits every written rotation obeys.
    pub fn joint_limits(&self) -> &BTreeMap<StableId, JointLimit> {
        &self.limits
    }

    /// Stable kind slug (`"idle"`, `"walk"`, `"run"`, `"jump"`,
    /// `"crouch"`, `"throw"`, `"swim"`, `"slither"`, `"fly"`,
    /// `"climb"`); also the default sampled-pose name.
    pub fn kind_name(&self) -> &'static str {
        match &self.kind {
            MotionKind::Idle(_) => "idle",
            MotionKind::Gait { run, .. } => {
                if *run {
                    "run"
                } else {
                    "walk"
                }
            }
            MotionKind::Jump { .. } => "jump",
            MotionKind::Crouch { .. } => "crouch",
            MotionKind::Throw(_) => "throw",
            MotionKind::Swim(_) => "swim",
            MotionKind::Slither(_) => "slither",
            MotionKind::Fly(_) => "fly",
            MotionKind::Climb { .. } => "climb",
        }
    }

    /// Whether sampling wraps by period (cyclic kinds) instead
    /// of clamping to a one-shot duration.
    pub fn is_cyclic(&self) -> bool {
        matches!(
            self.kind,
            MotionKind::Idle(_)
                | MotionKind::Gait { .. }
                | MotionKind::Swim(_)
                | MotionKind::Slither(_)
                | MotionKind::Fly(_)
                | MotionKind::Climb { .. }
        )
    }

    /// Clip duration in milliseconds: the period for cyclic
    /// kinds, the one-shot duration otherwise.
    pub fn duration_ms(&self) -> f32 {
        match &self.kind {
            MotionKind::Idle(p) => p.period_ms,
            MotionKind::Gait { derived, .. } => derived.period_ms,
            MotionKind::Jump { derived, .. } => derived.duration_ms,
            MotionKind::Crouch { params, .. } => params.duration_ms,
            MotionKind::Throw(p) => p.duration_ms,
            MotionKind::Swim(p) => p.period_ms,
            MotionKind::Slither(p) => p.period_ms,
            MotionKind::Fly(p) => p.period_ms,
            MotionKind::Climb { params, .. } => params.period_ms,
        }
    }

    /// The declared wall plane `x` for climb generators.
    pub fn wall_x(&self) -> Option<f32> {
        match &self.kind {
            MotionKind::Climb { derived, .. } => Some(derived.wall_x),
            _ => None,
        }
    }

    /// Markers/events this generator attaches to its baked clip:
    /// throw carries the `release` event at
    /// [`THROW_RELEASE_FRACTION`]; jump carries `takeoff`/`land`
    /// markers; other kinds carry none.
    pub fn markers_and_events(&self) -> (Vec<ClipMarker>, Vec<ClipEvent>) {
        match &self.kind {
            MotionKind::Throw(p) => (
                Vec::new(),
                vec![ClipEvent::with_payload(
                    "release",
                    THROW_RELEASE_FRACTION * p.duration_ms,
                    "throw",
                )],
            ),
            MotionKind::Jump { derived, .. } => (
                vec![
                    ClipMarker {
                        name: "takeoff".to_string(),
                        time_ms: 0.25 * derived.duration_ms,
                    },
                    ClipMarker {
                        name: "land".to_string(),
                        time_ms: 0.75 * derived.duration_ms,
                    },
                ],
                Vec::new(),
            ),
            _ => (Vec::new(), Vec::new()),
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Constructors
// ─────────────────────────────────────────────────────────────────────────

impl MotionGenerator {
    /// Breathing idle: subtle spine/chest sway + chest scale +
    /// root bob by role. Requires at least one `Spine` or
    /// `Chest` bone (else [`MotionError::MissingRole`]).
    pub fn idle(
        skeleton: &Skeleton,
        bundle_limits: Option<&BTreeMap<StableId, JointLimit>>,
        params: IdleParams,
    ) -> Result<Self, MotionError> {
        check_positive("idle period_ms", params.period_ms)?;
        check_non_negative("idle amplitude", params.amplitude)?;
        let mut generator = Self::base(skeleton, bundle_limits)?;
        if bones_with_role(skeleton, BoneRoleKind::Spine).is_empty()
            && bones_with_role(skeleton, BoneRoleKind::Chest).is_empty()
        {
            return Err(MotionError::MissingRole(
                "Spine or Chest bone for idle breathing".to_string(),
            ));
        }
        generator.kind = MotionKind::Idle(params);
        Ok(generator)
    }

    fn gait(
        skeleton: &Skeleton,
        bundle_limits: Option<&BTreeMap<StableId, JointLimit>>,
        params: GaitParams,
        terrain: Terrain,
        run: bool,
    ) -> Result<Self, MotionError> {
        check_positive("gait speed", params.speed)?;
        check_non_negative("gait stride_length", params.stride_length)?;
        let facing = check_facing(params.facing)?;
        let params = GaitParams {
            facing,
            ..params
        };
        let mut generator = Self::base(skeleton, bundle_limits)?;
        generator.require_legs()?;
        let stance_fraction = if run { 0.38 } else { 0.60 };
        let longest = generator.longest_leg();
        let shortest = generator.shortest_leg();
        let stride_desired = if params.stride_length > 0.0 {
            params.stride_length
        } else if run {
            1.9 * longest
        } else {
            1.15 * longest
        };
        // Clamp the half-amplitude to 90% of the shortest leg so
        // stance targets stay reachable at hip height after drop.
        let half_amp_desired = stance_fraction * stride_desired / 2.0;
        let half_amp = half_amp_desired.min(0.90 * shortest).max(0.0);
        let effective_stride = 2.0 * half_amp / stance_fraction;
        // Required pelvis drop per leg: stance-extreme distance
        // sqrt((hip_h − drop)² + A²) ≤ 0.95·L.
        let mut hip_drop = 0.06 * shortest;
        for leg in &generator.legs {
            let hip_h = leg.rest_root_pos.y - terrain.height_at(leg.rest_effector_pos.x);
            let reach = 0.95 * leg.length;
            let max_hip_h = (reach * reach - half_amp * half_amp).max(0.0).sqrt();
            hip_drop = hip_drop.max(hip_h - max_hip_h);
        }
        hip_drop = hip_drop.max(0.0);
        let mut phase_offsets: BTreeMap<StableId, f32> = BTreeMap::new();
        for (i, leg) in generator.legs.iter().enumerate() {
            let offset = gait_phase_offset(&generator.legs, leg, i, run);
            phase_offsets.insert(leg.effector.clone(), offset);
        }
        let derived = GaitDerived {
            period_ms: effective_stride / params.speed * 1000.0,
            half_amp_x: half_amp,
            hip_drop,
            stance_fraction,
            phase_offsets,
        };
        generator.kind = MotionKind::Gait {
            params,
            run,
            terrain,
            derived,
        };
        Ok(generator)
    }

    /// Walk gait (stance fraction 0.60) over the declared
    /// terrain. See the module docs for the contact model.
    pub fn walk(
        skeleton: &Skeleton,
        bundle_limits: Option<&BTreeMap<StableId, JointLimit>>,
        params: GaitParams,
        terrain: Terrain,
    ) -> Result<Self, MotionError> {
        Self::gait(skeleton, bundle_limits, params, terrain, false)
    }

    /// Run gait (stance fraction 0.38, bound pairs on quadrupeds,
    /// forward lean, larger bob and arm swing).
    pub fn run(
        skeleton: &Skeleton,
        bundle_limits: Option<&BTreeMap<StableId, JointLimit>>,
        params: GaitParams,
        terrain: Terrain,
    ) -> Result<Self, MotionError> {
        Self::gait(skeleton, bundle_limits, params, terrain, true)
    }

    /// Jump + land one-shot (anticipation crouch → airborne arc →
    /// landing compression) over the declared terrain. Requires
    /// leg chains; the parabola is procedural content, not
    /// simulated gravity (declared D1 limit).
    pub fn jump(
        skeleton: &Skeleton,
        bundle_limits: Option<&BTreeMap<StableId, JointLimit>>,
        params: JumpParams,
        terrain: Terrain,
    ) -> Result<Self, MotionError> {
        check_positive("jump duration_ms", params.duration_ms)?;
        check_non_negative("jump height", params.height)?;
        let facing = check_facing(params.facing)?;
        let params = JumpParams { facing, ..params };
        let mut generator = Self::base(skeleton, bundle_limits)?;
        generator.require_legs()?;
        let shortest = generator.shortest_leg();
        let derived = JumpDerived {
            duration_ms: params.duration_ms,
            height: if params.height > 0.0 {
                params.height
            } else {
                0.38 * shortest
            },
            anticipate_drop: 0.18 * shortest,
            land_drop: 0.16 * shortest,
        };
        generator.kind = MotionKind::Jump {
            params,
            terrain,
            derived,
        };
        Ok(generator)
    }

    /// Parametric crouch: root drops by `amount × max_drop`
    /// (envelope in/out over `duration_ms`) with feet planted on
    /// the declared terrain via IK.
    pub fn crouch(
        skeleton: &Skeleton,
        bundle_limits: Option<&BTreeMap<StableId, JointLimit>>,
        params: CrouchParams,
        terrain: Terrain,
    ) -> Result<Self, MotionError> {
        check_positive("crouch duration_ms", params.duration_ms)?;
        if !params.amount.is_finite() || !(0.0..=1.0).contains(&params.amount) {
            return Err(MotionError::InvalidParam(format!(
                "crouch amount must be in [0, 1] (got {})",
                params.amount
            )));
        }
        if !params.max_drop_frac.is_finite()
            || params.max_drop_frac <= 0.0
            || params.max_drop_frac > 0.8
        {
            return Err(MotionError::InvalidParam(format!(
                "crouch max_drop_frac must be in (0, 0.8] (got {})",
                params.max_drop_frac
            )));
        }
        let mut generator = Self::base(skeleton, bundle_limits)?;
        generator.require_legs()?;
        let max_drop = params.max_drop_frac * generator.shortest_leg();
        generator.kind = MotionKind::Crouch {
            params,
            terrain,
            max_drop,
        };
        Ok(generator)
    }

    /// Throw one-shot (windup → release event → follow-through →
    /// recover). Requires a throwing-arm chain by `side` and leg
    /// chains for the weight shift; terrain is the legs' rest
    /// line (feet planted via IK under the root dip).
    pub fn throw(
        skeleton: &Skeleton,
        bundle_limits: Option<&BTreeMap<StableId, JointLimit>>,
        params: ThrowParams,
    ) -> Result<Self, MotionError> {
        check_positive("throw duration_ms", params.duration_ms)?;
        let facing = check_facing(params.facing)?;
        let params = ThrowParams { facing, ..params };
        let mut generator = Self::base(skeleton, bundle_limits)?;
        generator.require_legs()?;
        if !generator.arms.iter().any(|a| a.side == params.side) {
            return Err(MotionError::MissingRole(format!(
                "arm chain (Hand effector) on side {:?} for throw",
                params.side
            )));
        }
        generator.kind = MotionKind::Throw(params);
        Ok(generator)
    }

    /// Swim: travelling spine wave for aquatic role layouts
    /// (`Vertebra` chain + caudal fins). Requires ≥1 vertebra.
    pub fn swim(
        skeleton: &Skeleton,
        bundle_limits: Option<&BTreeMap<StableId, JointLimit>>,
        params: SwimParams,
    ) -> Result<Self, MotionError> {
        check_positive("swim period_ms", params.period_ms)?;
        check_non_negative("swim amplitude_rad", params.amplitude_rad)?;
        check_positive("swim wave_cycles", params.wave_cycles)?;
        let mut generator = Self::base(skeleton, bundle_limits)?;
        if bones_with_role(skeleton, BoneRoleKind::Vertebra).is_empty() {
            return Err(MotionError::MissingRole(
                "Vertebra bone for swim spine wave".to_string(),
            ));
        }
        generator.kind = MotionKind::Swim(params);
        Ok(generator)
    }

    /// Slither: lateral serpentine wave growing toward the tail.
    /// Requires ≥1 vertebra.
    pub fn slither(
        skeleton: &Skeleton,
        bundle_limits: Option<&BTreeMap<StableId, JointLimit>>,
        params: SlitherParams,
    ) -> Result<Self, MotionError> {
        check_positive("slither period_ms", params.period_ms)?;
        check_non_negative("slither amplitude_rad", params.amplitude_rad)?;
        check_positive("slither wave_cycles", params.wave_cycles)?;
        let mut generator = Self::base(skeleton, bundle_limits)?;
        if bones_with_role(skeleton, BoneRoleKind::Vertebra).is_empty() {
            return Err(MotionError::MissingRole(
                "Vertebra bone for slither wave".to_string(),
            ));
        }
        generator.kind = MotionKind::Slither(params);
        Ok(generator)
    }

    /// Fly: avian wing flap by `WingUpper/WingLower/WingTip`
    /// roles with per-segment lag. Requires ≥1 wing bone.
    pub fn fly(
        skeleton: &Skeleton,
        bundle_limits: Option<&BTreeMap<StableId, JointLimit>>,
        params: FlyParams,
    ) -> Result<Self, MotionError> {
        check_positive("fly period_ms", params.period_ms)?;
        check_non_negative("fly amplitude_scale", params.amplitude_scale)?;
        let mut generator = Self::base(skeleton, bundle_limits)?;
        if generator
            .skeleton
            .bones
            .iter()
            .all(|b| !matches!(b.role, BoneRoleKind::WingUpper | BoneRoleKind::WingLower | BoneRoleKind::WingTip))
        {
            return Err(MotionError::MissingRole(
                "WingUpper/WingLower/WingTip bone for fly flap".to_string(),
            ));
        }
        generator.kind = MotionKind::Fly(params);
        Ok(generator)
    }

    /// Climb: in-place wall treadmill. Requires leg chains
    /// (feet plant on the declared wall plane); arms, when
    /// present, follow the overhead-reach pose.
    pub fn climb(
        skeleton: &Skeleton,
        bundle_limits: Option<&BTreeMap<StableId, JointLimit>>,
        params: ClimbParams,
    ) -> Result<Self, MotionError> {
        check_positive("climb period_ms", params.period_ms)?;
        if !params.wall_x.is_finite() {
            return Err(MotionError::InvalidParam(format!(
                "climb wall_x must be finite (got {})",
                params.wall_x
            )));
        }
        let facing = check_facing(params.facing)?;
        let params = ClimbParams { facing, ..params };
        let mut generator = Self::base(skeleton, bundle_limits)?;
        generator.require_legs()?;
        // Auto wall: hip centre + facing × 0.32 × mean leg
        // length; root shifts toward the wall by 0.06 × leg len.
        // Feet plant below the hip on the plane (the band that
        // stays inside thigh/shin limits for both hips); hands
        // reach overhead without a plant guarantee (module docs).
        let leg_len = generator.legs.iter().map(|l| l.length).sum::<f32>()
            / generator.legs.len() as f32;
        let hip_centre_x = generator.legs.iter().map(|l| l.rest_root_pos.x).sum::<f32>()
            / generator.legs.len() as f32;
        let wall_x = if params.wall_x != 0.0 {
            params.wall_x
        } else {
            hip_centre_x + facing * 0.32 * leg_len
        };
        let root_offset_x = facing * 0.06 * leg_len;
        let mut phase_offsets: BTreeMap<StableId, f32> = BTreeMap::new();
        for (i, leg) in generator.legs.iter().enumerate() {
            let off = gait_phase_offset(&generator.legs, leg, i, false);
            phase_offsets.insert(leg.effector.clone(), off);
        }
        generator.kind = MotionKind::Climb {
            params,
            derived: ClimbDerived {
                wall_x,
                root_offset_x,
                phase_offsets,
            },
        };
        Ok(generator)
    }
}

/// Gait phase offset by limb layout (authoring order = the
/// template order: left limbs before right within a pair).
fn gait_phase_offset(
    legs: &[BoneChain],
    leg: &BoneChain,
    index: usize,
    run: bool,
) -> f32 {
    if legs.len() <= 2 {
        return if index == 0 { 0.0 } else { 0.5 };
    }
    // Four-limb layouts (quadruped front view; limb 0 = hind,
    // limb 1 = front on the C10 templates).
    match (leg.limb_index, leg.side) {
        (1, Side::Left) | (1, Side::Right) if run => 0.0,
        (0, Side::Left) | (0, Side::Right) if run => 0.5,
        (0, Side::Left) | (1, Side::Right) => 0.0,
        (0, Side::Right) | (1, Side::Left) => 0.5,
        _ => (index as f32 * 0.25).rem_euclid(1.0),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Sampling: pure sample(t) per kind
// ─────────────────────────────────────────────────────────────────────────

impl MotionGenerator {
    /// Pure sample at `t_ms`: cyclic kinds wrap by period;
    /// one-shot kinds clamp into `[0, duration]`. Non-finite
    /// times are an error. The same `(generator, t)` always
    /// yields the identical pose.
    pub fn sample(&self, t_ms: f32) -> Result<Pose, MotionError> {
        if !t_ms.is_finite() {
            return Err(MotionError::InvalidTime(t_ms));
        }
        let duration = self.duration_ms();
        let t = if self.is_cyclic() {
            t_ms.rem_euclid(duration)
        } else {
            t_ms.clamp(0.0, duration)
        };
        match &self.kind {
            MotionKind::Idle(params) => self.sample_idle(*params, t),
            MotionKind::Gait {
                params,
                run,
                terrain,
                derived,
            } => self.sample_gait(*params, *run, terrain, derived, t),
            MotionKind::Jump {
                params,
                terrain,
                derived,
            } => self.sample_jump(*params, terrain, derived, t),
            MotionKind::Crouch {
                params,
                terrain,
                max_drop,
            } => self.sample_crouch(*params, terrain, *max_drop, t),
            MotionKind::Throw(params) => self.sample_throw(*params, t),
            MotionKind::Swim(params) => self.sample_wave(*params, t),
            MotionKind::Slither(params) => self.sample_wave_slither(*params, t),
            MotionKind::Fly(params) => self.sample_fly(*params, t),
            MotionKind::Climb { params, derived } => {
                self.sample_climb(*params, derived, t)
            }
        }
    }

    /// Effector bones in support (stance / wall-plant) phase at
    /// `t_ms` for gait and climb generators; empty for other
    /// kinds. Tests assert contact exactly for these bones.
    pub fn support_effectors_at(&self, t_ms: f32) -> Vec<StableId> {
        if !t_ms.is_finite() {
            return Vec::new();
        }
        match &self.kind {
            MotionKind::Gait { derived, .. } => {
                let phase = gait_phase(t_ms, derived);
                let mut out: Vec<StableId> = Vec::new();
                for leg in &self.legs {
                    let p = leg_phase(phase, derived.phase_offsets[&leg.effector]);
                    if p < derived.stance_fraction {
                        out.push(leg.effector.clone());
                    }
                }
                out
            }
            MotionKind::Climb { params, derived } => {
                // Only feet plant on the wall (see module docs);
                // hands are a reach pose without plant guarantee.
                let phase = (t_ms / params.period_ms).rem_euclid(1.0);
                let mut out: Vec<StableId> = Vec::new();
                for leg in &self.legs {
                    let p = (phase + derived.phase_offsets[&leg.effector]).rem_euclid(1.0);
                    if p < 0.5 {
                        out.push(leg.effector.clone());
                    }
                }
                out
            }
            _ => Vec::new(),
        }
    }

    fn builder(&self) -> PoseBuilder<'_> {
        PoseBuilder::new(&self.skeleton, &self.limits, self.kind_name())
    }

    fn plant_feet(
        &self,
        b: &mut PoseBuilder<'_>,
        terrain: &Terrain,
        facing: f32,
    ) -> Result<(), MotionError> {
        for leg in &self.legs {
            let target = RigPoint::new(
                leg.rest_effector_pos.x,
                terrain.height_at(leg.rest_effector_pos.x),
            );
            b.solve_chain(leg, target, leg_bend(leg, facing), 1e-3)?;
        }
        Ok(())
    }

    fn sample_idle(&self, params: IdleParams, t_ms: f32) -> Result<Pose, MotionError> {
        let mut b = self.builder();
        let phase = TAU * t_ms / params.period_ms;
        let breath = crate::det_math::sin(phase) * params.amplitude;
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Spine) {
            b.add_rotation(&bone.id, 0.020 * breath);
        }
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Chest) {
            b.add_rotation(&bone.id, 0.015 * breath);
            b.scale_by(
                &bone.id,
                Vec2::new(1.0 + 0.010 * breath, 1.0 + 0.028 * breath),
            );
        }
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Neck) {
            b.add_rotation(&bone.id, -0.010 * breath);
        }
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Head) {
            b.add_rotation(&bone.id, 0.018 * crate::det_math::sin(phase + 1.0) * params.amplitude);
        }
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::UpperArm) {
            b.add_rotation(&bone.id, 0.020 * breath);
        }
        if let Some(root) = &self.root_bone {
            let bob = 0.006 * self.rig_height_span * breath;
            b.offset_translation(root, Vec2::new(0.0, bob));
        }
        Ok(b.pose)
    }

    fn sample_gait(
        &self,
        params: GaitParams,
        run: bool,
        terrain: &Terrain,
        derived: &GaitDerived,
        t_ms: f32,
    ) -> Result<Pose, MotionError> {
        let phase = gait_phase(t_ms, derived);
        let facing = params.facing;
        let mut b = self.builder();
        // Root: pelvis drop (derived, keeps knees bent) + bob.
        let bob_amp = if run {
            0.035 * self.shortest_leg()
        } else {
            0.018 * self.shortest_leg()
        };
        let bob = bob_amp * crate::det_math::sin(TAU * 2.0 * phase);
        let lean = if run { 0.16 } else { 0.04 } * facing;
        if let Some(root) = &self.root_bone {
            b.offset_translation(root, Vec2::new(0.0, -derived.hip_drop + bob));
        }
        // Spine sway + forward lean (run), chest counter-sway,
        // head stabilisation.
        let sway = if run { 0.05 } else { 0.035 };
        for (i, bone) in bones_with_role(&self.skeleton, BoneRoleKind::Spine)
            .into_iter()
            .enumerate()
        {
            let off = -lean * 0.5 + sway * crate::det_math::sin(TAU * phase + i as f32 * 0.4);
            b.add_rotation(&bone.id, off);
        }
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Chest) {
            let off = -lean * 0.5 - sway * 0.7 * crate::det_math::sin(TAU * phase);
            b.add_rotation(&bone.id, off);
        }
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Neck) {
            b.add_rotation(&bone.id, lean * 0.6);
        }
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Head) {
            b.add_rotation(&bone.id, lean * 0.2);
        }
        // Legs: IK to procedural foot targets.
        let lift_frac = if run { 0.30 } else { 0.18 };
        for leg in &self.legs {
            let p = leg_phase(phase, derived.phase_offsets[&leg.effector]);
            let target = gait_foot_target(
                leg,
                p,
                derived.half_amp_x,
                derived.stance_fraction,
                facing,
                terrain,
                lift_frac * leg.length,
            );
            b.solve_chain(leg, target, leg_bend(leg, facing), 1e-3)?;
        }
        // Arms swing opposite the same-side leg.
        let arm_amp = if run { 0.55 } else { 0.35 };
        for arm in &self.arms {
            let leg_phase_same_side = self
                .legs
                .iter()
                .find(|l| l.side == arm.side)
                .map(|l| {
                    leg_phase(
                        phase,
                        derived.phase_offsets[&l.effector],
                    )
                })
                .unwrap_or(phase);
            let swing = facing * arm_amp * crate::det_math::sin(TAU * leg_phase_same_side);
            b.add_rotation(&arm.root, -swing);
            let flex = flex_sign(arm.side) * (0.30 + 0.15 * crate::det_math::cos(TAU * leg_phase_same_side));
            b.add_rotation(&arm.middle, flex);
        }
        Ok(b.pose)
    }

    fn sample_jump(
        &self,
        params: JumpParams,
        terrain: &Terrain,
        derived: &JumpDerived,
        t_ms: f32,
    ) -> Result<Pose, MotionError> {
        let u = (t_ms / derived.duration_ms).clamp(0.0, 1.0);
        let facing = params.facing;
        let mut b = self.builder();
        // Root vertical: anticipation dip, parabola arc, land dip.
        let root_dy = if u < 0.25 {
            -derived.anticipate_drop * smoothstep(u / 0.25)
        } else if u < 0.75 {
            let v = (u - 0.25) / 0.5;
            -derived.anticipate_drop * (1.0 - v) + derived.height * 4.0 * v * (1.0 - v)
        } else {
            let w = (u - 0.75) / 0.25;
            -derived.land_drop * crate::det_math::sin(PI * w).max(0.0)
        };
        if let Some(root) = &self.root_bone {
            b.offset_translation(root, Vec2::new(0.0, root_dy));
        }
        // Airborne tuck weight: 0 at takeoff/land boundaries.
        let tuck = if (0.25..0.75).contains(&u) {
            let v = (u - 0.25) / 0.5;
            crate::det_math::sin(PI * v).max(0.0)
        } else {
            0.0
        };
        for leg in &self.legs {
            let planted = RigPoint::new(
                leg.rest_effector_pos.x,
                terrain.height_at(leg.rest_effector_pos.x),
            );
            let (fwd, lift) = match leg.side {
                Side::Left => (0.40 * leg.length, 0.45 * leg.length),
                _ => (-0.32 * leg.length, 0.40 * leg.length),
            };
            let tucked = RigPoint::new(
                planted.x + facing * fwd,
                planted.y + lift,
            );
            let target = RigPoint::new(
                planted.x + (tucked.x - planted.x) * tuck,
                planted.y + (tucked.y - planted.y) * tuck,
            );
            b.solve_chain(leg, target, leg_bend(leg, facing), 1e-3)?;
        }
        // Arms raise during flight, counter-swing on land.
        for arm in &self.arms {
            b.add_rotation(&arm.root, tuck * 1.9 * facing);
            b.add_rotation(&arm.middle, tuck * 0.35 * flex_sign(arm.side));
        }
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Spine) {
            b.add_rotation(&bone.id, -0.10 * tuck * facing);
        }
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Chest) {
            b.add_rotation(&bone.id, -0.12 * tuck * facing);
        }
        Ok(b.pose)
    }

    fn sample_crouch(
        &self,
        params: CrouchParams,
        terrain: &Terrain,
        max_drop: f32,
        t_ms: f32,
    ) -> Result<Pose, MotionError> {
        let u = (t_ms / params.duration_ms).clamp(0.0, 1.0);
        let envelope = crate::det_math::sin(PI * u).max(0.0);
        let amount = params.amount * envelope;
        let mut b = self.builder();
        if let Some(root) = &self.root_bone {
            b.offset_translation(root, Vec2::new(0.0, -amount * max_drop));
        }
        self.plant_feet(&mut b, terrain, 1.0)?;
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Spine) {
            b.add_rotation(&bone.id, -0.22 * amount);
        }
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Chest) {
            b.add_rotation(&bone.id, -0.18 * amount);
        }
        for arm in &self.arms {
            b.add_rotation(&arm.root, 0.45 * amount);
            b.add_rotation(&arm.middle, 0.30 * amount * flex_sign(arm.side));
        }
        Ok(b.pose)
    }
}

fn gait_phase(t_ms: f32, derived: &GaitDerived) -> f32 {
    let period_s = derived.period_ms / 1000.0;
    (t_ms / 1000.0 / period_s.max(f32::MIN_POSITIVE)).rem_euclid(1.0)
}

fn leg_phase(phase: f32, offset: f32) -> f32 {
    (phase + offset).rem_euclid(1.0)
}

fn gait_foot_target(
    leg: &BoneChain,
    phase: f32,
    half_amp_x: f32,
    stance_fraction: f32,
    facing: f32,
    terrain: &Terrain,
    lift: f32,
) -> RigPoint {
    let neutral_x = leg.rest_effector_pos.x;
    if phase < stance_fraction {
        let u = phase / stance_fraction;
        let x = neutral_x + facing * half_amp_x * (1.0 - 2.0 * u);
        RigPoint::new(x, terrain.height_at(x))
    } else {
        let u = ((phase - stance_fraction) / (1.0 - stance_fraction)).clamp(0.0, 1.0);
        let x = neutral_x + facing * half_amp_x * (-1.0 + 2.0 * smoothstep(u));
        RigPoint::new(x, terrain.height_at(x) + lift * crate::det_math::sin(PI * u))
    }
}

impl MotionGenerator {
    fn sample_throw(&self, params: ThrowParams, t_ms: f32) -> Result<Pose, MotionError> {
        let u = (t_ms / params.duration_ms).clamp(0.0, 1.0);
        let facing = params.facing;
        let mut b = self.builder();
        let shortest = self.shortest_leg();
        // Root weight shift: back during windup, dip through the
        // throw, recover. Feet stay planted (IK under the shift)
        // on the legs' rest terrain line.
        let dip = key_curve(
            &[(0.0, 0.0), (0.35, -0.07), (0.45, -0.03), (0.70, -0.09), (1.0, 0.0)],
            u,
        ) * shortest;
        let shift_x = key_curve(
            &[(0.0, 0.0), (0.35, -0.06), (0.45, 0.04), (0.70, 0.02), (1.0, 0.0)],
            u,
        ) * shortest * facing;
        if let Some(root) = &self.root_bone {
            b.offset_translation(root, Vec2::new(shift_x, dip));
        }
        let terrain = Terrain::flat(self.rest_foot_line_y());
        self.plant_feet(&mut b, &terrain, facing)?;
        // Spine/chest twist: windup coils back, release unwinds.
        let twist = key_curve(
            &[(0.0, 0.0), (0.35, -0.28), (0.45, 0.30), (0.70, 0.10), (1.0, 0.0)],
            u,
        ) * facing;
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Spine) {
            b.add_rotation(&bone.id, twist * 0.6);
        }
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Chest) {
            b.add_rotation(&bone.id, twist);
        }
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Neck) {
            b.add_rotation(&bone.id, -twist * 0.5);
        }
        // Arms: throwing arm whips back then forward-down; the
        // other arm counter-swings smaller.
        let upper_curve = [(0.0, 0.0), (0.35, -2.0), (0.45, 1.6), (0.70, 0.4), (1.0, 0.0)];
        let fore_curve = [(0.0, 0.0), (0.35, 1.5), (0.45, 0.10), (0.70, 0.5), (1.0, 0.0)];
        for arm in &self.arms {
            let (upper_keys, fore_keys, scale) = if arm.side == params.side {
                (upper_curve, fore_curve, 1.0)
            } else {
                (upper_curve, fore_curve, -0.55)
            };
            let upper = key_curve(&upper_keys, u) * facing * scale;
            let fore = key_curve(&fore_keys, u) * flex_sign(arm.side) * scale;
            b.add_rotation(&arm.root, upper);
            b.add_rotation(&arm.middle, fore);
        }
        Ok(b.pose)
    }

    /// Rest-line terrain height for plant-feet poses without a
    /// declared terrain (throw): the minimum rest effector `y`
    /// over the legs (their shared ground line on templates).
    fn rest_foot_line_y(&self) -> f32 {
        self.legs
            .iter()
            .map(|l| l.rest_effector_pos.y)
            .fold(f32::INFINITY, f32::min)
    }

    fn sample_wave(
        &self,
        params: SwimParams,
        t_ms: f32,
    ) -> Result<Pose, MotionError> {
        let mut b = self.builder();
        let phase = TAU * t_ms / params.period_ms;
        let vertebrae = bones_with_role(&self.skeleton, BoneRoleKind::Vertebra);
        let n = vertebrae.len() as f32;
        let lag = TAU * params.wave_cycles / n.max(1.0);
        let mut sorted: Vec<_> = vertebrae
            .iter()
            .map(|bone| {
                (
                    bone.segment_index as f32,
                    bone.id.clone(),
                )
            })
            .collect();
        sorted.sort_by(|a, b2| a.0.total_cmp(&b2.0));
        for (seg, id) in &sorted {
            let frac = if n > 1.0 { (seg - 1.0) / (n - 1.0) } else { 0.0 };
            let amp = params.amplitude_rad * (0.35 + 0.65 * frac.clamp(0.0, 1.0));
            b.add_rotation(id, amp * crate::det_math::sin(phase - seg * lag));
        }
        // Head counters the first vertebra (stabilisation).
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Head) {
            b.add_rotation(&bone.id, -0.45 * params.amplitude_rad * crate::det_math::sin(phase - lag));
        }
        // Caudal fins sweep with the tail tip, same sense both
        // lobes (lateral sweep of the fork).
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::CaudalFin) {
            let amp = params.amplitude_rad * 1.6;
            b.add_rotation(&bone.id, amp * crate::det_math::sin(phase - (n + 1.0) * lag));
        }
        for role in [BoneRoleKind::DorsalFin, BoneRoleKind::AnalFin] {
            for bone in bones_with_role(&self.skeleton, role) {
                b.add_rotation(
                    &bone.id,
                    0.30 * params.amplitude_rad * crate::det_math::sin(phase - (n / 2.0) * lag),
                );
            }
        }
        Ok(b.pose)
    }

    fn sample_wave_slither(
        &self,
        params: SlitherParams,
        t_ms: f32,
    ) -> Result<Pose, MotionError> {
        let mut b = self.builder();
        let phase = TAU * t_ms / params.period_ms;
        let mut chain: Vec<(f32, StableId)> = Vec::new();
        for role in [BoneRoleKind::Vertebra, BoneRoleKind::Tail] {
            for bone in bones_with_role(&self.skeleton, role) {
                chain.push((bone.segment_index as f32, bone.id.clone()));
            }
        }
        chain.sort_by(|a, b2| a.0.total_cmp(&b2.0));
        let max_seg = chain.last().map(|c| c.0).unwrap_or(1.0).max(1.0);
        let lag = TAU * params.wave_cycles / max_seg;
        for (seg, id) in &chain {
            let frac = seg / max_seg;
            let amp = params.amplitude_rad * (0.25 + 0.75 * frac);
            b.add_rotation(id, amp * crate::det_math::sin(phase - seg * lag));
        }
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Head) {
            b.add_rotation(
                &bone.id,
                -0.65 * params.amplitude_rad * crate::det_math::sin(phase - lag),
            );
        }
        Ok(b.pose)
    }

    fn sample_fly(&self, params: FlyParams, t_ms: f32) -> Result<Pose, MotionError> {
        let mut b = self.builder();
        let phase = TAU * t_ms / params.period_ms;
        // Wing flap: right wing raises with +rotation from its
        // droop rest, left wing with −rotation (mirrored rest
        // frames on the avian template); segments lag.
        for bone in &self.skeleton.bones {
            let (amp, lag) = match bone.role {
                BoneRoleKind::WingUpper => (0.95, 0.0),
                BoneRoleKind::WingLower => (0.55, 0.55),
                BoneRoleKind::WingTip => (0.45, 1.10),
                _ => continue,
            };
            let side_sign = match bone.side {
                Side::Left => -1.0,
                _ => 1.0,
            };
            let off = side_sign
                * amp
                * params.amplitude_scale
                * crate::det_math::sin(phase - bone.segment_index as f32 * lag);
            b.add_rotation(&bone.id, off);
        }
        // Body bob (downstroke lifts the body) + leg trail +
        // head stabilisation.
        if let Some(root) = &self.root_bone {
            let bob = 0.03 * self.rig_height_span * crate::det_math::sin(phase + PI / 2.0);
            b.offset_translation(root, Vec2::new(0.0, bob));
        }
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Neck) {
            b.add_rotation(&bone.id, -0.25 * params.amplitude_scale * crate::det_math::sin(phase));
        }
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Head) {
            b.add_rotation(&bone.id, -0.15 * params.amplitude_scale * crate::det_math::sin(phase));
        }
        for chain in &self.legs {
            b.add_rotation(&chain.root, -0.25 - 0.08 * crate::det_math::sin(phase));
        }
        Ok(b.pose)
    }

    fn sample_climb(
        &self,
        params: ClimbParams,
        derived: &ClimbDerived,
        t_ms: f32,
    ) -> Result<Pose, MotionError> {
        let phase = (t_ms / params.period_ms).rem_euclid(1.0);
        let facing = params.facing;
        let mut b = self.builder();
        if let Some(root) = &self.root_bone {
            let bob = 0.012 * self.rig_height_span * crate::det_math::sin(TAU * 2.0 * phase);
            b.offset_translation(root, Vec2::new(derived.root_offset_x, bob));
        }
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Spine) {
            b.add_rotation(&bone.id, -0.12 * facing);
        }
        for bone in bones_with_role(&self.skeleton, BoneRoleKind::Chest) {
            b.add_rotation(&bone.id, -0.10 * facing);
        }
        // Feet plant on the wall plane below the hip (stance:
        // y slides −0.58L → −0.85L relative to the hip while the
        // treadmill body rises; swing peels off the plane and
        // returns). This band keeps both hips' chains inside
        // the C10 thigh/shin limits; hands cannot plant on the
        // same plane within limits (module docs) and follow the
        // overhead-reach pose below instead.
        for leg in &self.legs {
            let p = (phase + derived.phase_offsets[&leg.effector]).rem_euclid(1.0);
            let joint_y = leg.rest_root_pos.y;
            let target = if p < 0.5 {
                let u = p / 0.5;
                RigPoint::new(
                    derived.wall_x,
                    joint_y - leg.length * (0.58 + 0.27 * u),
                )
            } else {
                let u = ((p - 0.5) / 0.5).clamp(0.0, 1.0);
                let y = joint_y - leg.length * (0.85 - 0.27 * smoothstep(u));
                let x = derived.wall_x - facing * 0.28 * leg.length * crate::det_math::sin(PI * u);
                RigPoint::new(x, y)
            };
            b.solve_chain(leg, target, leg_bend(leg, facing), 1e-3)?;
        }
        // Arms: alternating overhead reach (rotation pose, no
        // wall-plant guarantee — declared in the module docs).
        for arm in &self.arms {
            let leg_off = self
                .legs
                .iter()
                .find(|l| l.side == arm.side)
                .and_then(|l| derived.phase_offsets.get(&l.effector).copied())
                .unwrap_or(0.0);
            let p_arm = (phase + leg_off + 0.5).rem_euclid(1.0);
            let wave = crate::det_math::sin(TAU * p_arm);
            b.add_rotation(&arm.root, facing * (1.25 + 0.65 * wave));
            b.add_rotation(
                &arm.middle,
                flex_sign(arm.side) * (0.35 + 0.20 * crate::det_math::sin(TAU * p_arm + 0.6)),
            );
        }
        Ok(b.pose)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Baking to C08 BoneClip (1000/fps ms steps, events re-attached)
// ─────────────────────────────────────────────────────────────────────────

impl MotionGenerator {
    /// Bake this generator at `fps` into a C08
    /// [`BoneClip`]: one key per baked instant (`0, 1000/fps, …,
    /// duration`) per channel present in the sampled poses,
    /// `Linear` between keys — the same step semantics as
    /// `BoneClip::bake`. Unlike C08 composition baking (which
    /// drops timing metadata), the generator's own markers/events
    /// (throw `release`, jump `takeoff`/`land`) are re-attached,
    /// because they are authored by the generator, not frozen
    /// composition timing. The baked clip samples exactly like
    /// the generator at baked instants; between instants the
    /// linear keys approximate within the declared step (measured
    /// in `tests/motion_generators.rs`).
    pub fn bake(&self, name: impl Into<String>, fps: f32) -> Result<BoneClip, MotionError> {
        if !fps.is_finite() || fps <= 0.0 {
            return Err(MotionError::InvalidParam(format!(
                "bake fps must be finite and > 0 (got {fps})"
            )));
        }
        let duration_ms = self.duration_ms();
        let step_ms = 1000.0 / fps;
        let mut instants: Vec<f32> = Vec::new();
        let mut i = 0u32;
        loop {
            let t = i as f32 * step_ms;
            if t >= duration_ms {
                break;
            }
            instants.push(t);
            i += 1;
        }
        if instants.last().copied() != Some(duration_ms) {
            instants.push(duration_ms);
        }
        let mut poses: Vec<Pose> = Vec::with_capacity(instants.len());
        for &t in &instants {
            poses.push(self.sample(t)?);
        }
        let mut bones: BTreeSet<StableId> = BTreeSet::new();
        for pose in &poses {
            bones.extend(pose.overrides.keys().cloned());
        }
        let loop_mode = if self.is_cyclic() {
            LoopMode::Loop
        } else {
            LoopMode::Once
        };
        let mut tracks: Vec<BoneTrack> = Vec::new();
        for bone in &bones {
            let mut track = BoneTrack::new(bone.clone());
            if poses
                .iter()
                .any(|p| p.overrides.get(bone).and_then(|o| o.rotation_rad).is_some())
            {
                let mut last: Option<f32> = None;
                for (idx, pose) in poses.iter().enumerate() {
                    let v = pose
                        .overrides
                        .get(bone)
                        .and_then(|o| o.rotation_rad)
                        .or(last);
                    let Some(v) = v else { continue };
                    last = Some(v);
                    track.rotation.push(RotationKey {
                        time_ms: instants[idx],
                        rotation_rad: v,
                        easing: Easing::Linear,
                    });
                }
                backfill_rotation(&mut track, &instants);
            }
            if poses
                .iter()
                .any(|p| p.overrides.get(bone).and_then(|o| o.translation).is_some())
            {
                let mut last: Option<RigPoint> = None;
                for (idx, pose) in poses.iter().enumerate() {
                    let v = pose
                        .overrides
                        .get(bone)
                        .and_then(|o| o.translation)
                        .or(last);
                    let Some(v) = v else { continue };
                    last = Some(v);
                    track.translation.push(TranslationKey {
                        time_ms: instants[idx],
                        translation: v,
                        easing: Easing::Linear,
                    });
                }
                backfill_translation(&mut track, &instants);
            }
            if poses
                .iter()
                .any(|p| p.overrides.get(bone).and_then(|o| o.scale).is_some())
            {
                let mut last: Option<Vec2> = None;
                for (idx, pose) in poses.iter().enumerate() {
                    let v = pose
                        .overrides
                        .get(bone)
                        .and_then(|o| o.scale)
                        .or(last);
                    let Some(v) = v else { continue };
                    last = Some(v);
                    track.scale.push(ScaleKey {
                        time_ms: instants[idx],
                        scale: v,
                        easing: Easing::Linear,
                    });
                }
                backfill_scale(&mut track, &instants);
            }
            if !track.is_empty() {
                tracks.push(track);
            }
        }
        let (markers, events) = self.markers_and_events();
        let clip = BoneClip {
            name: name.into(),
            duration_ms,
            loop_mode,
            tracks,
            markers,
            events,
        };
        clip.validate()?;
        Ok(clip)
    }
}

fn backfill_rotation(track: &mut BoneTrack, instants: &[f32]) {
    if let Some(first) = track.rotation.first().cloned() {
        let from = first.time_ms;
        let head: Vec<RotationKey> = instants
            .iter()
            .take_while(|&&t| t < from)
            .map(|&t| RotationKey {
                time_ms: t,
                rotation_rad: first.rotation_rad,
                easing: Easing::Linear,
            })
            .collect();
        if !head.is_empty() {
            let mut all = head;
            all.extend(track.rotation.drain(..));
            track.rotation = all;
        }
    }
}

fn backfill_translation(track: &mut BoneTrack, instants: &[f32]) {
    if let Some(first) = track.translation.first().copied() {
        let from = first.time_ms;
        let head: Vec<TranslationKey> = instants
            .iter()
            .take_while(|&&t| t < from)
            .map(|&t| TranslationKey {
                time_ms: t,
                translation: first.translation,
                easing: Easing::Linear,
            })
            .collect();
        if !head.is_empty() {
            let mut all = head;
            all.extend(track.translation.drain(..));
            track.translation = all;
        }
    }
}

fn backfill_scale(track: &mut BoneTrack, instants: &[f32]) {
    if let Some(first) = track.scale.first().copied() {
        let from = first.time_ms;
        let head: Vec<ScaleKey> = instants
            .iter()
            .take_while(|&&t| t < from)
            .map(|&t| ScaleKey {
                time_ms: t,
                scale: first.scale,
                easing: Easing::Linear,
            })
            .collect();
        if !head.is_empty() {
            let mut all = head;
            all.extend(track.scale.drain(..));
            track.scale = all;
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Reach (C05 IK by role) and look-at (clamped neck/head)
// ─────────────────────────────────────────────────────────────────────────

/// Resolve a role effector (e.g. `Hand`+`Left`, or `Paw` with a
/// `limb_index`) to a world `target` through the C05 analytic IK
/// under the resolved bundle/table limits. The effector must
/// close a two-bone chain by parentage (else
/// [`MotionError::MissingRole`]/[`MotionError::Ik`]); the
/// returned [`IkResult`] reports `Reached` only when the
/// effector actually lands within `tolerance` — unreachable and
/// joint-limited goals come back with their C05 status, achieved
/// point and error, never a silent stretch.
#[allow(clippy::too_many_arguments)]
pub fn reach_pose(
    skeleton: &Skeleton,
    bundle_limits: Option<&BTreeMap<StableId, JointLimit>>,
    base_pose: Option<&Pose>,
    effector_role: BoneRoleKind,
    side: Side,
    limb_index: u32,
    target: RigPoint,
    bend: BendDirection,
    tolerance: f32,
) -> Result<IkResult, MotionError> {
    skeleton.validate()?;
    if let Some(pose) = base_pose {
        pose.validate_against(skeleton)?;
    }
    let chains = discover_chains(skeleton, &[effector_role])?;
    let chain = chains
        .iter()
        .find(|c| c.side == side && c.limb_index == limb_index)
        .ok_or_else(|| {
            MotionError::MissingRole(format!(
                "effector chain for role {effector_role:?} side {side:?} limb {limb_index}"
            ))
        })?;
    let limits = resolve_joint_limits(skeleton, bundle_limits);
    let goal = IkGoal {
        root: chain.root.clone(),
        middle: chain.middle.clone(),
        effector: chain.effector.clone(),
        effector_local: RigPoint::new(0.0, 0.0),
        target,
        bend,
        root_limit: limits.get(&chain.root).copied(),
        middle_limit: limits.get(&chain.middle).copied(),
    };
    Ok(solve_two_bone_ik(skeleton, base_pose, &goal, tolerance)?)
}

/// Outcome of [`look_at_pose`]: the pose, the head joint world
/// position it aimed from, and the real angular error after
/// limit clamping (recomputed through FK, never the ideal).
#[derive(Debug, Clone, PartialEq)]
pub struct LookAtResult {
    /// Base pose with neck/head rotation overrides merged.
    pub pose: Pose,
    /// Head joint world position under the base pose.
    pub head_world_position: RigPoint,
    /// Desired world direction angle (head +x toward target).
    pub desired_angle_rad: f32,
    /// Achieved head +x world direction under the returned pose.
    pub achieved_angle_rad: f32,
    /// `|wrap(desired − achieved)|` in radians.
    pub error_rad: f32,
    /// Whether `error_rad <= tolerance_rad` of the query.
    pub reached: bool,
    /// Whether the neck share hit its joint limit.
    pub neck_clamped: bool,
    /// Whether the head share hit its joint limit.
    pub head_clamped: bool,
}

/// Rotate neck + head so the head bone's local +x axis (its
/// facing direction on the C10 templates) points at world
/// `target`, distributing the turn neck-first (45%) then head,
/// each clamped to its resolved joint limit relative to rest.
/// Angles are rig-space (identity rig root), like C05's
/// two-bone entry point. A target exactly at the head joint is
/// degenerate (no direction) and errors loudly.
pub fn look_at_pose(
    skeleton: &Skeleton,
    bundle_limits: Option<&BTreeMap<StableId, JointLimit>>,
    base_pose: Option<&Pose>,
    target: RigPoint,
    tolerance_rad: f32,
) -> Result<LookAtResult, MotionError> {
    skeleton.validate()?;
    if let Some(pose) = base_pose {
        pose.validate_against(skeleton)?;
    }
    if !target.x.is_finite() || !target.y.is_finite() {
        return Err(MotionError::InvalidParam(
            "look-at target must be finite".to_string(),
        ));
    }
    if !tolerance_rad.is_finite() || tolerance_rad <= 0.0 {
        return Err(MotionError::InvalidParam(format!(
            "look-at tolerance_rad must be finite and > 0 (got {tolerance_rad})"
        )));
    }
    let head = skeleton
        .bones_by_role(BoneRoleKind::Head)
        .into_iter()
        .next()
        .ok_or_else(|| MotionError::MissingRole("Head bone for look-at".to_string()))?;
    let neck: Option<crate::rig::Bone> = head
        .parent
        .as_ref()
        .and_then(|p| skeleton.bone(p))
        .filter(|b| b.role == BoneRoleKind::Neck)
        .cloned();
    let limits = resolve_joint_limits(skeleton, bundle_limits);
    let world = evaluate_fk(skeleton, base_pose)?;
    let head_pos = origin_of(&world, &head.id);
    let dx = target.x - head_pos.x;
    let dy = target.y - head_pos.y;
    if (dx * dx + dy * dy).sqrt() <= 1e-6 {
        return Err(MotionError::InvalidParam(
            "look-at target coincides with the head joint (no direction)".to_string(),
        ));
    }
    let desired = crate::det_math::atan2(dy, dx);
    let current = world_angle_of(&world[&head.id]);
    let delta_world = wrap_angle(desired - current);
    // Ancestor mirror sense above the topmost rotating bone.
    let top_id = neck
        .as_ref()
        .map(|n| n.id.clone())
        .unwrap_or_else(|| head.id.clone());
    let sense = {
        let ancestor_det = skeleton
            .bone(&top_id)
            .and_then(|b| b.parent.clone())
            .map(|p| world[&p].determinant())
            .unwrap_or(1.0);
        if ancestor_det < 0.0 {
            -1.0
        } else {
            1.0
        }
    };
    let total_local = sense * delta_world;
    let mut pose = base_pose.cloned().unwrap_or_else(|| Pose::new("look_at"));
    let mut remaining = total_local;
    let mut neck_clamped = false;
    let mut head_clamped = false;
    let apply_share = |pose: &mut Pose,
                           bone: &crate::rig::Bone,
                           share: f32,
                           clamped_flag: &mut bool| {
        let cur = skeleton
            .effective_local(&bone.id, Some(pose))
            .map(|l| l.rotation_rad)
            .unwrap_or(bone.rest.rotation_rad);
        let rel_cur = cur - bone.rest.rotation_rad;
        let rel_new = clamp_to_limit(limits.get(&bone.id), rel_cur + share);
        *clamped_flag = (rel_new - (rel_cur + share)).abs() > 1e-6;
        let applied = rel_new - rel_cur;
        pose.overrides
            .entry(bone.id.clone())
            .or_default()
            .rotation_rad = Some(bone.rest.rotation_rad + rel_new);
        applied
    };
    if let Some(neck_bone) = &neck {
        let applied = apply_share(&mut pose, neck_bone, total_local * 0.45, &mut neck_clamped);
        remaining -= applied;
    }
    let _ = apply_share(&mut pose, head, remaining, &mut head_clamped);
    let solved_world = evaluate_fk(skeleton, Some(&pose))?;
    let achieved = world_angle_of(&solved_world[&head.id]);
    let error_rad = wrap_angle(desired - achieved).abs();
    Ok(LookAtResult {
        pose,
        head_world_position: head_pos,
        desired_angle_rad: desired,
        achieved_angle_rad: achieved,
        error_rad,
        reached: error_rad <= tolerance_rad,
        neck_clamped,
        head_clamped,
    })
}

// ─────────────────────────────────────────────────────────────────────────
// Secondary motion: spring-damper chains over root motion
// ─────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq)]
struct SpringState {
    angle: f32,
    velocity: f32,
}

/// Deterministic secondary-motion simulator: spring-damper
/// chains over the `Tail` / `Antenna` / `Leaf` role bones
/// (chains follow parentage; a leaf whose parent is not a
/// secondary bone forms its own one-bone chain driven by the
/// root). Each segment is a damped spring toward the equilibrium
/// `−follow_gain × (segment_index_in_chain + 1) ×
/// root_angular_velocity`, integrated semi-implicitly at the
/// declared fixed `dt`. Callers advance it once per fixed step
/// with the root motion's angular velocity (rad/s), then merge
/// [`SecondarySim::offsets`] into a generator pose through
/// [`SecondarySim::apply_to_pose`] (which clamps the merged
/// rotation to the bone's resolved joint limit). Inter-segment
/// coupling beyond the per-segment gain progression is a
/// declared simplification.
#[derive(Debug, Clone, PartialEq)]
pub struct SecondarySim {
    params: SecondaryParams,
    limits: BTreeMap<StableId, JointLimit>,
    chains: Vec<Vec<StableId>>,
    states: Vec<Vec<SpringState>>,
    steps: u64,
}

impl SecondarySim {
    /// Build the chains for `skeleton` (empty when the rig has
    /// no Tail/Antenna/Leaf bones — a valid, inert sim).
    pub fn new(
        skeleton: &Skeleton,
        bundle_limits: Option<&BTreeMap<StableId, JointLimit>>,
        params: SecondaryParams,
    ) -> Result<Self, MotionError> {
        skeleton.validate()?;
        check_positive("secondary stiffness", params.stiffness)?;
        check_non_negative("secondary damping", params.damping)?;
        if !params.fixed_dt.is_finite() || params.fixed_dt <= 0.0 || params.fixed_dt > 0.1 {
            return Err(MotionError::InvalidParam(format!(
                "secondary fixed_dt must be in (0, 0.1] (got {})",
                params.fixed_dt
            )));
        }
        check_non_negative("secondary follow_gain", params.follow_gain)?;
        let chains = secondary_chains(skeleton);
        let states = chains
            .iter()
            .map(|c| {
                c.iter()
                    .map(|_| SpringState {
                        angle: 0.0,
                        velocity: 0.0,
                    })
                    .collect()
            })
            .collect();
        Ok(Self {
            params,
            limits: resolve_joint_limits(skeleton, bundle_limits),
            chains,
            states,
            steps: 0,
        })
    }

    /// The discovered chains (bone ids in parent→tip order).
    pub fn chains(&self) -> &[Vec<StableId>] {
        &self.chains
    }

    /// Declared fixed integration step in seconds.
    pub fn fixed_dt(&self) -> f32 {
        self.params.fixed_dt
    }

    /// Number of fixed steps executed so far.
    pub fn steps_elapsed(&self) -> u64 {
        self.steps
    }

    /// Simulated time elapsed in milliseconds (`steps × dt`).
    pub fn simulated_time_ms(&self) -> f32 {
        self.steps as f32 * self.params.fixed_dt * 1000.0
    }

    /// Current angular offset (radians) of one secondary bone.
    pub fn offset(&self, bone: &StableId) -> Option<f32> {
        for (ci, chain) in self.chains.iter().enumerate() {
            if let Some(si) = chain.iter().position(|b| b == bone) {
                return Some(self.states[ci][si].angle);
            }
        }
        None
    }

    /// All current `(bone, offset)` pairs in chain order.
    pub fn offsets(&self) -> Vec<(StableId, f32)> {
        let mut out: Vec<(StableId, f32)> = Vec::new();
        for (ci, chain) in self.chains.iter().enumerate() {
            for (si, bone) in chain.iter().enumerate() {
                out.push((bone.clone(), self.states[ci][si].angle));
            }
        }
        out
    }

    /// Largest absolute offset across every chain (stability
    /// probes read this per step).
    pub fn max_abs_offset(&self) -> f32 {
        self.states
            .iter()
            .flatten()
            .map(|s| s.angle.abs())
            .fold(0.0_f32, f32::max)
    }

    /// Set one segment's angle (velocity zeroed) — the declared
    /// perturbation inlet for lag kicks and tests. Unknown bone
    /// is a loud error.
    pub fn perturb(&mut self, bone: &StableId, angle: f32) -> Result<(), MotionError> {
        if !angle.is_finite() {
            return Err(MotionError::InvalidParam(format!(
                "secondary perturb angle must be finite (got {angle})"
            )));
        }
        for (ci, chain) in self.chains.iter().enumerate() {
            if let Some(si) = chain.iter().position(|b| b == bone) {
                self.states[ci][si] = SpringState {
                    angle,
                    velocity: 0.0,
                };
                return Ok(());
            }
        }
        Err(MotionError::MissingRole(format!(
            "bone {bone} is not in any secondary chain"
        )))
    }

    /// Advance every chain by one fixed step under the root
    /// angular velocity `root_angular_velocity` (rad/s, finite).
    /// Semi-implicit Euler: accelerate toward the per-segment
    /// equilibrium, then integrate. Non-finite state after a
    /// step is a loud error, never a silent clamp.
    pub fn step(&mut self, root_angular_velocity: f32) -> Result<(), MotionError> {
        if !root_angular_velocity.is_finite() {
            return Err(MotionError::InvalidParam(format!(
                "secondary root angular velocity must be finite (got {root_angular_velocity})"
            )));
        }
        let dt = self.params.fixed_dt;
        for (ci, chain) in self.chains.iter().enumerate() {
            for si in 0..chain.len() {
                let eq = -self.params.follow_gain
                    * (si as f32 + 1.0)
                    * root_angular_velocity;
                let state = &mut self.states[ci][si];
                let accel =
                    -self.params.stiffness * (state.angle - eq) - self.params.damping * state.velocity;
                state.velocity += accel * dt;
                state.angle += state.velocity * dt;
                if !state.angle.is_finite() || !state.velocity.is_finite() {
                    return Err(MotionError::InvalidParam(
                        "secondary spring state became non-finite".to_string(),
                    ));
                }
            }
        }
        self.steps += 1;
        Ok(())
    }

    /// Merge the current offsets into `pose`: each secondary
    /// bone's rotation becomes its effective rotation in `pose`
    /// plus its offset, clamped to the resolved joint limit
    /// (relative to rest). Returns the merged pose; the input is
    /// not mutated.
    pub fn apply_to_pose(&self, skeleton: &Skeleton, pose: &Pose) -> Pose {
        let mut out = pose.clone();
        for (bone_id, offset) in self.offsets() {
            let Some(bone) = skeleton.bone(&bone_id) else {
                continue;
            };
            let current = out
                .overrides
                .get(&bone_id)
                .and_then(|o| o.rotation_rad)
                .unwrap_or(bone.rest.rotation_rad);
            let rel = clamp_to_limit(
                self.limits.get(&bone_id),
                current + offset - bone.rest.rotation_rad,
            );
            out.overrides
                .entry(bone_id)
                .or_default()
                .rotation_rad = Some(bone.rest.rotation_rad + rel);
        }
        out
    }
}

fn secondary_chains(skeleton: &Skeleton) -> Vec<Vec<StableId>> {
    let in_set: BTreeSet<StableId> = skeleton
        .bones
        .iter()
        .filter(|b| {
            matches!(
                b.role,
                BoneRoleKind::Tail | BoneRoleKind::Antenna | BoneRoleKind::Leaf
            )
        })
        .map(|b| b.id.clone())
        .collect();
    let mut children: BTreeMap<StableId, Vec<StableId>> = BTreeMap::new();
    for bone in &skeleton.bones {
        if in_set.contains(&bone.id) {
            if let Some(parent) = &bone.parent {
                if in_set.contains(parent) {
                    children.entry(parent.clone()).or_default().push(bone.id.clone());
                }
            }
        }
    }
    let mut chains: Vec<Vec<StableId>> = Vec::new();
    for bone in &skeleton.bones {
        if !in_set.contains(&bone.id) {
            continue;
        }
        let is_root = bone
            .parent
            .as_ref()
            .map(|p| !in_set.contains(p))
            .unwrap_or(true);
        if is_root {
            let mut chain: Vec<StableId> = Vec::new();
            let mut frontier: Vec<StableId> = vec![bone.id.clone()];
            while let Some(id) = frontier.first().cloned() {
                frontier.remove(0);
                if chain.contains(&id) {
                    continue;
                }
                chain.push(id.clone());
                if let Some(kids) = children.get(&id) {
                    frontier.splice(0..0, kids.iter().cloned());
                }
            }
            chains.push(chain);
        }
    }
    chains
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_heightfield_interpolates_and_extrapolates_flat() {
        let t = Terrain::from_height_samples(&[(-10.0, 0.0), (10.0, 20.0), (30.0, 20.0)])
            .unwrap();
        assert_eq!(t.height_at(-50.0), 0.0);
        assert_eq!(t.height_at(20.0), 20.0);
        assert_eq!(t.height_at(99.0), 20.0);
        assert!(Terrain::from_height_samples(&[(0.0, 0.0)]).is_err());
        assert!(Terrain::from_height_samples(&[(1.0, 0.0), (1.0, 2.0)]).is_err());
        assert!(Terrain::from_height_samples(&[(0.0, f32::NAN), (1.0, 0.0)]).is_err());
    }

    #[test]
    fn key_curve_hits_keys_and_clamps_ends() {
        let keys = [(0.0, 0.0), (0.5, 2.0), (1.0, 1.0)];
        assert_eq!(key_curve(&keys, -0.5), 0.0);
        assert_eq!(key_curve(&keys, 0.0), 0.0);
        assert_eq!(key_curve(&keys, 0.5), 2.0);
        assert_eq!(key_curve(&keys, 1.0), 1.0);
        assert_eq!(key_curve(&keys, 1.5), 1.0);
        let mid = key_curve(&keys, 0.25);
        assert!((mid - 1.0).abs() < 1e-6, "smoothstep midpoint {mid}");
    }
}
