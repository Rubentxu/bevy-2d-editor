//! Anatomical rig templates (TASK-216, composable-studio C10).
//!
//! Nine rig *kits* — biped, quadruped, serpentine, avian, aquatic,
//! reptile, arthropod, mechanical, vegetation — generated from
//! proportional parameters and semantic roles, with no per-bone
//! hand-authored coordinates: every bone position is composed from
//! the hierarchy the template defines (root → spine → … →
//! effectors) and segment lengths derived from the declared size
//! and per-template proportion fractions.
//!
//! ## Design
//!
//! - [`generate_rig_template`] is the one entry point. It validates
//!   the [`RigTemplateParams`] (typed [`RigTemplateError`]s), builds
//!   the hierarchy with a small internal builder (stable ids, names,
//!   parent links, rest transforms computed from proportions), stamps
//!   each bone's C10 semantics ([`BoneRoleKind`] + [`Side`] +
//!   limb/segment index, see [`crate::rig`]), attaches a minimal
//!   valid [`SlotRig`] whose slots anchor to role-selected bones
//!   (head, effectors, tips…), and emits per-bone
//!   [`JointLimit`]s from the role table ([`joint_limit_for`],
//!   C05-relative to rest — no absolute-limit extension was needed:
//!   every template authors its rest pose, so relative limits
//!   express each joint's range exactly).
//! - The result is a [`RigTemplateBundle`]: skeleton + slot rig +
//!   joint limits, serde-serializable as one document. Generation
//!   runs [`RigTemplateBundle::validate_internal`] before returning,
//!   so a bundle that fails C04 validation, slot anchoring or limit
//!   applicability is a typed error, never a half-valid artifact.
//! - Bilateral symmetry is asserted by
//!   [`check_mirror_symmetry`] (FK rest positions of Left/Right pairs
//!   mirror across the template's axis within tolerance). Templates
//!   without a global mirror axis (serpentine chain, reptile side
//!   view with staggered near/far legs, mechanical arm) assert their
//!   local pairing (equal paired lengths / mirrored fingers) in
//!   their fixtures instead — see the per-template docs below.
//!
//! ## Templates and parameters
//!
//! All sizes are rig units (y-up). `size` is the nominal total
//! height (biped/quadruped/avian/arthropod/vegetation) or total
//! length (serpentine/aquatic/reptile/mechanical). Only the fields
//! a template uses are validated for it:
//!
//! | template    | size | segments            | limb_pairs | limb_segments |
//! |-------------|------|---------------------|------------|---------------|
//! | biped       | H    | torso bones (1..=4) | –          | –             |
//! | quadruped   | H    | spine bones (1..=6) | – (2 fixed)| –             |
//! | serpentine  | L    | vertebrae (2..=64)  | –          | –             |
//! | avian       | H    | –                   | – (1 pair) | wing segs 1..=4|
//! | aquatic     | L    | vertebrae (2..=48)  | –          | –             |
//! | reptile     | L    | vertebrae (2..=24)  | – (2 pairs)| –             |
//! | arthropod   | H    | –                   | leg pairs 1..=8 | leg segs 2..=4 |
//! | mechanical  | L    | links (1..=6)       | –          | –             |
//! | vegetation  | H    | trunk segs (2..=8)  | branch pairs 0..=6 (≤ segments−1) | – |
//!
//! Views: biped/quadruped/avian/arthropod/vegetation are front-view
//! (mirror axis = vertical y-axis through the root); serpentine,
//! aquatic and reptile are side-view chains along +x (aquatic fins
//! mirror across the horizontal spine axis); mechanical is a
//! side-view articulated arm. Quadruped is a front view (head over
//! chest, hind pair under pelvis) so its two leg pairs stay
//! distinguishable by `limb_index`.
//!
//! ## Publication path and surfaces (declared)
//!
//! Templates become C09 generators in `editor-application`
//! (`extension::generator::rig_templates`): the registry executes
//! the native implementor, the bundle JSON is the C02 candidate and
//! publishes atomically through the recipe registry — generation
//! itself writes nothing. A sandbox JS twin is **NOT_RUN** by
//! design: a bundle exceeds the ~1900-byte Code Mode transport cap
//! even for the smallest template, so native class is the only
//! honest class until that cap changes. Discovery parity
//! (SDK/MCP/CLI `generator-list`/`generator-describe`) is inherited
//! from C09 unchanged; GUI, DSL and WebMCP surfaces are **NOT_RUN**
//! (the human Rig Studio is C12/TASK-218).
//!
//! ## Determinism
//!
//! Same `(template, params, seed)` ⇒ equal bundle (asserted in
//! tests, including serialized bytes). Only vegetation consumes the
//! seed (mirrored branch-angle jitter, so symmetry survives);
//! every other template declares seed-insensitivity.
//!
//! ## Risks for later slices
//!
//! - C11 (motion generators) should consume roles + the limits in
//!   the bundle, not bone names: names/ids are stable but roles are
//!   the contract. Elbow limits are side-aware by design.
//! - C13 (procedural blueprint) composes templates as sub-rigs; the
//!   bundle's slot rig only anchors template-internal bones, so a
//!   composed blueprint must re-anchor slots after merging
//!   skeletons (ids are template-scoped today).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::f32::consts::PI;
use thiserror::Error;

use crate::composition::{RigAttachment, RigPoint};
use crate::document::{Color, Vec2};
use crate::ids::StableId;
use crate::rig::{Bone, BoneLocalTransform, BoneRoleKind, RigError, Side, Skeleton, evaluate_fk};
use crate::rig_ik::JointLimit;
use crate::slots::{Attachment, AttachmentKind, Skin, SkinEntry, Slot, SlotError, SlotRig};

/// The nine anatomical/mechanical rig templates (C10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RigTemplateKind {
    /// Front-view humanoid: pelvis root, torso, neck/head, arms and
    /// legs as mirrored pairs.
    Biped,
    /// Front-view quadruped: pelvis root, spine to chest, head, and
    /// two leg pairs (hind `limb_index` 0, front 1) reaching the
    /// same ground line by derived lengths.
    Quadruped,
    /// Side-view chain: head, N vertebrae, tail tip, along +x.
    Serpentine,
    /// Front-view bird: body root, neck/head/beak, drooping wing
    /// pairs, short legs, tail below the body.
    Avian,
    /// Side-view fish: head, N vertebrae rearward, dorsal/anal fins
    /// and a forked caudal pair mirrored across the spine axis.
    Aquatic,
    /// Side-view lizard: spine chain to a lowered head, tail behind,
    /// two staggered leg pairs (near/far are structural, not mirror,
    /// pairs — see fixture).
    Reptile,
    /// Front/top-view arthropod: thorax root, head, abdomen,
    /// antennae and P mirrored multi-segment leg pairs.
    Arthropod,
    /// Side-view articulated arm: base, tapered links with derived
    /// rest angles, wrist joint, tool effector, mirrored fingers.
    Mechanical,
    /// Front-view plant: trunk segments, mirrored branch pairs with
    /// seed-jittered (mirrored) angles, leaf tips.
    Vegetation,
}

impl RigTemplateKind {
    /// All nine templates, in proposal order.
    pub fn all() -> [RigTemplateKind; 9] {
        use RigTemplateKind::*;
        [
            Biped, Quadruped, Serpentine, Avian, Aquatic, Reptile, Arthropod, Mechanical,
            Vegetation,
        ]
    }

    /// Stable slug (`"biped"`, `"quadruped"`, …) used in bone ids,
    /// kit directory names and generator ids.
    pub fn slug(&self) -> &'static str {
        match self {
            RigTemplateKind::Biped => "biped",
            RigTemplateKind::Quadruped => "quadruped",
            RigTemplateKind::Serpentine => "serpentine",
            RigTemplateKind::Avian => "avian",
            RigTemplateKind::Aquatic => "aquatic",
            RigTemplateKind::Reptile => "reptile",
            RigTemplateKind::Arthropod => "arthropod",
            RigTemplateKind::Mechanical => "mechanical",
            RigTemplateKind::Vegetation => "vegetation",
        }
    }

    /// C09 generator id this template installs under
    /// (`gen.rig.<slug>`).
    pub fn generator_id(&self) -> String {
        format!("gen.rig.{}", self.slug())
    }

    /// C09 native dispatch key (`rig_<slug>`).
    pub fn native_entry(&self) -> String {
        format!("rig_{}", self.slug())
    }

    /// Default proportional parameters for this template (the
    /// values the shipped generator manifests declare).
    pub fn default_params(&self) -> RigTemplateParams {
        let base = RigTemplateParams {
            size: 0.0,
            segments: 0,
            limb_pairs: 0,
            limb_segments: 0,
        };
        match self {
            RigTemplateKind::Biped => RigTemplateParams {
                size: 180.0,
                segments: 2,
                ..base
            },
            RigTemplateKind::Quadruped => RigTemplateParams {
                size: 120.0,
                segments: 3,
                limb_pairs: 2,
                ..base
            },
            RigTemplateKind::Serpentine => RigTemplateParams {
                size: 240.0,
                segments: 12,
                ..base
            },
            RigTemplateKind::Avian => RigTemplateParams {
                size: 60.0,
                limb_pairs: 1,
                limb_segments: 3,
                ..base
            },
            RigTemplateKind::Aquatic => RigTemplateParams {
                size: 200.0,
                segments: 10,
                ..base
            },
            RigTemplateKind::Reptile => RigTemplateParams {
                size: 160.0,
                segments: 8,
                ..base
            },
            RigTemplateKind::Arthropod => RigTemplateParams {
                size: 80.0,
                limb_pairs: 3,
                limb_segments: 3,
                ..base
            },
            RigTemplateKind::Mechanical => RigTemplateParams {
                size: 200.0,
                segments: 3,
                ..base
            },
            RigTemplateKind::Vegetation => RigTemplateParams {
                size: 220.0,
                segments: 4,
                limb_pairs: 3,
                ..base
            },
        }
    }
}

/// Proportional generation parameters shared by all templates.
/// Which fields a template validates/uses is fixed per template
/// (see the module table); unused fields are ignored, so one
/// parameter object shape serves every generator manifest.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RigTemplateParams {
    /// Nominal total height or length in rig units (finite,
    /// `0 < size <= 1_000_000`).
    pub size: f32,
    /// Chain segment count (meaning per template: torso/spine
    /// bones, vertebrae, links, trunk segments).
    pub segments: u32,
    /// Lateral limb/branch pair count (arthropod legs, vegetation
    /// branch pairs; descriptive elsewhere).
    pub limb_pairs: u32,
    /// Segments per limb (avian wing, arthropod leg).
    pub limb_segments: u32,
}

/// Errors from template parameter validation and bundle generation.
/// Typed and loud: invalid proportions never produce a skeleton.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum RigTemplateError {
    /// `size` is non-finite, zero/negative, or above the cap.
    #[error("invalid rig template size: {0} (must be finite, > 0, <= 1000000)")]
    InvalidSize(f32),
    /// A count parameter is outside its per-template range.
    #[error("invalid rig template {field}: {value} not in {min}..={max}")]
    InvalidCount {
        /// Parameter name (`segments`, `limb_pairs`, …).
        field: &'static str,
        /// Supplied value.
        value: u32,
        /// Inclusive minimum.
        min: u32,
        /// Inclusive maximum.
        max: u32,
    },
    /// Individually-valid parameters combine to nothing buildable
    /// (e.g. more vegetation branch pairs than trunk levels).
    #[error("invalid rig template parameter combination: {0}")]
    InvalidCombination(String),
    /// A generated bundle fails an internal invariant (C04
    /// validation is [`RigTemplateError::Rig`]; this covers slots,
    /// limits and mirror symmetry wording).
    #[error("invalid rig template bundle: {0}")]
    InvalidBundle(String),
    /// The skeleton failed C04 validation.
    #[error("rig error: {0}")]
    Rig(#[from] RigError),
    /// The slot rig failed C06 validation against the skeleton.
    #[error("slot error: {0}")]
    Slot(#[from] SlotError),
}

fn check_count(
    field: &'static str,
    value: u32,
    min: u32,
    max: u32,
) -> Result<(), RigTemplateError> {
    if value < min || value > max {
        return Err(RigTemplateError::InvalidCount {
            field,
            value,
            min,
            max,
        });
    }
    Ok(())
}

/// Validate `params` for `kind` without building anything.
pub fn validate_params(
    kind: RigTemplateKind,
    params: &RigTemplateParams,
) -> Result<(), RigTemplateError> {
    if !params.size.is_finite() || params.size <= 0.0 || params.size > 1_000_000.0 {
        return Err(RigTemplateError::InvalidSize(params.size));
    }
    use RigTemplateKind::*;
    match kind {
        Biped => check_count("segments", params.segments, 1, 4),
        Quadruped => check_count("segments", params.segments, 1, 6),
        Serpentine => check_count("segments", params.segments, 2, 64),
        Avian => check_count("limb_segments", params.limb_segments, 1, 4),
        Aquatic => check_count("segments", params.segments, 2, 48),
        Reptile => check_count("segments", params.segments, 2, 24),
        Arthropod => {
            check_count("limb_pairs", params.limb_pairs, 1, 8)?;
            check_count("limb_segments", params.limb_segments, 2, 4)
        }
        Mechanical => check_count("segments", params.segments, 1, 6),
        Vegetation => {
            check_count("segments", params.segments, 2, 8)?;
            check_count("limb_pairs", params.limb_pairs, 0, 6)?;
            if params.limb_pairs > params.segments - 1 {
                return Err(RigTemplateError::InvalidCombination(format!(
                    "vegetation limb_pairs {} exceeds trunk levels available (segments {} allows at most {})",
                    params.limb_pairs,
                    params.segments,
                    params.segments - 1
                )));
            }
            Ok(())
        }
    }
}

/// The C05 [`JointLimit`] (relative to rest) a role carries in
/// generated bundles, or `None` for roles templates leave unlimited
/// (root, generic). Forearm (elbow) limits are side-aware: in the
/// front view the left elbow flexes counter-clockwise and the right
/// clockwise, so the asymmetric range mirrors with [`Side`].
/// Consumers (C11/C12) should reuse this table rather than
/// re-deriving anatomical ranges.
pub fn joint_limit_for(role: BoneRoleKind, side: Side) -> Option<JointLimit> {
    let sym = |max_abs: f32| Some(JointLimit::symmetric(max_abs));
    match role {
        BoneRoleKind::Generic | BoneRoleKind::Root => None,
        BoneRoleKind::Spine => sym(0.30),
        BoneRoleKind::Chest => sym(0.25),
        BoneRoleKind::Neck => sym(0.55),
        BoneRoleKind::Head => sym(0.45),
        BoneRoleKind::Beak => sym(0.30),
        BoneRoleKind::UpperArm => sym(2.4),
        BoneRoleKind::Forearm => match side {
            Side::Left => Some(JointLimit {
                min_rel_rad: Some(-0.2),
                max_rel_rad: Some(2.4),
            }),
            Side::Right => Some(JointLimit {
                min_rel_rad: Some(-2.4),
                max_rel_rad: Some(0.2),
            }),
            Side::Center => sym(2.4),
        },
        BoneRoleKind::Hand => sym(1.2),
        BoneRoleKind::Thigh => sym(1.6),
        BoneRoleKind::Shin => sym(2.0),
        BoneRoleKind::Foot => sym(0.8),
        BoneRoleKind::UpperLeg => sym(1.6),
        BoneRoleKind::LowerLeg => sym(2.0),
        BoneRoleKind::Paw => sym(0.8),
        BoneRoleKind::WingUpper => sym(1.2),
        BoneRoleKind::WingLower => sym(1.4),
        BoneRoleKind::WingTip => sym(1.0),
        BoneRoleKind::Vertebra => sym(0.35),
        BoneRoleKind::Tail => sym(0.5),
        BoneRoleKind::DorsalFin | BoneRoleKind::AnalFin => sym(0.4),
        BoneRoleKind::CaudalFin => sym(0.6),
        BoneRoleKind::Abdomen => sym(0.3),
        BoneRoleKind::Antenna => sym(0.6),
        BoneRoleKind::LegSegment => sym(0.9),
        BoneRoleKind::Joint => sym(2.0),
        BoneRoleKind::Link => sym(1.8),
        BoneRoleKind::Effector => sym(1.2),
        BoneRoleKind::Finger => sym(0.9),
        BoneRoleKind::Trunk => sym(0.12),
        BoneRoleKind::Branch => sym(0.5),
        BoneRoleKind::Leaf => sym(0.8),
    }
}

/// Symmetry axis for [`check_mirror_symmetry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorAxis {
    /// Mirror across the vertical rig axis `x = 0` (front views).
    Vertical,
    /// Mirror across the horizontal rig axis `y = 0` (aquatic fins
    /// over a spine lying on the x-axis).
    Horizontal,
}

/// Assert bilateral mirror symmetry of the rest pose: every
/// `Left` bone has a `Right` counterpart with the same role, limb
/// and segment indices whose FK origin is the mirror image across
/// `axis` (and vice versa). Mismatches and missing counterparts are
/// typed [`RigTemplateError::InvalidBundle`]s — loud, never skipped.
pub fn check_mirror_symmetry(
    skeleton: &Skeleton,
    axis: MirrorAxis,
) -> Result<(), RigTemplateError> {
    skeleton.validate()?;
    let world = evaluate_fk(skeleton, None)?;
    let origin = |id: &StableId| world[id].apply(Vec2::new(0.0, 0.0));
    for bone in &skeleton.bones {
        if bone.side == Side::Center {
            continue;
        }
        let counterpart = skeleton
            .bones_by_role_side_limb(bone.role, bone.side.opposite(), bone.limb_index)
            .into_iter()
            .find(|b| b.segment_index == bone.segment_index);
        let Some(counterpart) = counterpart else {
            return Err(RigTemplateError::InvalidBundle(format!(
                "bone {} ({:?}/{:?} limb {} segment {}) has no mirror counterpart",
                bone.id, bone.role, bone.side, bone.limb_index, bone.segment_index
            )));
        };
        let (here, there) = (origin(&bone.id), origin(&counterpart.id));
        let mirrored = match axis {
            MirrorAxis::Vertical => Vec2::new(-here.x, here.y),
            MirrorAxis::Horizontal => Vec2::new(here.x, -here.y),
        };
        let tol = 1e-3 + 1e-5 * (mirrored.x.abs() + mirrored.y.abs());
        if (mirrored.x - there.x).abs() > tol || (mirrored.y - there.y).abs() > tol {
            return Err(RigTemplateError::InvalidBundle(format!(
                "mirror asymmetry: {} at ({:.4}, {:.4}) mirrors to ({:.4}, {:.4}) across {:?}, but counterpart {} is at ({:.4}, {:.4})",
                bone.id,
                here.x,
                here.y,
                mirrored.x,
                mirrored.y,
                axis,
                counterpart.id,
                there.x,
                there.y
            )));
        }
    }
    Ok(())
}

/// One generated rig template: skeleton, its minimal slot rig and
/// per-bone joint limits, plus the parameters that produced them.
/// This is the serialized shape C09 generator candidates carry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RigTemplateBundle {
    /// Template that produced the bundle.
    pub template: RigTemplateKind,
    /// Effective parameters used.
    pub params: RigTemplateParams,
    /// Generated skeleton (hierarchy + rest pose + C10 semantics).
    pub skeleton: Skeleton,
    /// Minimal valid slot rig anchored to role-selected bones.
    pub slot_rig: SlotRig,
    /// Per-bone joint limits (C05, relative to rest), keyed by bone.
    pub joint_limits: BTreeMap<StableId, JointLimit>,
}

/// Skin id of the default skin every generated slot rig carries.
pub const DEFAULT_SKIN_ID: &str = "skin_default";

impl RigTemplateBundle {
    /// Internal invariants every generated bundle must satisfy:
    /// skeleton validates (C04), slot rig validates against it
    /// (C06) and evaluates under the default skin, every limit
    /// names an existing bone, and no bone is left `Generic`
    /// (templates classify everything they build).
    pub fn validate_internal(&self) -> Result<(), RigTemplateError> {
        self.skeleton.validate()?;
        self.slot_rig.validate_against(&self.skeleton)?;
        for bone in &self.skeleton.bones {
            if bone.role == BoneRoleKind::Generic {
                return Err(RigTemplateError::InvalidBundle(format!(
                    "bone {} was generated without a semantic role",
                    bone.id
                )));
            }
        }
        for bone_id in self.joint_limits.keys() {
            if self.skeleton.bone(bone_id).is_none() {
                return Err(RigTemplateError::InvalidBundle(format!(
                    "joint limit names unknown bone {bone_id}"
                )));
            }
        }
        let skin = StableId::new(DEFAULT_SKIN_ID);
        let evaluation = crate::slots::evaluate_slots(&self.skeleton, None, &self.slot_rig, &skin)?;
        if evaluation.slots.len() != self.slot_rig.slots.len() {
            return Err(RigTemplateError::InvalidBundle(
                "slot evaluation did not resolve every generated slot".to_string(),
            ));
        }
        Ok(())
    }
}

/// Local rest transform from a parent-space translation and a
/// rotation (unit scale, zero pivot) — the builder shorthand:
/// `along(len, rot)` continues a segment along the parent's +x axis.
fn trs(x: f32, y: f32, rotation_rad: f32) -> BoneLocalTransform {
    BoneLocalTransform {
        translation: RigPoint::new(x, y),
        rotation_rad,
        scale: Vec2::new(1.0, 1.0),
        pivot: RigPoint::new(0.0, 0.0),
    }
}

fn along(len: f32, rotation_rad: f32) -> BoneLocalTransform {
    trs(len, 0.0, rotation_rad)
}

fn side_name(side: Side) -> &'static str {
    match side {
        Side::Left => "left",
        Side::Right => "right",
        Side::Center => "center",
    }
}

/// Hierarchy builder shared by all templates: appends semantically
/// stamped bones in authoring order and records slot anchor bones.
struct TemplateBuilder {
    skeleton: Skeleton,
    anchors: Vec<StableId>,
}

impl TemplateBuilder {
    fn new(name: &str) -> Self {
        Self {
            skeleton: Skeleton::new(name.to_string()),
            anchors: Vec::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        id: &str,
        name: &str,
        parent: Option<&StableId>,
        rest: BoneLocalTransform,
        role: BoneRoleKind,
        side: Side,
        limb_index: u32,
        segment_index: u32,
    ) -> Result<StableId, RigTemplateError> {
        let stable = StableId::new(id.to_string());
        self.skeleton.add_bone(Bone::with_semantics(
            stable.clone(),
            name.to_string(),
            parent.cloned(),
            rest,
            role,
            side,
            limb_index,
            segment_index,
        ))?;
        Ok(stable)
    }

    fn anchor(&mut self, id: &StableId) {
        if !self.anchors.contains(id) {
            self.anchors.push(id.clone());
        }
    }

    fn finish(
        self,
        template: RigTemplateKind,
        params: RigTemplateParams,
    ) -> Result<RigTemplateBundle, RigTemplateError> {
        let slot_rig = build_slot_rig(&self.skeleton, &self.anchors)?;
        let mut joint_limits = BTreeMap::new();
        for bone in &self.skeleton.bones {
            if let Some(limit) = joint_limit_for(bone.role, bone.side) {
                joint_limits.insert(bone.id.clone(), limit);
            }
        }
        let bundle = RigTemplateBundle {
            template,
            params,
            skeleton: self.skeleton,
            slot_rig,
            joint_limits,
        };
        bundle.validate_internal()?;
        Ok(bundle)
    }
}

/// Minimal valid slot rig over `skeleton`: one slot (white tint,
/// sequential draw order) plus one point attachment per anchor
/// bone, all shown by the default skin. Anchors are resolved
/// against the skeleton by [`SlotRig::validate_against`] inside
/// [`RigTemplateBundle::validate_internal`].
fn build_slot_rig(skeleton: &Skeleton, anchors: &[StableId]) -> Result<SlotRig, RigTemplateError> {
    let mut slot_rig = SlotRig::new(format!("{} slots", skeleton.name));
    let mut skin = Skin::new(StableId::new(DEFAULT_SKIN_ID), "Default".to_string());
    for (i, bone_id) in anchors.iter().enumerate() {
        let bone = skeleton.bone(bone_id).ok_or_else(|| {
            RigTemplateError::InvalidBundle(format!(
                "slot anchor bone {bone_id} does not exist in {}",
                skeleton.name
            ))
        })?;
        let slot_id = StableId::new(format!("slot_{bone_id}"));
        let attachment_id = StableId::new(format!("att_{bone_id}"));
        slot_rig.add_slot(Slot::new(
            slot_id.clone(),
            format!("{} slot", bone.name),
            bone_id.clone(),
            i as i32,
            Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            },
        ))?;
        slot_rig.add_attachment(Attachment::new(
            attachment_id.clone(),
            format!("{} point", bone.name),
            AttachmentKind::Point {
                position: Vec2::new(0.0, 0.0),
            },
            RigAttachment::default(),
        ))?;
        skin.set_entry(slot_id, SkinEntry::showing(attachment_id));
    }
    slot_rig.add_skin(skin)?;
    Ok(slot_rig)
}

// ─────────────────────────────────────────────────────────────────────────
// Template builders. Each composes hierarchy from roles; every
// length below is `size` (or a derived span) times a proportion
// fraction, so dwarf/giant extremes scale the rig uniformly.
// ─────────────────────────────────────────────────────────────────────────

type BuildResult = Result<RigTemplateBundle, RigTemplateError>;

fn build_biped(params: &RigTemplateParams) -> BuildResult {
    use BoneRoleKind as R;
    let h = params.size;
    let n = params.segments.max(1);
    let mut b = TemplateBuilder::new("biped_rig");
    // Legs: thigh .26H + shin .20H + ankle height .04H = pelvis .50H.
    let (thigh_len, shin_len) = (0.26 * h, 0.20 * h);
    let pelvis = b.add(
        "pelvis",
        "Pelvis",
        None,
        trs(0.0, 0.50 * h, 0.0),
        R::Root,
        Side::Center,
        0,
        0,
    )?;
    // Torso: `segments` bones (Spine…, Chest) sharing .24H equally.
    let torso_seg = 0.24 * h / n as f32;
    let mut parent = pelvis.clone();
    let mut chest = pelvis.clone();
    for i in 0..n {
        let last = i == n - 1;
        let (id, name, role) = if last {
            ("chest".to_string(), "Chest", R::Chest)
        } else {
            (format!("spine_{i}"), "Spine", R::Spine)
        };
        let id = b.add(
            &id,
            name,
            Some(&parent),
            trs(0.0, torso_seg, 0.0),
            role,
            Side::Center,
            0,
            i,
        )?;
        if last {
            chest = id.clone();
        }
        parent = id;
    }
    b.anchor(&chest);
    let neck = b.add(
        "neck",
        "Neck",
        Some(&parent),
        trs(0.0, 0.07 * h, 0.0),
        R::Neck,
        Side::Center,
        0,
        0,
    )?;
    let head = b.add(
        "head",
        "Head",
        Some(&neck),
        trs(0.0, 0.06 * h, 0.0),
        R::Head,
        Side::Center,
        0,
        0,
    )?;
    b.anchor(&head);
    for side in [Side::Left, Side::Right] {
        let s = side_name(side);
        let sign = if side == Side::Left { -1.0 } else { 1.0 };
        // Arm hangs down: local +x rotated -90° off the chest frame.
        let upper = b.add(
            &format!("upper_arm_{s}"),
            "UpperArm",
            Some(&chest),
            trs(sign * 0.16 * h, 0.03 * h, -PI / 2.0),
            R::UpperArm,
            side,
            0,
            0,
        )?;
        let fore = b.add(
            &format!("forearm_{s}"),
            "Forearm",
            Some(&upper),
            along(0.17 * h, 0.0),
            R::Forearm,
            side,
            0,
            1,
        )?;
        let hand = b.add(
            &format!("hand_{s}"),
            "Hand",
            Some(&fore),
            along(0.15 * h, 0.0),
            R::Hand,
            side,
            0,
            2,
        )?;
        b.anchor(&hand);
        // Leg hangs down off the pelvis.
        let thigh = b.add(
            &format!("thigh_{s}"),
            "Thigh",
            Some(&pelvis),
            trs(sign * 0.085 * h, 0.0, -PI / 2.0),
            R::Thigh,
            side,
            0,
            0,
        )?;
        let shin = b.add(
            &format!("shin_{s}"),
            "Shin",
            Some(&thigh),
            along(thigh_len, 0.0),
            R::Shin,
            side,
            0,
            1,
        )?;
        let foot = b.add(
            &format!("foot_{s}"),
            "Foot",
            Some(&shin),
            along(shin_len, 0.0),
            R::Foot,
            side,
            0,
            2,
        )?;
        b.anchor(&foot);
    }
    b.finish(RigTemplateKind::Biped, *params)
}

fn build_quadruped(params: &RigTemplateParams) -> BuildResult {
    use BoneRoleKind as R;
    let h = params.size;
    let n = params.segments.max(1);
    let mut b = TemplateBuilder::new("quadruped_rig");
    // Hind legs: upper .20H + lower .17H reach paw height .05H
    // from the pelvis at .42H.
    let pelvis_y = 0.42 * h;
    let pelvis = b.add(
        "pelvis",
        "Pelvis",
        None,
        trs(0.0, pelvis_y, 0.0),
        R::Root,
        Side::Center,
        0,
        0,
    )?;
    let mut parent = pelvis.clone();
    for i in 0..n {
        parent = b.add(
            &format!("spine_{i}"),
            "Spine",
            Some(&parent),
            trs(0.0, 0.07 * h, 0.0),
            R::Spine,
            Side::Center,
            0,
            i,
        )?;
    }
    let chest = b.add(
        "chest",
        "Chest",
        Some(&parent),
        trs(0.0, 0.05 * h, 0.0),
        R::Chest,
        Side::Center,
        0,
        n,
    )?;
    b.anchor(&chest);
    let neck = b.add(
        "neck",
        "Neck",
        Some(&chest),
        trs(0.0, 0.06 * h, 0.0),
        R::Neck,
        Side::Center,
        0,
        0,
    )?;
    let head = b.add(
        "head",
        "Head",
        Some(&neck),
        trs(0.0, 0.07 * h, 0.0),
        R::Head,
        Side::Center,
        0,
        0,
    )?;
    b.anchor(&head);
    // Front legs attach higher (chest), so their lengths are
    // derived from the chest height minus paw height.
    let chest_y = pelvis_y + 0.07 * h * n as f32 + 0.05 * h;
    let front_total = chest_y - 0.03 * h - 0.05 * h;
    let pairs = [
        // (limb_index, parent, attach y offset, lateral, upper, lower, label)
        (
            0u32,
            pelvis.clone(),
            0.0_f32,
            0.11 * h,
            0.20 * h,
            0.17 * h,
            "hind",
        ),
        (
            1u32,
            chest.clone(),
            -0.03 * h,
            0.13 * h,
            0.55 * front_total,
            0.45 * front_total,
            "front",
        ),
    ];
    for (limb, attach_parent, attach_y, lateral, upper_len, lower_len, label) in pairs {
        for side in [Side::Left, Side::Right] {
            let s = side_name(side);
            let sign = if side == Side::Left { -1.0 } else { 1.0 };
            let upper = b.add(
                &format!("upper_leg_{label}_{s}"),
                "UpperLeg",
                Some(&attach_parent),
                trs(sign * lateral, attach_y, -PI / 2.0),
                R::UpperLeg,
                side,
                limb,
                0,
            )?;
            let lower = b.add(
                &format!("lower_leg_{label}_{s}"),
                "LowerLeg",
                Some(&upper),
                along(upper_len, 0.0),
                R::LowerLeg,
                side,
                limb,
                1,
            )?;
            let paw = b.add(
                &format!("paw_{label}_{s}"),
                "Paw",
                Some(&lower),
                along(lower_len, 0.0),
                R::Paw,
                side,
                limb,
                2,
            )?;
            b.anchor(&paw);
        }
    }
    // Tail hangs below the pelvis, centre line.
    let tail0 = b.add(
        "tail_0",
        "Tail",
        Some(&pelvis),
        trs(0.0, -0.02 * h, -PI / 2.0),
        R::Tail,
        Side::Center,
        0,
        0,
    )?;
    let tail_tip = b.add(
        "tail_tip",
        "TailTip",
        Some(&tail0),
        along(0.14 * h, 0.35),
        R::Tail,
        Side::Center,
        0,
        1,
    )?;
    b.anchor(&tail_tip);
    b.finish(RigTemplateKind::Quadruped, *params)
}

fn build_serpentine(params: &RigTemplateParams) -> BuildResult {
    use BoneRoleKind as R;
    let l = params.size;
    let n = params.segments.max(2);
    let seg = l / (n as f32 + 1.0);
    let mut b = TemplateBuilder::new("serpentine_rig");
    let head = b.add(
        "head",
        "Head",
        None,
        trs(0.0, 0.0, 0.0),
        R::Head,
        Side::Center,
        0,
        0,
    )?;
    b.anchor(&head);
    let mut parent = head;
    let mut mid = parent.clone();
    for i in 1..=n {
        parent = b.add(
            &format!("vertebra_{i}"),
            "Vertebra",
            Some(&parent),
            along(seg, 0.0),
            R::Vertebra,
            Side::Center,
            0,
            i,
        )?;
        if i == n / 2 {
            mid = parent.clone();
        }
    }
    b.anchor(&mid);
    let tail = b.add(
        "tail_tip",
        "TailTip",
        Some(&parent),
        along(seg, 0.0),
        R::Tail,
        Side::Center,
        0,
        n + 1,
    )?;
    b.anchor(&tail);
    b.finish(RigTemplateKind::Serpentine, *params)
}

fn build_avian(params: &RigTemplateParams) -> BuildResult {
    use BoneRoleKind as R;
    let h = params.size;
    let w = params.limb_segments.max(1);
    let mut b = TemplateBuilder::new("avian_rig");
    let body_y = 0.34 * h;
    let body = b.add(
        "body",
        "Body",
        None,
        trs(0.0, body_y, 0.0),
        R::Root,
        Side::Center,
        0,
        0,
    )?;
    // Short legs reach feet at .04H; lengths derived from body_y.
    let leg_drop = body_y - 0.05 * h - 0.04 * h;
    for side in [Side::Left, Side::Right] {
        let s = side_name(side);
        let sign = if side == Side::Left { -1.0 } else { 1.0 };
        let upper = b.add(
            &format!("upper_leg_{s}"),
            "UpperLeg",
            Some(&body),
            trs(sign * 0.05 * h, -0.05 * h, -PI / 2.0),
            R::UpperLeg,
            side,
            0,
            0,
        )?;
        let lower = b.add(
            &format!("lower_leg_{s}"),
            "LowerLeg",
            Some(&upper),
            along(0.45 * leg_drop, 0.0),
            R::LowerLeg,
            side,
            0,
            1,
        )?;
        let foot = b.add(
            &format!("foot_{s}"),
            "Foot",
            Some(&lower),
            along(0.55 * leg_drop, 0.0),
            R::Foot,
            side,
            0,
            2,
        )?;
        b.anchor(&foot);
    }
    let neck = b.add(
        "neck",
        "Neck",
        Some(&body),
        trs(0.0, 0.12 * h, 0.0),
        R::Neck,
        Side::Center,
        0,
        0,
    )?;
    let head = b.add(
        "head",
        "Head",
        Some(&neck),
        trs(0.0, 0.08 * h, 0.0),
        R::Head,
        Side::Center,
        0,
        0,
    )?;
    b.anchor(&head);
    // Beak hangs forward/down off the head in front view.
    let beak = b.add(
        "beak",
        "Beak",
        Some(&head),
        trs(0.0, 0.03 * h, -PI / 2.0),
        R::Beak,
        Side::Center,
        0,
        0,
    )?;
    b.anchor(&beak);
    // Wings droop outward-down; segment lengths taper .85^j and
    // share a .48H total span. Left angles mirror right angles
    // about the vertical axis (PI + droop vs -droop, …).
    let droop = 0.45_f32;
    let weights: Vec<f32> = (0..w).map(|j| 0.85_f32.powi(j as i32)).collect();
    let wsum: f32 = weights.iter().sum();
    for side in [Side::Left, Side::Right] {
        let s = side_name(side);
        let dir_sign = if side == Side::Left { 1.0 } else { -1.0 };
        let attach_x = if side == Side::Left {
            -0.09 * h
        } else {
            0.09 * h
        };
        let mut parent = body.clone();
        let mut tip = body.clone();
        for j in 0..w {
            let len = 0.48 * h * weights[j as usize] / wsum;
            let role = match j {
                0 => R::WingUpper,
                1 => R::WingLower,
                _ => R::WingTip,
            };
            // Segment 0 sits at the attach point; each following
            // segment's `along(len)` carries the previous taper
            // share and droops a little more, mirrored per side.
            let (rest, name) = if j == 0 {
                let angle = if side == Side::Left {
                    PI + droop
                } else {
                    -droop
                };
                (trs(attach_x, 0.07 * h, angle), "Wing")
            } else {
                (along(len, dir_sign * 0.18), "Wing")
            };
            parent = b.add(
                &format!("wing_{s}_{j}"),
                name,
                Some(&parent),
                rest,
                role,
                side,
                0,
                j,
            )?;
            tip = parent.clone();
        }
        b.anchor(&tip);
    }
    let tail0 = b.add(
        "tail_0",
        "Tail",
        Some(&body),
        trs(0.0, -0.06 * h, -PI / 2.0),
        R::Tail,
        Side::Center,
        0,
        0,
    )?;
    let tail_tip = b.add(
        "tail_tip",
        "TailTip",
        Some(&tail0),
        along(0.16 * h, 0.0),
        R::Tail,
        Side::Center,
        0,
        1,
    )?;
    b.anchor(&tail_tip);
    b.finish(RigTemplateKind::Avian, *params)
}

fn build_aquatic(params: &RigTemplateParams) -> BuildResult {
    use BoneRoleKind as R;
    let l = params.size;
    let n = params.segments.max(2);
    let seg = l / (n as f32 + 2.0);
    let mut b = TemplateBuilder::new("aquatic_rig");
    let head = b.add(
        "head",
        "Head",
        None,
        trs(0.0, 0.0, 0.0),
        R::Head,
        Side::Center,
        0,
        0,
    )?;
    b.anchor(&head);
    // Vertebrae run rearward: first steps -x, then each frame is
    // rotated PI so `along` keeps heading rearward.
    let mut parent = head;
    let mut mid = parent.clone();
    let mut last = parent.clone();
    for i in 1..=n {
        let rest = if i == 1 {
            trs(-seg, 0.0, PI)
        } else {
            along(seg, 0.0)
        };
        parent = b.add(
            &format!("vertebra_{i}"),
            "Vertebra",
            Some(&parent),
            rest,
            R::Vertebra,
            Side::Center,
            0,
            i,
        )?;
        if i == n / 2 {
            mid = parent.clone();
        }
        last = parent.clone();
    }
    b.anchor(&mid);
    // Dorsal fin up / anal fin down from the mid vertebra: in the
    // vertebra frame (rotated PI) local +y is world down, so the
    // relative rotations below land dorsal at world +y.
    let dorsal = b.add(
        "dorsal_fin",
        "DorsalFin",
        Some(&mid),
        trs(0.0, 0.0, -PI / 2.0),
        R::DorsalFin,
        Side::Center,
        0,
        0,
    )?;
    let anal = b.add(
        "anal_fin",
        "AnalFin",
        Some(&mid),
        trs(0.0, 0.0, PI / 2.0),
        R::AnalFin,
        Side::Center,
        0,
        0,
    )?;
    b.anchor(&dorsal);
    b.anchor(&anal);
    // Forked caudal pair off the last vertebra, mirrored across
    // the spine (horizontal) axis. Left = dorsal lobe.
    let up = b.add(
        "caudal_fin_left",
        "CaudalFin",
        Some(&last),
        trs(0.6 * seg, 0.0, -0.55),
        R::CaudalFin,
        Side::Left,
        0,
        0,
    )?;
    let down = b.add(
        "caudal_fin_right",
        "CaudalFin",
        Some(&last),
        trs(0.6 * seg, 0.0, 0.55),
        R::CaudalFin,
        Side::Right,
        0,
        0,
    )?;
    b.anchor(&up);
    b.anchor(&down);
    b.finish(RigTemplateKind::Aquatic, *params)
}

fn build_reptile(params: &RigTemplateParams) -> BuildResult {
    use BoneRoleKind as R;
    let l = params.size;
    let n = params.segments.max(2);
    // Body span (root→head) .62L shared by n+1 equal segments;
    // legs drop .30L so feet land near y=0.
    let seg = 0.62 * l / (n as f32 + 1.0);
    let drop = 0.30 * l;
    let mut b = TemplateBuilder::new("reptile_rig");
    let root = b.add(
        "pelvis",
        "Pelvis",
        None,
        trs(0.0, drop, 0.0),
        R::Root,
        Side::Center,
        0,
        0,
    )?;
    b.anchor(&root);
    let mut parent = root.clone();
    let mut shoulder = root.clone();
    for i in 1..=n {
        parent = b.add(
            &format!("vertebra_{i}"),
            "Vertebra",
            Some(&parent),
            along(seg, 0.0),
            R::Vertebra,
            Side::Center,
            0,
            i,
        )?;
        if i == n.saturating_sub(1).max(1) {
            shoulder = parent.clone();
        }
    }
    let head = b.add(
        "head",
        "Head",
        Some(&parent),
        along(seg, -0.12),
        R::Head,
        Side::Center,
        0,
        0,
    )?;
    b.anchor(&head);
    // Tail behind the pelvis, two tapering segments rearward.
    let tail0 = b.add(
        "tail_0",
        "Tail",
        Some(&root),
        trs(-0.5 * seg, 0.0, PI),
        R::Tail,
        Side::Center,
        0,
        0,
    )?;
    let tail_tip = b.add(
        "tail_tip",
        "TailTip",
        Some(&tail0),
        along(0.15 * l, -0.18),
        R::Tail,
        Side::Center,
        0,
        1,
    )?;
    b.anchor(&tail_tip);
    // Two leg pairs (hind at pelvis limb 0, front at shoulder
    // limb 1). Near (Left) and far (Right) legs have equal segment
    // lengths and rotations; far legs stagger -x for a side-view
    // read — structural pairing, not a mirror pair (fixture
    // asserts lengths/rotations, not mirrored positions).
    for (limb, attach_parent, label) in [
        (0u32, root.clone(), "hind"),
        (1u32, shoulder.clone(), "front"),
    ] {
        for side in [Side::Left, Side::Right] {
            let s = side_name(side);
            let stagger = if side == Side::Left {
                0.02 * l
            } else {
                -0.03 * l
            };
            let upper = b.add(
                &format!("upper_leg_{label}_{s}"),
                "UpperLeg",
                Some(&attach_parent),
                trs(stagger, 0.0, -PI / 2.0),
                R::UpperLeg,
                side,
                limb,
                0,
            )?;
            let lower = b.add(
                &format!("lower_leg_{label}_{s}"),
                "LowerLeg",
                Some(&upper),
                along(0.16 * l, 0.0),
                R::LowerLeg,
                side,
                limb,
                1,
            )?;
            let foot = b.add(
                &format!("foot_{label}_{s}"),
                "Foot",
                Some(&lower),
                along(0.14 * l, 0.0),
                R::Foot,
                side,
                limb,
                2,
            )?;
            b.anchor(&foot);
        }
    }
    b.finish(RigTemplateKind::Reptile, *params)
}

fn build_arthropod(params: &RigTemplateParams) -> BuildResult {
    use BoneRoleKind as R;
    let h = params.size;
    let pairs = params.limb_pairs.max(1);
    let segs = params.limb_segments.max(2);
    let mut b = TemplateBuilder::new("arthropod_rig");
    let thorax = b.add(
        "thorax",
        "Thorax",
        None,
        trs(0.0, 0.0, 0.0),
        R::Root,
        Side::Center,
        0,
        0,
    )?;
    let head = b.add(
        "head",
        "Head",
        Some(&thorax),
        trs(0.0, 0.16 * h, 0.0),
        R::Head,
        Side::Center,
        0,
        0,
    )?;
    b.anchor(&head);
    let abdomen = b.add(
        "abdomen",
        "Abdomen",
        Some(&thorax),
        trs(0.0, -0.12 * h, PI),
        R::Abdomen,
        Side::Center,
        0,
        0,
    )?;
    b.anchor(&abdomen);
    // Antennae rise out/up from the head and curl inward at the tip.
    for side in [Side::Left, Side::Right] {
        let s = side_name(side);
        let base_angle = if side == Side::Left { PI - 0.9 } else { 0.9 };
        let curl = if side == Side::Left { 0.5 } else { -0.5 };
        let a0 = b.add(
            &format!("antenna_{s}_0"),
            "Antenna",
            Some(&head),
            trs(0.0, 0.03 * h, base_angle),
            R::Antenna,
            side,
            0,
            0,
        )?;
        let a1 = b.add(
            &format!("antenna_{s}_1"),
            "AntennaTip",
            Some(&a0),
            along(0.14 * h, curl),
            R::Antenna,
            side,
            0,
            1,
        )?;
        b.anchor(&a1);
    }
    // Leg pairs attach along the thorax from +.10H to -.10H;
    // segments taper (.8^j of .20H) and progressively droop.
    for i in 0..pairs {
        let attach_y = if pairs == 1 {
            0.0
        } else {
            0.10 * h - (0.20 * h) * (i as f32 / (pairs - 1) as f32)
        };
        for side in [Side::Left, Side::Right] {
            let s = side_name(side);
            let sign = if side == Side::Left { -1.0 } else { 1.0 };
            let droop = if side == Side::Left { 0.5 } else { -0.5 };
            let mut parent = thorax.clone();
            let mut tip = thorax.clone();
            for j in 0..segs {
                let len = 0.20 * h * 0.8_f32.powi(j as i32);
                let rest = if j == 0 {
                    let angle = if side == Side::Left { PI + 0.55 } else { -0.55 };
                    trs(sign * 0.07 * h, attach_y, angle)
                } else {
                    along(len, droop)
                };
                parent = b.add(
                    &format!("leg_{s}_{i}_{j}"),
                    "LegSegment",
                    Some(&parent),
                    rest,
                    R::LegSegment,
                    side,
                    i,
                    j,
                )?;
                tip = parent.clone();
            }
            b.anchor(&tip);
        }
    }
    b.finish(RigTemplateKind::Arthropod, *params)
}

fn build_mechanical(params: &RigTemplateParams) -> BuildResult {
    use BoneRoleKind as R;
    let l = params.size;
    let n = params.segments.max(1);
    let mut b = TemplateBuilder::new("mechanical_rig");
    let base = b.add(
        "base",
        "Base",
        None,
        trs(0.0, 0.0, 0.0),
        R::Root,
        Side::Center,
        0,
        0,
    )?;
    b.anchor(&base);
    // Links taper .85^i sharing .78L; rest directions sweep from
    // up-forward (1.15 rad) to down-forward (-0.75 rad) across the
    // chain — relative rotations are the differences (derived).
    let weights: Vec<f32> = (0..n).map(|i| 0.85_f32.powi(i as i32)).collect();
    let wsum: f32 = weights.iter().sum();
    let lens: Vec<f32> = weights.iter().map(|w| 0.78 * l * w / wsum).collect();
    let abs_dir = |i: u32| -> f32 {
        if n == 1 {
            1.15
        } else {
            1.15 + (-0.75 - 1.15) * (i as f32 / (n - 1) as f32)
        }
    };
    let mut parent = base.clone();
    for i in 0..n {
        let (rest, parent_ref) = if i == 0 {
            (trs(0.0, 0.10 * l, abs_dir(0)), base.clone())
        } else {
            (
                along(lens[(i - 1) as usize], abs_dir(i) - abs_dir(i - 1)),
                parent.clone(),
            )
        };
        parent = b.add(
            &format!("link_{i}"),
            "Link",
            Some(&parent_ref),
            rest,
            R::Link,
            Side::Center,
            0,
            i,
        )?;
    }
    b.anchor(&parent);
    let wrist = b.add(
        "wrist",
        "Wrist",
        Some(&parent),
        along(lens[(n - 1) as usize], -0.5),
        R::Joint,
        Side::Center,
        0,
        n,
    )?;
    let tool = b.add(
        "effector",
        "Effector",
        Some(&wrist),
        along(0.10 * l, 0.0),
        R::Effector,
        Side::Center,
        0,
        0,
    )?;
    b.anchor(&tool);
    // Gripper fingers mirror about the tool axis (local ±y).
    let up = b.add(
        "finger_left",
        "Finger",
        Some(&tool),
        trs(0.06 * l, 0.035 * l, 0.5),
        R::Finger,
        Side::Left,
        0,
        0,
    )?;
    let down = b.add(
        "finger_right",
        "Finger",
        Some(&tool),
        trs(0.06 * l, -0.035 * l, -0.5),
        R::Finger,
        Side::Right,
        0,
        0,
    )?;
    b.anchor(&up);
    b.anchor(&down);
    b.finish(RigTemplateKind::Mechanical, *params)
}

/// SplitMix64 (same family as the C09 platformer PRNG): the only
/// seed consumer is vegetation branch jitter, drawn in a fixed
/// order (one magnitude per branch pair, one per branch segment).
struct SeedRng(u64);

impl SeedRng {
    fn next_f32_unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        ((z >> 40) as f32) / (1u64 << 24) as f32
    }

    fn next_range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next_f32_unit()
    }
}

fn build_vegetation(params: &RigTemplateParams, seed: u64) -> BuildResult {
    use BoneRoleKind as R;
    let h = params.size;
    let t = params.segments.max(2);
    let pairs = params.limb_pairs;
    let trunk_seg = 0.70 * h / t as f32;
    let mut rng = SeedRng(seed ^ 0x5665_6765_7461_7469);
    let mut b = TemplateBuilder::new("vegetation_rig");
    let root = b.add(
        "trunk_0",
        "TrunkBase",
        None,
        trs(0.0, 0.0, 0.0),
        R::Trunk,
        Side::Center,
        0,
        0,
    )?;
    b.anchor(&root);
    let mut trunks = vec![root];
    let mut parent = trunks[0].clone();
    for i in 1..t {
        parent = b.add(
            &format!("trunk_{i}"),
            "Trunk",
            Some(&parent),
            trs(0.0, trunk_seg, 0.0),
            R::Trunk,
            Side::Center,
            0,
            i,
        )?;
        trunks.push(parent.clone());
    }
    b.anchor(&parent);
    // Branch pairs attach at successive trunk joints from the top
    // down (pair k at trunk level T-1-k), mirrored angles with the
    // same seed jitter magnitude per side — symmetry by construction.
    for k in 0..pairs {
        let level = (t - 1 - k) as usize;
        let attach = &trunks[level];
        let jitter0 = rng.next_range(-0.10, 0.10);
        let jitter1 = rng.next_range(-0.10, 0.10);
        let base_len = 0.17 * h * (1.0 - 0.10 * k as f32);
        for side in [Side::Left, Side::Right] {
            let s = side_name(side);
            // Right branch leaves the trunk at 35° above horizontal;
            // left mirrors about the vertical (PI - angle).
            let angle0 = 0.61 + jitter0;
            let (rest0, rel1, rel_leaf) = if side == Side::Left {
                (trs(0.0, trunk_seg, PI - angle0), -0.35 - jitter1, -0.30)
            } else {
                (trs(0.0, trunk_seg, angle0), 0.35 + jitter1, 0.30)
            };
            let seg0 = b.add(
                &format!("branch_{s}_{k}_0"),
                "Branch",
                Some(attach),
                rest0,
                R::Branch,
                side,
                k,
                0,
            )?;
            let seg1 = b.add(
                &format!("branch_{s}_{k}_1"),
                "Branch",
                Some(&seg0),
                along(base_len, rel1),
                R::Branch,
                side,
                k,
                1,
            )?;
            let leaf = b.add(
                &format!("leaf_{s}_{k}"),
                "Leaf",
                Some(&seg1),
                along(0.8 * base_len, rel_leaf),
                R::Leaf,
                side,
                k,
                2,
            )?;
            b.anchor(&leaf);
        }
    }
    b.finish(RigTemplateKind::Vegetation, *params)
}

/// Generate one rig template bundle from proportional parameters.
///
/// `size` must be finite and in `(0, 1_000_000]`; counts are
/// range-checked per template ([`validate_params`]). `seed` is
/// consumed only by vegetation (branch jitter); all other
/// templates ignore it (their C09 manifests declare
/// `seed_sensitive: false`). The returned bundle has passed
/// [`RigTemplateBundle::validate_internal`].
pub fn generate_rig_template(
    kind: RigTemplateKind,
    params: &RigTemplateParams,
    seed: u64,
) -> Result<RigTemplateBundle, RigTemplateError> {
    validate_params(kind, params)?;
    use RigTemplateKind::*;
    match kind {
        Biped => build_biped(params),
        Quadruped => build_quadruped(params),
        Serpentine => build_serpentine(params),
        Avian => build_avian(params),
        Aquatic => build_aquatic(params),
        Reptile => build_reptile(params),
        Arthropod => build_arthropod(params),
        Mechanical => build_mechanical(params),
        Vegetation => build_vegetation(params, seed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rig_ik::{IkGoal, IkStatus, solve_two_bone_ik};
    use crate::slots::evaluate_slots;

    const SEED: u64 = 7;

    fn gen_default(kind: RigTemplateKind) -> RigTemplateBundle {
        generate_rig_template(kind, &kind.default_params(), SEED).unwrap()
    }

    fn gen_with(kind: RigTemplateKind, params: RigTemplateParams, seed: u64) -> RigTemplateBundle {
        generate_rig_template(kind, &params, seed).unwrap()
    }

    fn role_count(bundle: &RigTemplateBundle, role: BoneRoleKind) -> usize {
        bundle.skeleton.bones_by_role(role).len()
    }

    fn sid(s: &str) -> StableId {
        StableId::new(s)
    }

    fn origin(bundle: &RigTemplateBundle, id: &str) -> Vec2 {
        let world = evaluate_fk(&bundle.skeleton, None).unwrap();
        world[&sid(id)].apply(Vec2::new(0.0, 0.0))
    }

    /// Invariants every fixture asserts: internal validation,
    /// expected bone count, no Generic roles, FK origins finite,
    /// slots resolve under the default skin, and every non-root
    /// bone carries a joint limit.
    fn check_common(bundle: &RigTemplateBundle, expected_bones: usize) {
        bundle.validate_internal().unwrap();
        bundle.skeleton.validate().unwrap();
        assert_eq!(
            bundle.skeleton.bones.len(),
            expected_bones,
            "{} bone count",
            bundle.skeleton.name
        );
        assert!(
            bundle
                .skeleton
                .bones
                .iter()
                .all(|b| b.role != BoneRoleKind::Generic),
            "generated bones are all classified"
        );
        let world = evaluate_fk(&bundle.skeleton, None).unwrap();
        for (id, affine) in &world {
            let p = affine.apply(Vec2::new(0.0, 0.0));
            assert!(
                p.x.is_finite() && p.y.is_finite(),
                "FK origin of {id} must be finite"
            );
        }
        let evaluation = evaluate_slots(
            &bundle.skeleton,
            None,
            &bundle.slot_rig,
            &sid(DEFAULT_SKIN_ID),
        )
        .unwrap();
        assert_eq!(evaluation.slots.len(), bundle.slot_rig.slots.len());
        assert!(
            evaluation.slots.iter().all(|s| s.visible()),
            "default skin shows every generated slot"
        );
        let root_ids: Vec<StableId> = bundle
            .skeleton
            .roots()
            .iter()
            .map(|b| b.id.clone())
            .collect();
        for bone in &bundle.skeleton.bones {
            if !root_ids.contains(&bone.id) {
                assert!(
                    bundle.joint_limits.contains_key(&bone.id),
                    "non-root bone {} ({:?}) carries a joint limit",
                    bone.id,
                    bone.role
                );
            }
        }
    }

    #[test]
    fn biped_fixture() {
        let bundle = gen_default(RigTemplateKind::Biped);
        check_common(&bundle, 17);
        use BoneRoleKind as R;
        for (role, expected) in [
            (R::Root, 1),
            (R::Spine, 1),
            (R::Chest, 1),
            (R::Neck, 1),
            (R::Head, 1),
            (R::UpperArm, 2),
            (R::Forearm, 2),
            (R::Hand, 2),
            (R::Thigh, 2),
            (R::Shin, 2),
            (R::Foot, 2),
        ] {
            assert_eq!(role_count(&bundle, role), expected, "role {role:?}");
        }
        check_mirror_symmetry(&bundle.skeleton, MirrorAxis::Vertical).unwrap();
        // Feet land at ankle height .04H mirrored about x=0.
        let h = bundle.params.size;
        let fl = origin(&bundle, "foot_left");
        let fr = origin(&bundle, "foot_right");
        assert!((fl.y - 0.04 * h).abs() < 1e-3, "foot y {fl:?}");
        assert!((fl.x + fr.x).abs() < 1e-3 && (fl.y - fr.y).abs() < 1e-3);
        // segments=4 adds two spine bones (Spine x3 + Chest).
        let tall = gen_with(
            RigTemplateKind::Biped,
            RigTemplateParams {
                segments: 4,
                ..RigTemplateKind::Biped.default_params()
            },
            SEED,
        );
        check_common(&tall, 19);
        assert_eq!(role_count(&tall, R::Spine), 3);
        // Role+side+limb query: the left hand effector.
        let hand = bundle
            .skeleton
            .bone_by_role_side_limb(R::Hand, Side::Left, 0)
            .unwrap();
        assert_eq!(hand.id, sid("hand_left"));
    }

    #[test]
    fn quadruped_fixture() {
        let bundle = gen_default(RigTemplateKind::Quadruped);
        check_common(&bundle, 21);
        use BoneRoleKind as R;
        assert_eq!(role_count(&bundle, R::Spine), 3);
        assert_eq!(role_count(&bundle, R::Paw), 4);
        assert_eq!(role_count(&bundle, R::UpperLeg), 4);
        assert_eq!(role_count(&bundle, R::LowerLeg), 4);
        assert_eq!(role_count(&bundle, R::Tail), 2);
        check_mirror_symmetry(&bundle.skeleton, MirrorAxis::Vertical).unwrap();
        // Both leg pairs reach the same paw height .05H (derived
        // front lengths), mirrored pairwise by limb_index.
        let h = bundle.params.size;
        for limb in [0u32, 1] {
            for side in [Side::Left, Side::Right] {
                let paw = bundle
                    .skeleton
                    .bone_by_role_side_limb(R::Paw, side, limb)
                    .unwrap();
                let p = origin(&bundle, paw.id.as_str());
                assert!((p.y - 0.05 * h).abs() < 1e-3, "paw {} y {}", paw.id, p.y);
            }
        }
        assert_eq!(
            bundle
                .skeleton
                .bones_by_role_side_limb(R::Paw, Side::Left, 0)
                .len(),
            1
        );
    }

    #[test]
    fn serpentine_fixture() {
        let bundle = gen_default(RigTemplateKind::Serpentine);
        check_common(&bundle, 14);
        use BoneRoleKind as R;
        assert_eq!(role_count(&bundle, R::Vertebra), 12);
        assert_eq!(role_count(&bundle, R::Head), 1);
        assert_eq!(role_count(&bundle, R::Tail), 1);
        // All bones are Center: mirror check passes vacuously and
        // the chain advances monotonically along +x with equal
        // segment lengths L/(n+1).
        check_mirror_symmetry(&bundle.skeleton, MirrorAxis::Vertical).unwrap();
        let world = evaluate_fk(&bundle.skeleton, None).unwrap();
        let xs: Vec<f32> = bundle
            .skeleton
            .bones
            .iter()
            .map(|b| world[&b.id].apply(Vec2::new(0.0, 0.0)).x)
            .collect();
        for pair in xs.windows(2) {
            assert!(pair[1] > pair[0], "chain advances: {xs:?}");
        }
        let seg = bundle.params.size / 13.0;
        assert!((xs[1] - xs[0] - seg).abs() < 1e-3);
        // Minimum count: head + 2 vertebrae + tail.
        let short = gen_with(
            RigTemplateKind::Serpentine,
            RigTemplateParams {
                segments: 2,
                ..RigTemplateKind::Serpentine.default_params()
            },
            SEED,
        );
        check_common(&short, 4);
    }

    #[test]
    fn avian_fixture() {
        let bundle = gen_default(RigTemplateKind::Avian);
        check_common(&bundle, 18);
        use BoneRoleKind as R;
        assert_eq!(role_count(&bundle, R::WingUpper), 2);
        assert_eq!(role_count(&bundle, R::WingLower), 2);
        assert_eq!(role_count(&bundle, R::WingTip), 2);
        assert_eq!(role_count(&bundle, R::Beak), 1);
        assert_eq!(role_count(&bundle, R::Foot), 2);
        assert_eq!(role_count(&bundle, R::Tail), 2);
        check_mirror_symmetry(&bundle.skeleton, MirrorAxis::Vertical).unwrap();
        // Wing tips sit below the body line (droop) and mirrored.
        let h = bundle.params.size;
        let tl = origin(&bundle, "wing_left_2");
        let tr = origin(&bundle, "wing_right_2");
        assert!((tl.x + tr.x).abs() < 1e-3 && (tl.y - tr.y).abs() < 1e-3);
        assert!(tl.y < 0.34 * h, "wing tip droops below body: {tl:?}");
        assert!(tl.x < 0.0 && tr.x > 0.0);
        // limb_segments=2 drops the WingTip role (tip is WingLower).
        let short = gen_with(
            RigTemplateKind::Avian,
            RigTemplateParams {
                limb_segments: 2,
                ..RigTemplateKind::Avian.default_params()
            },
            SEED,
        );
        check_common(&short, 16);
        assert_eq!(role_count(&short, R::WingTip), 0);
    }

    #[test]
    fn aquatic_fixture() {
        let bundle = gen_default(RigTemplateKind::Aquatic);
        check_common(&bundle, 15);
        use BoneRoleKind as R;
        assert_eq!(role_count(&bundle, R::Vertebra), 10);
        assert_eq!(role_count(&bundle, R::CaudalFin), 2);
        assert_eq!(role_count(&bundle, R::DorsalFin), 1);
        assert_eq!(role_count(&bundle, R::AnalFin), 1);
        // Caudal pair mirrors across the horizontal spine axis.
        check_mirror_symmetry(&bundle.skeleton, MirrorAxis::Horizontal).unwrap();
        // Dorsal/anal fins point in mirrored directions (their
        // origins coincide at the mid vertebra by construction).
        let world = evaluate_fk(&bundle.skeleton, None).unwrap();
        let dir = |id: &str| {
            let a = world[&sid(id)];
            let tip = a.apply(Vec2::new(1.0, 0.0));
            let base = a.apply(Vec2::new(0.0, 0.0));
            Vec2::new(tip.x - base.x, tip.y - base.y)
        };
        let dorsal = dir("dorsal_fin");
        let anal = dir("anal_fin");
        assert!(
            dorsal.y > 0.99 && anal.y < -0.99,
            "fins vertical: {dorsal:?} {anal:?}"
        );
        assert!((dorsal.x - anal.x).abs() < 1e-3);
        // Vertebrae run rearward (-x) from the head.
        assert!(origin(&bundle, "vertebra_10").x < origin(&bundle, "head").x);
    }

    #[test]
    fn reptile_fixture() {
        let bundle = gen_default(RigTemplateKind::Reptile);
        check_common(&bundle, 24);
        use BoneRoleKind as R;
        assert_eq!(role_count(&bundle, R::Vertebra), 8);
        assert_eq!(role_count(&bundle, R::Foot), 4);
        assert_eq!(role_count(&bundle, R::Tail), 2);
        assert_eq!(role_count(&bundle, R::Head), 1);
        // Structural pairing (side view): within each leg pair the
        // segment lengths and rest rotations match exactly; the
        // far leg is staggered in x, so no mirror claim is made.
        for limb in [0u32, 1] {
            for role in [R::LowerLeg, R::Foot] {
                let left = bundle
                    .skeleton
                    .bone_by_role_side_limb(role, Side::Left, limb)
                    .unwrap();
                let right = bundle
                    .skeleton
                    .bone_by_role_side_limb(role, Side::Right, limb)
                    .unwrap();
                assert_eq!(left.rest.translation, right.rest.translation);
                assert_eq!(left.rest.rotation_rad, right.rest.rotation_rad);
            }
            let lf = bundle
                .skeleton
                .bone_by_role_side_limb(R::Foot, Side::Left, limb)
                .unwrap();
            let rf = bundle
                .skeleton
                .bone_by_role_side_limb(R::Foot, Side::Right, limb)
                .unwrap();
            let lp = origin(&bundle, lf.id.as_str());
            let rp = origin(&bundle, rf.id.as_str());
            assert!(
                (lp.y - rp.y).abs() < 1e-3,
                "paired feet share ground height: {lp:?} vs {rp:?}"
            );
            assert!(
                (lp.x - rp.x).abs() > 1.0,
                "far leg staggered: {lp:?} vs {rp:?}"
            );
        }
        assert!(origin(&bundle, "tail_tip").x < origin(&bundle, "pelvis").x);
        assert!(origin(&bundle, "head").x > origin(&bundle, "pelvis").x);
    }

    #[test]
    fn arthropod_fixture() {
        let bundle = gen_default(RigTemplateKind::Arthropod);
        check_common(&bundle, 25);
        use BoneRoleKind as R;
        assert_eq!(role_count(&bundle, R::LegSegment), 18);
        assert_eq!(role_count(&bundle, R::Antenna), 4);
        assert_eq!(role_count(&bundle, R::Abdomen), 1);
        check_mirror_symmetry(&bundle.skeleton, MirrorAxis::Vertical).unwrap();
        // Leg pair 2 exists on both sides; its tip segment (found
        // by segment_index) droops below the thorax.
        let seg2 = bundle
            .skeleton
            .bones_by_role_side_limb(R::LegSegment, Side::Right, 2)
            .into_iter()
            .find(|b| b.segment_index == 2)
            .unwrap();
        assert!(origin(&bundle, seg2.id.as_str()).y < 0.0);
        // Single leg pair, two segments: 7 + 2*1*2 bones.
        let minimal = gen_with(
            RigTemplateKind::Arthropod,
            RigTemplateParams {
                limb_pairs: 1,
                limb_segments: 2,
                ..RigTemplateKind::Arthropod.default_params()
            },
            SEED,
        );
        check_common(&minimal, 11);
        check_mirror_symmetry(&minimal.skeleton, MirrorAxis::Vertical).unwrap();
    }

    #[test]
    fn mechanical_fixture() {
        let bundle = gen_default(RigTemplateKind::Mechanical);
        check_common(&bundle, 8);
        use BoneRoleKind as R;
        assert_eq!(role_count(&bundle, R::Link), 3);
        assert_eq!(role_count(&bundle, R::Joint), 1);
        assert_eq!(role_count(&bundle, R::Effector), 1);
        assert_eq!(role_count(&bundle, R::Finger), 2);
        // Fingers mirror about the TOOL axis (local frame), not a
        // global axis: equal/opposite lateral offsets and angles.
        let fl = bundle.skeleton.bone(&sid("finger_left")).unwrap();
        let fr = bundle.skeleton.bone(&sid("finger_right")).unwrap();
        assert_eq!(fl.rest.translation.x, fr.rest.translation.x);
        assert_eq!(fl.rest.translation.y, -fr.rest.translation.y);
        assert_eq!(fl.rest.rotation_rad, -fr.rest.rotation_rad);
        // Link lengths taper (strictly decreasing translations).
        let l0 = bundle
            .skeleton
            .bone(&sid("link_1"))
            .unwrap()
            .rest
            .translation
            .x;
        let l1 = bundle
            .skeleton
            .bone(&sid("link_2"))
            .unwrap()
            .rest
            .translation
            .x;
        assert!(l0 > l1 && l1 > 0.0, "taper {l0} > {l1}");
        // Single link still builds: base + link + wrist + tool + 2 fingers.
        let single = gen_with(
            RigTemplateKind::Mechanical,
            RigTemplateParams {
                segments: 1,
                ..RigTemplateKind::Mechanical.default_params()
            },
            SEED,
        );
        check_common(&single, 6);
    }

    #[test]
    fn vegetation_fixture() {
        let bundle = gen_default(RigTemplateKind::Vegetation);
        check_common(&bundle, 22);
        use BoneRoleKind as R;
        assert_eq!(role_count(&bundle, R::Trunk), 4);
        assert_eq!(role_count(&bundle, R::Branch), 12);
        assert_eq!(role_count(&bundle, R::Leaf), 6);
        check_mirror_symmetry(&bundle.skeleton, MirrorAxis::Vertical).unwrap();
        // Seed-sensitive only here: a different seed jitters branch
        // angles (skeleton differs) but keeps counts/symmetry.
        let other = gen_with(RigTemplateKind::Vegetation, bundle.params, SEED + 1);
        assert_ne!(other.skeleton, bundle.skeleton);
        check_mirror_symmetry(&other.skeleton, MirrorAxis::Vertical).unwrap();
        // No branch pairs: trunk only.
        let bare = gen_with(
            RigTemplateKind::Vegetation,
            RigTemplateParams {
                limb_pairs: 0,
                ..RigTemplateKind::Vegetation.default_params()
            },
            SEED,
        );
        check_common(&bare, 4);
    }

    #[test]
    fn determinism_all_templates() {
        for kind in RigTemplateKind::all() {
            let a = gen_default(kind);
            let b = gen_default(kind);
            assert_eq!(a, b, "{} deterministic bundle", kind.slug());
            let bytes_a = serde_json::to_vec(&a).unwrap();
            let bytes_b = serde_json::to_vec(&b).unwrap();
            assert_eq!(bytes_a, bytes_b, "{} deterministic bytes", kind.slug());
            // Roundtrip: the C09 candidate bytes deserialize back.
            let decoded: RigTemplateBundle = serde_json::from_slice(&bytes_a).unwrap();
            assert_eq!(decoded, a, "{} serde roundtrip", kind.slug());
        }
        // Seed-insensitive templates ignore the seed entirely.
        for kind in RigTemplateKind::all() {
            if kind == RigTemplateKind::Vegetation {
                continue;
            }
            let a = generate_rig_template(kind, &kind.default_params(), 1).unwrap();
            let b = generate_rig_template(kind, &kind.default_params(), 999).unwrap();
            assert_eq!(a, b, "{} ignores seed", kind.slug());
        }
    }

    #[test]
    fn extreme_sizes_keep_proportions() {
        for size in [10.0_f32, 10_000.0] {
            let bundle = gen_with(
                RigTemplateKind::Biped,
                RigTemplateParams {
                    size,
                    ..RigTemplateKind::Biped.default_params()
                },
                SEED,
            );
            check_common(&bundle, 17);
            check_mirror_symmetry(&bundle.skeleton, MirrorAxis::Vertical).unwrap();
            let ratio = origin(&bundle, "pelvis").y / size;
            assert!(
                (ratio - 0.50).abs() < 1e-4,
                "pelvis ratio {ratio} at size {size}"
            );
            let head_ratio = origin(&bundle, "head").y / size;
            assert!((head_ratio - 0.87).abs() < 1e-4, "head ratio {head_ratio}");
        }
        // Largest chain still builds and stays finite.
        let long = gen_with(
            RigTemplateKind::Serpentine,
            RigTemplateParams {
                size: 1_000_000.0,
                segments: 64,
                limb_pairs: 0,
                limb_segments: 0,
            },
            SEED,
        );
        check_common(&long, 66);
    }

    #[test]
    fn invalid_params_are_typed_errors() {
        let biped = RigTemplateKind::Biped.default_params();
        for bad_size in [0.0_f32, -5.0, f32::INFINITY] {
            let params = RigTemplateParams {
                size: bad_size,
                ..biped
            };
            let err = generate_rig_template(RigTemplateKind::Biped, &params, SEED).unwrap_err();
            assert!(
                matches!(err, RigTemplateError::InvalidSize(v) if v == bad_size),
                "size {bad_size}: {err:?}"
            );
        }
        let nan_err = generate_rig_template(
            RigTemplateKind::Biped,
            &RigTemplateParams {
                size: f32::NAN,
                ..biped
            },
            SEED,
        )
        .unwrap_err();
        assert!(matches!(nan_err, RigTemplateError::InvalidSize(v) if v.is_nan()));

        let err = generate_rig_template(
            RigTemplateKind::Serpentine,
            &RigTemplateParams {
                segments: 1,
                ..RigTemplateKind::Serpentine.default_params()
            },
            SEED,
        )
        .unwrap_err();
        assert!(matches!(
            err,
            RigTemplateError::InvalidCount {
                field: "segments",
                value: 1,
                min: 2,
                max: 64
            }
        ));

        let err = generate_rig_template(
            RigTemplateKind::Arthropod,
            &RigTemplateParams {
                limb_pairs: 0,
                ..RigTemplateKind::Arthropod.default_params()
            },
            SEED,
        )
        .unwrap_err();
        assert!(matches!(
            err,
            RigTemplateError::InvalidCount {
                field: "limb_pairs",
                value: 0,
                ..
            }
        ));

        let err = generate_rig_template(
            RigTemplateKind::Vegetation,
            &RigTemplateParams {
                segments: 2,
                limb_pairs: 3,
                ..RigTemplateKind::Vegetation.default_params()
            },
            SEED,
        )
        .unwrap_err();
        assert!(matches!(err, RigTemplateError::InvalidCombination(_)));
    }

    #[test]
    fn bundle_joint_limit_applies_via_c05_solve() {
        let bundle = gen_default(RigTemplateKind::Biped);
        let sk = &bundle.skeleton;
        let upper = sid("upper_arm_left");
        let fore = sid("forearm_left");
        let hand = sid("hand_left");
        let upper_limit = *bundle.joint_limits.get(&upper).unwrap();
        let fore_limit = *bundle.joint_limits.get(&fore).unwrap();
        // Forearm limit is the side-aware elbow range.
        assert_eq!(fore_limit.min_rel_rad, Some(-0.2));
        assert_eq!(fore_limit.max_rel_rad, Some(2.4));

        let world = evaluate_fk(sk, None).unwrap();
        let origin_of = |id: &StableId| world[id].apply(Vec2::new(0.0, 0.0));
        let (so, eo, ho) = (origin_of(&upper), origin_of(&fore), origin_of(&hand));
        let l1 = (eo.x - so.x).hypot(eo.y - so.y);
        let l2 = (ho.x - eo.x).hypot(ho.y - eo.y);
        // Target straight UP from the shoulder: the rest arm hangs
        // down (-90°), so aiming up needs a +PI root delta — past
        // the bundle's ±2.4 shoulder limit. The C05 solver must
        // clamp at the limit and report Limited.
        let target = RigPoint::new(so.x, so.y + 0.85 * (l1 + l2));
        let mut goal = IkGoal::new(upper.clone(), fore.clone(), hand.clone(), target);
        goal.root_limit = Some(upper_limit);
        goal.middle_limit = Some(fore_limit);
        let result = solve_two_bone_ik(sk, None, &goal, 1e-3).unwrap();
        assert!(
            result.clamped_bones.contains(&upper),
            "shoulder clamped by bundle limit: {:?}",
            result.clamped_bones
        );
        assert_eq!(result.status, IkStatus::Limited);
        let solved_rot = result.pose.overrides[&upper].rotation_rad.unwrap();
        let rest_rot = sk.bone(&upper).unwrap().rest.rotation_rad;
        let rel = solved_rot - rest_rot;
        let lo = upper_limit.min_rel_rad.unwrap();
        let hi = upper_limit.max_rel_rad.unwrap();
        assert!(
            rel >= lo - 1e-6 && rel <= hi + 1e-6,
            "solved rel {rel} within [{lo}, {hi}]"
        );
        // The limited pose still evaluates through FK cleanly.
        assert!(evaluate_fk(sk, Some(&result.pose)).is_ok());
    }

    #[test]
    fn mirror_checker_rejects_asymmetry() {
        let mut bundle = gen_default(RigTemplateKind::Biped);
        let hand = bundle
            .skeleton
            .bones
            .iter_mut()
            .find(|b| b.id == sid("hand_left"))
            .unwrap();
        hand.rest.translation.x += 1.0;
        let err = check_mirror_symmetry(&bundle.skeleton, MirrorAxis::Vertical).unwrap_err();
        assert!(
            matches!(err, RigTemplateError::InvalidBundle(_)),
            "got {err:?}"
        );
    }

    #[test]
    fn pre_c10_skeleton_json_loads_with_generic_roles() {
        // Serialized before C10: no role/side/index fields at all.
        let legacy = serde_json::json!({
            "format_version": 1,
            "name": "legacy",
            "bones": [{
                "id": "hips", "name": "Hips", "parent": null,
                "rest": {
                    "translation": {"x": 0.0, "y": 0.0},
                    "rotation_rad": 0.0,
                    "scale": {"x": 1.0, "y": 1.0},
                    "pivot": {"x": 0.0, "y": 0.0}
                }
            }]
        });
        let sk: Skeleton = serde_json::from_value(legacy).unwrap();
        let bone = &sk.bones[0];
        assert_eq!(bone.role, BoneRoleKind::Generic);
        assert_eq!(bone.side, Side::Center);
        assert_eq!(bone.limb_index, 0);
        assert_eq!(bone.segment_index, 0);
        sk.validate().unwrap();
    }
}
