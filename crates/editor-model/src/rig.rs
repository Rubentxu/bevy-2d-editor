//! Skeleton and production rig (TASK-210, composable-studio C04).
//!
//! The first real consumer of the C01 Rig space
//! ([`RigPoint`](crate::composition::RigPoint),
//! [`RigAttachment`](crate::composition::RigAttachment)) and of the C03
//! affine primitives ([`Affine2D`](crate::geometry::Affine2D)): a bone
//! hierarchy with rest pose, poses as per-bone overrides, and a single
//! pure forward-kinematics (FK) evaluation — rest → world and
//! pose → world — that both execution profiles consume.
//!
//! ## Model
//!
//! - [`Bone`]: stable identity ([`StableId`]), name, optional parent and
//!   a rest local transform ([`BoneLocalTransform`]). Bones live in a
//!   [`Skeleton`] (a forest: several roots are allowed). Identity is
//!   never re-minted by edits: [`Skeleton::reparent`] /
//!   [`Skeleton::set_rest`] mutate in place under the same id.
//! - [`BoneLocalTransform`]: translation and pivot in Rig space
//!   (rig units, y-up), rotation in radians (counter-clockwise, y-up)
//!   and per-axis scale — the same TRS shape as C01's `Placement` /
//!   `RigAttachment`, expressed parent-relative. The local affine is
//!   `T(translation) ∘ R(rotation) ∘ S(scale) ∘ T(−pivot)`, built from
//!   C03's [`Affine2D`] primitives, so a bone rotates/scales about its
//!   pivot point (in bone-local coordinates) instead of always about
//!   its origin. Shear is intentionally absent: TRS + pivot covers the
//!   rig contract without a general-affine authoring cost (see
//!   [`BoneLocalTransform::to_placement`] for the equivalent C01
//!   `Placement` whose translation absorbs the pivot term).
//! - [`Pose`]: named per-bone overrides
//!   ([`BoneOverride`], every field optional). A pose never copies the
//!   skeleton: bones without an override keep their rest transform.
//!
//! ## FK: one evaluation, every profile
//!
//! [`evaluate_fk`] / [`evaluate_fk_with_root`] resolve each bone's
//! parent chain (memoized, cycle-checked) and compose
//! `world(bone) = world(parent) ∘ local(bone)` with [`Affine2D`]
//! composition — the exact mapping `Placement::to_world` applies to
//! points, generalized to a chain. This pure function is *the*
//! evaluation: headless consumers call it directly, and the preview
//! integration (`editor-bevy::rig`) spawns one Bevy entity per bone
//! whose local `Transform` is the same effective local transform, so
//! Bevy's native hierarchy propagation reproduces these world matrices
//! instead of a second scene engine re-implementing FK. Equivalence
//! between the two paths is asserted by
//! `editor-bevy --test rig_fk` (tolerance declared there).
//!
//! ## Validation (fail loud, never guess)
//!
//! [`Skeleton::validate`] rejects duplicate ids, parents that name no
//! bone, hierarchy **cycles** ([`RigError::Cycle`] with the offending
//! chain), non-finite or zero-scale transforms, and unsupported format
//! versions. Mutating APIs ([`Skeleton::add_bone`],
//! [`Skeleton::reparent`], [`Skeleton::set_rest`]) validate before
//! committing, so a rejected edit leaves the skeleton untouched. FK
//! evaluation re-validates, so even a hand-built literal skeleton with
//! a cycle errors instead of looping.
//!
//! ## Format and surface parity
//!
//! [`Skeleton`] / [`Pose`] are serde-serializable under
//! [`SKELETON_FORMAT_VERSION`]; roundtrip is fixture-tested. No
//! SDK/GUI/DSL/CLI/MCP/WebMCP/Code Mode op is wired in this slice —
//! those surfaces are **NOT_RUN** (declared, not silently passed):
//! the human Rig Studio is C12/TASK-218, and until it consumes this
//! model there is no surface to expose parity *through*. The shared
//! contract (typed model + pure FK + Bevy spawn seam) is what every
//! later surface converts through, mirroring the stance C01/C03 took.
//!
//! ## Out of scope (declared limits, owned by sister tasks)
//!
//! - IK (C05): FK gives joint world positions/affines; inverse solving
//!   is C05's layer on top of [`evaluate_fk`] results.
//! - Slots, attachments-to-bones and skins (C06): a slot will anchor
//!   to a bone's world affine from this module and compose its C01
//!   [`RigAttachment`](crate::composition::RigAttachment) through it;
//!   no slot/skin type is defined here.
//! - Mesh skinning (C06/C07) and clips/animation (C07): poses here are
//!   static overrides; time curves are C07's.
//! - Persisting a rig inside `SceneDocument`: the Bevy seam is
//!   `editor-bevy::rig::spawn_rig`; document-schema wiring is NOT_RUN.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

use crate::composition::{Placement, RigPoint};
use crate::document::Vec2;
use crate::geometry::Affine2D;
use crate::ids::StableId;

/// Current serialized format version for [`Skeleton`] / [`Pose`].
/// Bump only on a breaking shape change; [`Skeleton::validate`]
/// rejects any other version explicitly.
pub const SKELETON_FORMAT_VERSION: u32 = 1;

fn default_format_version() -> u32 {
    SKELETON_FORMAT_VERSION
}

/// Errors returned by rig construction, editing, validation and FK
/// evaluation. Every variant is loud: nothing is clamped, reparented
/// silently, or evaluated through a cycle.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum RigError {
    /// Two bones share one [`StableId`].
    #[error("duplicate bone id: {0}")]
    DuplicateBone(StableId),
    /// A bone, parent or pose override names an id no bone in the
    /// skeleton carries.
    #[error("unknown bone: {0}")]
    UnknownBone(StableId),
    /// A bone's `parent` names a bone that does not exist.
    #[error("bone {bone} references unknown parent {parent}")]
    UnknownParent {
        /// Bone carrying the dangling parent reference.
        bone: StableId,
        /// The missing parent id.
        parent: StableId,
    },
    /// The parent chain loops. The vector is the walked chain in
    /// order, ending where the repetition was detected.
    #[error("rig hierarchy cycle: {}", cycle_names(.0))]
    Cycle(Vec<StableId>),
    /// A rest/override transform is non-finite or has a zero scale
    /// component (no inverse, no meaningful world affine).
    #[error("invalid bone transform: {0}")]
    InvalidTransform(String),
    /// The serialized skeleton declares a format version this build
    /// does not understand.
    #[error("unsupported skeleton format version: {0} (expected {SKELETON_FORMAT_VERSION})")]
    UnsupportedVersion(u32),
}

fn cycle_names(chain: &[StableId]) -> String {
    chain
        .iter()
        .map(|id| id.as_str())
        .collect::<Vec<_>>()
        .join(" -> ")
}

/// A bone's local transform relative to its parent bone (or to the rig
/// origin for a root bone), in Rig space: rig units, y-up.
///
/// Local affine (bone-local point → parent space):
/// `T(translation) ∘ R(rotation_rad) ∘ S(scale) ∘ T(−pivot)`.
/// `translation` is where the bone's pivot sits in parent space;
/// `pivot` is the pivot's position in bone-local coordinates, so
/// rotation/scale act about the pivot. With the default pivot `(0,0)`
/// this is exactly the C01 `Placement` affine, parent-relative.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoneLocalTransform {
    /// Pivot position in parent-bone space (rig units, y-up).
    pub translation: RigPoint,
    /// Rotation around z in radians, counter-clockwise in y-up space.
    pub rotation_rad: f32,
    /// Per-axis scale from bone-local rig units to parent rig units
    /// (may mirror; zero/non-finite is rejected by validation).
    pub scale: Vec2,
    /// Pivot position in bone-local coordinates (rig units, y-up).
    /// Rotation and scale are about this point.
    pub pivot: RigPoint,
}

impl Default for BoneLocalTransform {
    fn default() -> Self {
        Self::identity()
    }
}

impl BoneLocalTransform {
    /// Identity local transform: at the parent origin, unrotated,
    /// unit scale, pivot at the bone origin.
    pub fn identity() -> Self {
        Self {
            translation: RigPoint::new(0.0, 0.0),
            rotation_rad: 0.0,
            scale: Vec2::new(1.0, 1.0),
            pivot: RigPoint::new(0.0, 0.0),
        }
    }

    /// Validate: every component finite, both scale components non-zero.
    pub fn validate(&self) -> Result<(), RigError> {
        let bad = |m: &str| RigError::InvalidTransform(m.to_string());
        if !self.translation.x.is_finite() || !self.translation.y.is_finite() {
            return Err(bad("translation must be finite"));
        }
        if !self.rotation_rad.is_finite() {
            return Err(bad("rotation_rad must be finite"));
        }
        if !self.scale.x.is_finite()
            || !self.scale.y.is_finite()
            || self.scale.x == 0.0
            || self.scale.y == 0.0
        {
            return Err(bad("scale components must be finite and non-zero"));
        }
        if !self.pivot.x.is_finite() || !self.pivot.y.is_finite() {
            return Err(bad("pivot must be finite"));
        }
        Ok(())
    }

    /// The local affine (C03 [`Affine2D`]): `T ∘ R ∘ S ∘ T(−pivot)`,
    /// composed with the shared primitives — never a private matrix
    /// formula, so FK and geometry agree by construction.
    pub fn to_affine(&self) -> Affine2D {
        Affine2D::translation(Vec2::new(self.translation.x, self.translation.y))
            .compose(&Affine2D::rotation_rad(self.rotation_rad))
            .compose(&Affine2D::scale(self.scale))
            .compose(&Affine2D::translation(Vec2::new(
                -self.pivot.x,
                -self.pivot.y,
            )))
    }

    /// The equivalent C01 [`Placement`]: same rotation/scale, with the
    /// translation adjusted (`t − R·S·pivot`) so that
    /// `Affine2D::from_placement(&placement)` equals
    /// [`BoneLocalTransform::to_affine`] and `placement.to_world`
    /// places bone-local points exactly where FK puts them. This is
    /// also the local shape the Bevy spawn seam writes into a
    /// `Transform` (translation/rotation/scale, no shear term).
    pub fn to_placement(&self) -> Placement {
        let (sin, cos) = crate::det_math::sin_cos(self.rotation_rad);
        let sx = self.scale.x * self.pivot.x;
        let sy = self.scale.y * self.pivot.y;
        Placement {
            translation: Vec2::new(
                self.translation.x - (cos * sx - sin * sy),
                self.translation.y - (sin * sx + cos * sy),
            ),
            rotation_rad: self.rotation_rad,
            scale: self.scale,
        }
    }
}

/// Lateral side of a bone within a bilaterally-symmetric rig
/// (TASK-216, C10): `Center` marks midline bones (spine, head,
/// chain vertebrae); `Left`/`Right` mark mirrored pairs. Templates
/// whose symmetry axis is horizontal (e.g. aquatic fins) still use
/// `Left`/`Right` for the mirrored pair so role+side queries stay
/// uniform — see `rig_templates` for the per-template convention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// Midline bone (no lateral counterpart).
    #[default]
    Center,
    /// Left member of a mirrored pair.
    Left,
    /// Right member of a mirrored pair.
    Right,
}

impl Side {
    /// The mirrored counterpart (`Center` mirrors to itself).
    pub fn opposite(&self) -> Side {
        match self {
            Side::Center => Side::Center,
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
}

/// Semantic (anatomical/mechanical) role of a bone (TASK-216, C10).
///
/// The role vocabulary is what rig templates
/// ([`crate::rig_templates`]) stamp on every generated bone and what
/// later consumers (C11 motion generators, C13 procedural blueprints,
/// C12 Rig Studio) query by — e.g. "the left hand effector" is
/// `Hand` + [`Side::Left`]. Bones authored before C10 (or by hand)
/// carry [`BoneRoleKind::Generic`] via the serde default, so old
/// serialized skeletons load unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoneRoleKind {
    /// Unclassified bone (pre-C10 or hand-authored default).
    #[default]
    Generic,
    /// Primary root of the rig (pelvis/base/mount point).
    Root,
    /// Torso spine segment.
    Spine,
    /// Upper torso / chest segment.
    Chest,
    /// Neck segment.
    Neck,
    /// Head segment.
    Head,
    /// Avian beak segment (child of the head).
    Beak,
    /// Upper arm segment (shoulder → elbow).
    UpperArm,
    /// Forearm segment (elbow → wrist).
    Forearm,
    /// Hand: arm end effector.
    Hand,
    /// Thigh segment (hip → knee).
    Thigh,
    /// Shin segment (knee → ankle).
    Shin,
    /// Foot: leg end effector.
    Foot,
    /// Upper leg segment of a quadruped/reptile limb.
    UpperLeg,
    /// Lower leg segment of a quadruped/reptile limb.
    LowerLeg,
    /// Paw: quadruped leg end effector.
    Paw,
    /// First wing segment (shoulder → wrist).
    WingUpper,
    /// Second wing segment.
    WingLower,
    /// Wing tip segment (third and following segments).
    WingTip,
    /// Repeated body-chain segment (serpentine/aquatic/reptile).
    Vertebra,
    /// Tail segment (first); further tail segs reuse it with an
    /// increasing `segment_index`.
    Tail,
    /// Dorsal (top) fin of an aquatic rig.
    DorsalFin,
    /// Anal (ventral) fin of an aquatic rig.
    AnalFin,
    /// Caudal (tail) fin lobe of an aquatic rig.
    CaudalFin,
    /// Arthropod rear body segment.
    Abdomen,
    /// Arthropod feeler segment; the last segment is the tip.
    Antenna,
    /// One segment of an arthropod leg (`limb_index` = leg pair,
    /// `segment_index` = position along the leg).
    LegSegment,
    /// Mechanical pivot joint (wrist class).
    Joint,
    /// Mechanical rigid link between joints; the bone itself sits at
    /// its proximal joint, so its rotation limit is the joint limit.
    Link,
    /// Mechanical tool/end effector.
    Effector,
    /// Mechanical gripper finger (mirrored pair).
    Finger,
    /// Vegetation trunk segment (`segment_index` = height level).
    Trunk,
    /// Vegetation branch segment (`segment_index` = along branch).
    Branch,
    /// Vegetation branch tip (leaf carrier).
    Leaf,
}

/// One bone of a [`Skeleton`]: identity, name, parent link and rest
/// local transform. `parent: None` marks a root bone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bone {
    /// Stable identity of the bone (the only bone id; edits never mint).
    pub id: StableId,
    /// Human-readable bone name (display only; never used as a key).
    pub name: String,
    /// Parent bone, or `None` for a root.
    pub parent: Option<StableId>,
    /// Rest local transform relative to the parent bone.
    pub rest: BoneLocalTransform,
    /// Semantic role (C10/TASK-216). Defaults to
    /// [`BoneRoleKind::Generic`] for bones serialized before C10.
    #[serde(default, skip_serializing_if = "is_generic_role")]
    pub role: BoneRoleKind,
    /// Lateral side within a mirrored pair (C10/TASK-216).
    #[serde(default, skip_serializing_if = "is_center_side")]
    pub side: Side,
    /// Which lateral limb pair this bone belongs to (0-based; 0 is
    /// the only/first pair). Distinguishes e.g. arthropod leg pairs
    /// and quadruped front/hind leg pairs sharing a role+side.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub limb_index: u32,
    /// Position along a repeated chain (vertebrae, leg/branch
    /// segments; 0-based from the chain root).
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub segment_index: u32,
}

fn is_generic_role(role: &BoneRoleKind) -> bool {
    *role == BoneRoleKind::Generic
}

fn is_center_side(side: &Side) -> bool {
    *side == Side::Center
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

impl Bone {
    /// A bone under `parent` (pass `None` for a root) with the given
    /// rest transform. The bone starts unclassified
    /// ([`BoneRoleKind::Generic`], [`Side::Center`]); use
    /// [`Bone::with_semantics`] to stamp a template role.
    pub fn new(
        id: StableId,
        name: impl Into<String>,
        parent: Option<StableId>,
        rest: BoneLocalTransform,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            parent,
            rest,
            role: BoneRoleKind::Generic,
            side: Side::Center,
            limb_index: 0,
            segment_index: 0,
        }
    }

    /// A root bone (`parent: None`).
    pub fn root(id: StableId, name: impl Into<String>, rest: BoneLocalTransform) -> Self {
        Self::new(id, name, None, rest)
    }

    /// A bone with its C10 semantic classification stamped: role,
    /// side, limb pair index and chain segment index (see the field
    /// docs). This is the constructor rig templates build with.
    pub fn with_semantics(
        id: StableId,
        name: impl Into<String>,
        parent: Option<StableId>,
        rest: BoneLocalTransform,
        role: BoneRoleKind,
        side: Side,
        limb_index: u32,
        segment_index: u32,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            parent,
            rest,
            role,
            side,
            limb_index,
            segment_index,
        }
    }

    /// Restamp the semantic classification in place (authoring edits;
    /// identity and hierarchy are untouched).
    pub fn set_semantics(
        &mut self,
        role: BoneRoleKind,
        side: Side,
        limb_index: u32,
        segment_index: u32,
    ) {
        self.role = role;
        self.side = side;
        self.limb_index = limb_index;
        self.segment_index = segment_index;
    }
}

/// A versioned, serializable bone hierarchy with rest poses.
///
/// Bones are stored in authoring order; lookups build an index on
/// demand (rigs are small and evaluation is already O(n·depth) at
/// worst — no persisted index to keep in sync). A skeleton is a
/// forest: any bone may be a root.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Skeleton {
    /// Serialized format version ([`SKELETON_FORMAT_VERSION`]).
    #[serde(default = "default_format_version")]
    pub format_version: u32,
    /// Human-readable skeleton name.
    pub name: String,
    /// All bones, in authoring order.
    pub bones: Vec<Bone>,
}

impl Skeleton {
    /// An empty skeleton at the current format version.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            format_version: SKELETON_FORMAT_VERSION,
            name: name.into(),
            bones: Vec::new(),
        }
    }

    /// The bone with this id, if present.
    pub fn bone(&self, id: &StableId) -> Option<&Bone> {
        self.bones.iter().find(|b| &b.id == id)
    }

    /// Root bones (`parent: None`), in authoring order.
    pub fn roots(&self) -> Vec<&Bone> {
        self.bones.iter().filter(|b| b.parent.is_none()).collect()
    }

    /// Direct children of `id`, in authoring order. Empty when `id`
    /// is unknown or childless (read-only query; [`Skeleton::validate`]
    /// is the loud path for dangling references).
    pub fn children_of(&self, id: &StableId) -> Vec<&Bone> {
        self.bones
            .iter()
            .filter(|b| b.parent.as_ref() == Some(id))
            .collect()
    }

    /// Bones carrying `role` (C10 semantic query), in authoring order.
    pub fn bones_by_role(&self, role: BoneRoleKind) -> Vec<&Bone> {
        self.bones.iter().filter(|b| b.role == role).collect()
    }

    /// Bones carrying `role` on `side`, in authoring order — e.g.
    /// the left hand effector is `Hand` + [`Side::Left`].
    pub fn bones_by_role_side(&self, role: BoneRoleKind, side: Side) -> Vec<&Bone> {
        self.bones
            .iter()
            .filter(|b| b.role == role && b.side == side)
            .collect()
    }

    /// Bones carrying `role` + `side` + `limb_index`, in authoring
    /// order — distinguishes limb pairs sharing a role+side (e.g.
    /// arthropod leg pair 2, quadruped hind legs).
    pub fn bones_by_role_side_limb(
        &self,
        role: BoneRoleKind,
        side: Side,
        limb_index: u32,
    ) -> Vec<&Bone> {
        self.bones
            .iter()
            .filter(|b| b.role == role && b.side == side && b.limb_index == limb_index)
            .collect()
    }

    /// The first bone (authoring order) with `role` + `side` +
    /// `limb_index`, if any. For chains use
    /// [`Skeleton::bones_by_role_side_limb`] and pick by
    /// `segment_index`, or filter the result — segment position is
    /// data on the bone, not part of this lookup.
    pub fn bone_by_role_side_limb(
        &self,
        role: BoneRoleKind,
        side: Side,
        limb_index: u32,
    ) -> Option<&Bone> {
        self.bones_by_role_side_limb(role, side, limb_index)
            .into_iter()
            .next()
    }

    /// Validate the whole hierarchy: format version, unique ids,
    /// existing parents, no cycles, valid rest transforms. This is
    /// the gate FK evaluation and the Bevy spawn seam run before
    /// trusting a skeleton (including literal/hand-deserialized ones).
    pub fn validate(&self) -> Result<(), RigError> {
        if self.format_version != SKELETON_FORMAT_VERSION {
            return Err(RigError::UnsupportedVersion(self.format_version));
        }
        let mut seen: BTreeSet<&StableId> = BTreeSet::new();
        for bone in &self.bones {
            if !seen.insert(&bone.id) {
                return Err(RigError::DuplicateBone(bone.id.clone()));
            }
            bone.rest.validate()?;
        }
        for bone in &self.bones {
            if let Some(parent) = &bone.parent {
                if self.bone(parent).is_none() {
                    return Err(RigError::UnknownParent {
                        bone: bone.id.clone(),
                        parent: parent.clone(),
                    });
                }
            }
        }
        // Cycle check: walk each bone's parent chain; a repeated id
        // in one walk is a cycle. O(n·depth), rigs are small.
        for bone in &self.bones {
            let mut chain: Vec<StableId> = vec![bone.id.clone()];
            let mut current = bone.parent.clone();
            while let Some(parent_id) = current {
                if chain.contains(&parent_id) {
                    chain.push(parent_id);
                    return Err(RigError::Cycle(chain));
                }
                chain.push(parent_id.clone());
                // Parent existence was checked above, so this lookup
                // cannot miss; stay total without unwrapping anyway.
                current = self.bone(&parent_id).and_then(|p| p.parent.clone());
            }
        }
        Ok(())
    }

    /// Append a bone. Rejects duplicate ids, unknown parents and
    /// invalid rest transforms; on rejection the skeleton is unchanged.
    pub fn add_bone(&mut self, bone: Bone) -> Result<(), RigError> {
        bone.rest.validate()?;
        if self.bone(&bone.id).is_some() {
            return Err(RigError::DuplicateBone(bone.id));
        }
        if let Some(parent) = &bone.parent {
            if self.bone(parent).is_none() {
                return Err(RigError::UnknownParent {
                    bone: bone.id.clone(),
                    parent: parent.clone(),
                });
            }
        }
        self.bones.push(bone);
        Ok(())
    }

    /// Move `id` under `new_parent` (`None` = make it a root).
    /// Rejects — leaving the skeleton untouched — unknown ids and any
    /// reparenting that would create a cycle (self-parenting, or
    /// parenting a bone under one of its own descendants).
    pub fn reparent(
        &mut self,
        id: &StableId,
        new_parent: Option<StableId>,
    ) -> Result<(), RigError> {
        if self.bone(id).is_none() {
            return Err(RigError::UnknownBone(id.clone()));
        }
        if let Some(parent) = &new_parent {
            if self.bone(parent).is_none() {
                return Err(RigError::UnknownBone(parent.clone()));
            }
            // Cycle iff `id` is on the new parent's ancestor chain
            // (including the new parent itself).
            let mut chain: Vec<StableId> = vec![id.clone()];
            let mut current = Some(parent.clone());
            while let Some(pid) = current {
                if pid == *id {
                    chain.push(pid);
                    return Err(RigError::Cycle(chain));
                }
                chain.push(pid.clone());
                current = self.bone(&pid).and_then(|p| p.parent.clone());
            }
        }
        let bone = self.bones.iter_mut().find(|b| &b.id == id).unwrap();
        let previous = bone.parent.clone();
        bone.parent = new_parent;
        // Full re-validation guards against pre-existing damage in a
        // hand-built skeleton; roll back rather than commit a cycle.
        if let Err(e) = self.validate() {
            self.bones.iter_mut().find(|b| &b.id == id).unwrap().parent = previous;
            return Err(e);
        }
        Ok(())
    }

    /// Replace a bone's rest transform. Rejects unknown ids and
    /// invalid transforms, leaving the previous rest pose untouched.
    pub fn set_rest(&mut self, id: &StableId, rest: BoneLocalTransform) -> Result<(), RigError> {
        rest.validate()?;
        let bone = self
            .bones
            .iter_mut()
            .find(|b| &b.id == id)
            .ok_or_else(|| RigError::UnknownBone(id.clone()))?;
        bone.rest = rest;
        Ok(())
    }

    /// The effective local transform of a bone: its rest transform
    /// with the pose's override fields (when a pose is given and
    /// carries an entry for this bone) applied field-wise. This is
    /// the shared input both FK and the Bevy spawn/update seam use.
    pub fn effective_local(
        &self,
        id: &StableId,
        pose: Option<&Pose>,
    ) -> Result<BoneLocalTransform, RigError> {
        let bone = self
            .bone(id)
            .ok_or_else(|| RigError::UnknownBone(id.clone()))?;
        let mut local = bone.rest;
        if let Some(pose) = pose {
            if let Some(ov) = pose.overrides.get(id) {
                if let Some(t) = ov.translation {
                    local.translation = t;
                }
                if let Some(r) = ov.rotation_rad {
                    local.rotation_rad = r;
                }
                if let Some(s) = ov.scale {
                    local.scale = s;
                }
                if let Some(p) = ov.pivot {
                    local.pivot = p;
                }
            }
        }
        local.validate()?;
        Ok(local)
    }
}

/// Per-bone pose override: every field optional, absent fields keep
/// the bone's rest value (see [`Skeleton::effective_local`]).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct BoneOverride {
    /// Override translation (parent space, rig units, y-up).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation: Option<RigPoint>,
    /// Override rotation around z, radians counter-clockwise (y-up).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation_rad: Option<f32>,
    /// Override per-axis scale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<Vec2>,
    /// Override pivot (bone-local rig units, y-up).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pivot: Option<RigPoint>,
}

impl BoneOverride {
    /// An override that only changes the rotation.
    pub fn rotation(rotation_rad: f32) -> Self {
        Self {
            rotation_rad: Some(rotation_rad),
            ..Self::default()
        }
    }

    /// An override that only changes the translation.
    pub fn translation(translation: RigPoint) -> Self {
        Self {
            translation: Some(translation),
            ..Self::default()
        }
    }

    /// An override that only changes the scale.
    pub fn scale(scale: Vec2) -> Self {
        Self {
            scale: Some(scale),
            ..Self::default()
        }
    }

    /// Validate the present fields (finite; scale non-zero). Validity
    /// of the *merged* transform is checked by
    /// [`Skeleton::effective_local`].
    pub fn validate(&self) -> Result<(), RigError> {
        let bad = |m: &str| RigError::InvalidTransform(m.to_string());
        if let Some(t) = self.translation {
            if !t.x.is_finite() || !t.y.is_finite() {
                return Err(bad("override translation must be finite"));
            }
        }
        if let Some(r) = self.rotation_rad {
            if !r.is_finite() {
                return Err(bad("override rotation_rad must be finite"));
            }
        }
        if let Some(s) = self.scale {
            if !s.x.is_finite() || !s.y.is_finite() || s.x == 0.0 || s.y == 0.0 {
                return Err(bad("override scale components must be finite and non-zero"));
            }
        }
        if let Some(p) = self.pivot {
            if !p.x.is_finite() || !p.y.is_finite() {
                return Err(bad("override pivot must be finite"));
            }
        }
        Ok(())
    }
}

/// A named pose: per-bone overrides over a skeleton's rest pose.
/// Serialized under [`SKELETON_FORMAT_VERSION`] together with the
/// skeleton it targets (the pose itself carries no version field;
/// [`Pose::validate_against`] is its gate).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    /// Human-readable pose name.
    pub name: String,
    /// Overrides keyed by bone id. Bones without an entry keep rest.
    pub overrides: BTreeMap<StableId, BoneOverride>,
}

impl Pose {
    /// An empty pose (evaluates exactly like the rest pose).
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            overrides: BTreeMap::new(),
        }
    }

    /// Set (replace) the override for one bone.
    pub fn set_override(&mut self, bone: StableId, ov: BoneOverride) -> &mut Self {
        self.overrides.insert(bone, ov);
        self
    }

    /// Convenience: override only a bone's rotation (radians, y-up CCW).
    pub fn set_rotation(&mut self, bone: StableId, rotation_rad: f32) -> &mut Self {
        self.set_override(bone, BoneOverride::rotation(rotation_rad))
    }

    /// Convenience: override only a bone's translation (parent space).
    pub fn set_translation(&mut self, bone: StableId, translation: RigPoint) -> &mut Self {
        self.set_override(bone, BoneOverride::translation(translation))
    }

    /// Convenience: override only a bone's scale.
    pub fn set_scale(&mut self, bone: StableId, scale: Vec2) -> &mut Self {
        self.set_override(bone, BoneOverride::scale(scale))
    }

    /// Validate against a skeleton: every override must name an
    /// existing bone and carry valid field values. FK evaluation and
    /// the Bevy seam run this before applying anything.
    pub fn validate_against(&self, skeleton: &Skeleton) -> Result<(), RigError> {
        for (id, ov) in &self.overrides {
            if skeleton.bone(id).is_none() {
                return Err(RigError::UnknownBone(id.clone()));
            }
            ov.validate()?;
        }
        Ok(())
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Forward kinematics: the one evaluation every profile consumes
// ─────────────────────────────────────────────────────────────────────────

/// Evaluate FK for every bone: the bone-local → world affine per bone
/// (rig origin as world origin), rest pose when `pose` is `None`.
///
/// `world(bone) = world(parent) ∘ effective_local(bone)`, composed
/// with C03 [`Affine2D`] composition. The result is keyed by bone id
/// in authoring-independent (sorted) order. Applying a bone's affine
/// to a bone-local point (or to `(0, 0)`, resp. its pivot) gives the
/// world placement of that point — the joint positions IK (C05) and
/// slot anchors (C06) will consume.
///
/// Errors: the skeleton fails [`Skeleton::validate`] (duplicates,
/// dangling parents, cycles, invalid transforms, bad version) or the
/// pose fails [`Pose::validate_against`]. A cyclic hand-built skeleton
/// errors here instead of looping forever.
pub fn evaluate_fk(
    skeleton: &Skeleton,
    pose: Option<&Pose>,
) -> Result<BTreeMap<StableId, Affine2D>, RigError> {
    evaluate_fk_with_root(skeleton, pose, &Affine2D::identity())
}

/// [`evaluate_fk`] with an explicit rig-root affine prepended
/// (`world(bone) = root ∘ world-parent-chain(bone)`): the pure
/// counterpart of moving the Bevy rig root entity, and the form a
/// placement into world space takes (`Affine2D::from_placement` of a
/// C01 `Placement` is a typical root).
pub fn evaluate_fk_with_root(
    skeleton: &Skeleton,
    pose: Option<&Pose>,
    root: &Affine2D,
) -> Result<BTreeMap<StableId, Affine2D>, RigError> {
    skeleton.validate()?;
    if let Some(pose) = pose {
        pose.validate_against(skeleton)?;
    }
    let mut memo: BTreeMap<StableId, Affine2D> = BTreeMap::new();
    let mut visiting: BTreeSet<StableId> = BTreeSet::new();
    for bone in &skeleton.bones {
        eval_bone(&bone.id, skeleton, pose, root, &mut memo, &mut visiting)?;
    }
    Ok(memo)
}

fn eval_bone(
    id: &StableId,
    skeleton: &Skeleton,
    pose: Option<&Pose>,
    root: &Affine2D,
    memo: &mut BTreeMap<StableId, Affine2D>,
    visiting: &mut BTreeSet<StableId>,
) -> Result<Affine2D, RigError> {
    if let Some(world) = memo.get(id) {
        return Ok(*world);
    }
    // Unreachable after validate(), but keep evaluation total: a
    // cycle reaching here is an error, never an infinite recursion.
    if !visiting.insert(id.clone()) {
        return Err(RigError::Cycle(vec![id.clone()]));
    }
    let bone = skeleton
        .bone(id)
        .ok_or_else(|| RigError::UnknownBone(id.clone()))?;
    let parent_world = match &bone.parent {
        Some(parent) => eval_bone(parent, skeleton, pose, root, memo, visiting)?,
        None => *root,
    };
    let local = skeleton.effective_local(id, pose)?;
    let world = parent_world.compose(&local.to_affine());
    visiting.remove(id);
    memo.insert(id.clone(), world);
    Ok(world)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

    fn sid(s: &str) -> StableId {
        StableId::new(s)
    }

    fn trs(x: f32, y: f32, rot: f32, sx: f32, sy: f32) -> BoneLocalTransform {
        BoneLocalTransform {
            translation: RigPoint::new(x, y),
            rotation_rad: rot,
            scale: Vec2::new(sx, sy),
            pivot: RigPoint::new(0.0, 0.0),
        }
    }

    /// hips -(10,0),90°-> thigh -(10,0),45°-> shin (scale 2,0.5).
    fn chain() -> Skeleton {
        let mut sk = Skeleton::new("hero");
        sk.add_bone(Bone::root(
            sid("hips"),
            "Hips",
            trs(100.0, 0.0, 0.0, 1.0, 1.0),
        ))
        .unwrap();
        sk.add_bone(Bone::new(
            sid("thigh"),
            "Thigh",
            Some(sid("hips")),
            trs(10.0, 0.0, FRAC_PI_2, 1.0, 1.0),
        ))
        .unwrap();
        sk.add_bone(Bone::new(
            sid("shin"),
            "Shin",
            Some(sid("thigh")),
            trs(10.0, 0.0, FRAC_PI_4, 2.0, 0.5),
        ))
        .unwrap();
        sk
    }

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() <= 1e-4
    }

    #[test]
    fn fk_chain_known_values_90_and_45_degrees() {
        let sk = chain();
        let world = evaluate_fk(&sk, None).unwrap();
        let origin = |id: &str| world[&sid(id)].apply(Vec2::new(0.0, 0.0));

        let hips = origin("hips");
        assert!(
            approx(hips.x, 100.0) && approx(hips.y, 0.0),
            "hips {hips:?}"
        );
        let thigh = origin("thigh");
        assert!(
            approx(thigh.x, 110.0) && approx(thigh.y, 0.0),
            "thigh {thigh:?}"
        );
        // Thigh's +x axis points along world +y after its 90° rest
        // rotation, so the shin joint lands 10 units above the thigh.
        let shin = origin("shin");
        assert!(
            approx(shin.x, 110.0) && approx(shin.y, 10.0),
            "shin {shin:?}"
        );

        // Shin world linear = R(90+45) * S(2, 0.5).
        let m = world[&sid("shin")];
        let c = -crate::det_math::cos(FRAC_PI_4); // cos(135°) = -√2/2
        let s = crate::det_math::sin(FRAC_PI_4); // sin(135°) = +√2/2
        assert!(approx(m.a, c * 2.0), "a {} vs {}", m.a, c * 2.0);
        assert!(approx(m.b, s * 2.0), "b {} vs {}", m.b, s * 2.0);
        assert!(approx(m.c, -s * 0.5), "c {} vs {}", m.c, -s * 0.5);
        assert!(approx(m.d, c * 0.5), "d {} vs {}", m.d, c * 0.5);
        assert!(approx(m.e, 110.0) && approx(m.f, 10.0));

        // Thigh world rotation is exactly its 90° (a≈0, b≈1, c≈-1, d≈0).
        let t = world[&sid("thigh")];
        assert!(approx(t.a, 0.0) && approx(t.b, 1.0) && approx(t.c, -1.0) && approx(t.d, 0.0));
    }

    #[test]
    fn fk_parent_scale_scales_child_translation() {
        let mut sk = Skeleton::new("scaled");
        sk.add_bone(Bone::root(
            sid("root"),
            "Root",
            trs(0.0, 0.0, 0.0, 2.0, 3.0),
        ))
        .unwrap();
        sk.add_bone(Bone::new(
            sid("tip"),
            "Tip",
            Some(sid("root")),
            trs(5.0, 4.0, 0.0, 1.0, 1.0),
        ))
        .unwrap();
        let world = evaluate_fk(&sk, None).unwrap();
        let tip = world[&sid("tip")].apply(Vec2::new(0.0, 0.0));
        assert!(approx(tip.x, 10.0) && approx(tip.y, 12.0), "tip {tip:?}");
    }

    #[test]
    fn fk_pivot_rotates_about_pivot_not_origin() {
        // Child pivot at local (10, 0); rotating 90° about it keeps the
        // pivot point fixed in parent space at the translation point.
        let mut sk = Skeleton::new("pivot");
        sk.add_bone(Bone::root(
            sid("base"),
            "Base",
            trs(0.0, 0.0, 0.0, 1.0, 1.0),
        ))
        .unwrap();
        let mut rest = trs(100.0, 50.0, FRAC_PI_2, 1.0, 1.0);
        rest.pivot = RigPoint::new(10.0, 0.0);
        sk.add_bone(Bone::new(sid("arm"), "Arm", Some(sid("base")), rest))
            .unwrap();
        let world = evaluate_fk(&sk, None).unwrap();
        let arm = world[&sid("arm")];
        let pivot_world = arm.apply(Vec2::new(10.0, 0.0));
        assert!(
            approx(pivot_world.x, 100.0) && approx(pivot_world.y, 50.0),
            "pivot stays at translation: {pivot_world:?}"
        );
        // Local +y (0,10) relative to pivot (10,0) is (-10,10) rotated
        // 90° -> (-10,-10), plus pivot world (100,50) = (90,40).
        let tip = arm.apply(Vec2::new(0.0, 10.0));
        assert!(approx(tip.x, 90.0) && approx(tip.y, 40.0), "tip {tip:?}");
    }

    #[test]
    fn to_placement_matches_to_affine_with_pivot() {
        let local = BoneLocalTransform {
            translation: RigPoint::new(7.0, -3.0),
            rotation_rad: 0.7,
            scale: Vec2::new(2.0, 0.5),
            pivot: RigPoint::new(3.0, -4.0),
        };
        let via_placement = Affine2D::from_placement(&local.to_placement());
        let via_affine = local.to_affine();
        let pairs = [
            (via_placement.a, via_affine.a),
            (via_placement.b, via_affine.b),
            (via_placement.c, via_affine.c),
            (via_placement.d, via_affine.d),
            (via_placement.e, via_affine.e),
            (via_placement.f, via_affine.f),
        ];
        for (x, y) in pairs {
            assert!(approx(x, y), "{x} vs {y}");
        }
        // And Placement::to_world (C01) agrees point-wise.
        let p = local.to_placement();
        let w = p.to_world(crate::composition::LocalPoint::new(3.0, -4.0));
        let a = via_affine.apply(Vec2::new(3.0, -4.0));
        assert!(approx(w.x, a.x) && approx(w.y, a.y));
    }

    #[test]
    fn pose_rotation_override_changes_descendants_only() {
        let sk = chain();
        let mut pose = Pose::new("straighten");
        pose.set_rotation(sid("thigh"), 0.0);
        let world = evaluate_fk(&sk, Some(&pose)).unwrap();
        let shin = world[&sid("shin")].apply(Vec2::new(0.0, 0.0));
        // Thigh now unrotated: shin joint is 10 further along +x.
        assert!(
            approx(shin.x, 120.0) && approx(shin.y, 0.0),
            "shin {shin:?}"
        );
        let hips = world[&sid("hips")].apply(Vec2::new(0.0, 0.0));
        assert!(approx(hips.x, 100.0) && approx(hips.y, 0.0));
    }

    #[test]
    fn pose_translation_and_scale_overrides_apply_fieldwise() {
        let sk = chain();
        let mut pose = Pose::new("reach");
        pose.set_translation(sid("thigh"), RigPoint::new(20.0, 0.0));
        pose.set_scale(sid("shin"), Vec2::new(1.0, 1.0));
        let local = sk.effective_local(&sid("thigh"), Some(&pose)).unwrap();
        assert!(approx(local.translation.x, 20.0));
        assert!(
            approx(local.rotation_rad, FRAC_PI_2),
            "rotation kept from rest"
        );
        let world = evaluate_fk(&sk, Some(&pose)).unwrap();
        let shin = world[&sid("shin")];
        let o = shin.apply(Vec2::new(0.0, 0.0));
        // Thigh at hips(100,0)+(20,0)=(120,0); its 90° rotation sends
        // the shin's (10,0) offset to world +y.
        assert!(approx(o.x, 120.0) && approx(o.y, 10.0), "shin origin {o:?}");
        // Unit scale now: linear is a pure 135° rotation.
        assert!(approx(shin.a * shin.a + shin.b * shin.b, 1.0));
    }

    #[test]
    fn empty_pose_equals_rest() {
        let sk = chain();
        assert_eq!(
            evaluate_fk(&sk, None).unwrap(),
            evaluate_fk(&sk, Some(&Pose::new("rest"))).unwrap()
        );
    }

    #[test]
    fn fk_with_root_affine_prepends_root() {
        let sk = chain();
        let root = Affine2D::translation(Vec2::new(5.0, 7.0));
        let plain = evaluate_fk(&sk, None).unwrap();
        let rooted = evaluate_fk_with_root(&sk, None, &root).unwrap();
        for (id, m) in &plain {
            let shifted = rooted[id].apply(Vec2::new(0.0, 0.0));
            let base = m.apply(Vec2::new(0.0, 0.0));
            assert!(approx(shifted.x, base.x + 5.0) && approx(shifted.y, base.y + 7.0));
        }
    }

    #[test]
    fn reparent_to_descendant_is_cycle_and_unchanged() {
        let mut sk = chain();
        let before = sk.clone();
        let err = sk.reparent(&sid("hips"), Some(sid("shin"))).unwrap_err();
        assert!(matches!(err, RigError::Cycle(_)), "got {err:?}");
        assert_eq!(sk, before, "rejected reparent must not mutate");
    }

    #[test]
    fn reparent_to_self_is_cycle() {
        let mut sk = chain();
        let err = sk.reparent(&sid("thigh"), Some(sid("thigh"))).unwrap_err();
        assert!(matches!(err, RigError::Cycle(_)), "got {err:?}");
    }

    #[test]
    fn literal_cycle_skeleton_is_rejected_by_validate_and_fk() {
        let sk = Skeleton {
            format_version: SKELETON_FORMAT_VERSION,
            name: "cyclic".into(),
            bones: vec![
                Bone::new(
                    sid("a"),
                    "A",
                    Some(sid("b")),
                    BoneLocalTransform::identity(),
                ),
                Bone::new(
                    sid("b"),
                    "B",
                    Some(sid("a")),
                    BoneLocalTransform::identity(),
                ),
            ],
        };
        assert!(matches!(sk.validate(), Err(RigError::Cycle(_))));
        // FK must error, never hang.
        assert!(matches!(evaluate_fk(&sk, None), Err(RigError::Cycle(_))));
    }

    #[test]
    fn unknown_parent_duplicate_and_unknown_bone_are_rejected() {
        let mut sk = chain();
        let err = sk
            .add_bone(Bone::new(
                sid("orphan"),
                "Orphan",
                Some(sid("ghost")),
                BoneLocalTransform::identity(),
            ))
            .unwrap_err();
        assert!(matches!(err, RigError::UnknownParent { .. }), "got {err:?}");

        let err = sk
            .add_bone(Bone::root(
                sid("hips"),
                "Dup",
                BoneLocalTransform::identity(),
            ))
            .unwrap_err();
        assert!(matches!(err, RigError::DuplicateBone(_)), "got {err:?}");
        assert_eq!(sk.bones.len(), 3, "rejected adds must not mutate");

        assert!(matches!(
            sk.reparent(&sid("ghost"), None),
            Err(RigError::UnknownBone(_))
        ));
        assert!(matches!(
            sk.set_rest(&sid("ghost"), BoneLocalTransform::identity()),
            Err(RigError::UnknownBone(_))
        ));
    }

    #[test]
    fn dangling_parent_in_literal_skeleton_fails_validation() {
        let sk = Skeleton {
            format_version: SKELETON_FORMAT_VERSION,
            name: "dangling".into(),
            bones: vec![Bone::new(
                sid("a"),
                "A",
                Some(sid("missing")),
                BoneLocalTransform::identity(),
            )],
        };
        assert!(matches!(sk.validate(), Err(RigError::UnknownParent { .. })));
    }

    #[test]
    fn invalid_transforms_are_rejected() {
        let mut sk = chain();
        let zero_scale = trs(0.0, 0.0, 0.0, 0.0, 1.0);
        assert!(matches!(
            sk.add_bone(Bone::root(sid("z"), "Z", zero_scale)),
            Err(RigError::InvalidTransform(_))
        ));
        let nan_rot = trs(0.0, 0.0, f32::NAN, 1.0, 1.0);
        assert!(matches!(
            sk.set_rest(&sid("hips"), nan_rot),
            Err(RigError::InvalidTransform(_))
        ));
        assert!(approx(
            sk.bone(&sid("hips")).unwrap().rest.translation.x,
            100.0
        ));
    }

    #[test]
    fn pose_referencing_unknown_bone_is_rejected() {
        let sk = chain();
        let mut pose = Pose::new("bad");
        pose.set_rotation(sid("ghost"), PI);
        assert!(matches!(
            pose.validate_against(&sk),
            Err(RigError::UnknownBone(_))
        ));
        assert!(matches!(
            evaluate_fk(&sk, Some(&pose)),
            Err(RigError::UnknownBone(_))
        ));
    }

    #[test]
    fn reparent_to_root_and_back_preserves_identity() {
        let mut sk = chain();
        sk.reparent(&sid("shin"), None).unwrap();
        assert_eq!(sk.roots().len(), 2);
        assert_eq!(sk.bone(&sid("shin")).unwrap().name, "Shin");
        sk.reparent(&sid("shin"), Some(sid("hips"))).unwrap();
        let kids = sk.children_of(&sid("hips"));
        assert_eq!(kids.len(), 2);
        sk.validate().unwrap();
    }

    #[test]
    fn unsupported_version_is_rejected() {
        let mut sk = chain();
        sk.format_version = 99;
        assert!(matches!(
            sk.validate(),
            Err(RigError::UnsupportedVersion(99))
        ));
        assert!(matches!(
            evaluate_fk(&sk, None),
            Err(RigError::UnsupportedVersion(99))
        ));
    }

    #[test]
    fn serde_roundtrip_preserves_skeleton_and_pose() {
        let sk = chain();
        let mut pose = Pose::new("wave");
        pose.set_rotation(sid("thigh"), 0.3);
        pose.set_translation(sid("shin"), RigPoint::new(9.0, 1.0));
        let json = serde_json::to_string(&sk).unwrap();
        assert!(json.contains("\"format_version\":1"), "json: {json}");
        let sk2: Skeleton = serde_json::from_str(&json).unwrap();
        assert_eq!(sk, sk2);
        let pjson = serde_json::to_string(&pose).unwrap();
        let pose2: Pose = serde_json::from_str(&pjson).unwrap();
        assert_eq!(pose, pose2);
        // FK over the roundtripped pair matches the original.
        assert_eq!(
            evaluate_fk(&sk, Some(&pose)).unwrap(),
            evaluate_fk(&sk2, Some(&pose2)).unwrap()
        );
    }
}
