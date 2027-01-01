//! Rigging & Animation Studio state (TASK-218, composable-studio C12).
//!
//! The first persisted, document-owned rig: until this slice,
//! `Skeleton` / `SlotRig` / `BoneClip` / `SkinnedMesh` were serde
//! types no `SceneDocument` stored (NOT_RUN declared in C04/C06/
//! C08/C10/C11). [`RigStudioState`] is that stored aggregate —
//! skeleton, slot rig + active skin, current pose, IK goals,
//! joint limits, optional skinned mesh (skin weights) and bone
//! clips + active clip — persisted under [`RIG_STUDIO_KEY`] in
//! [`SceneDocument::extension_data`], the same mechanism
//! `animation_clips` uses, so the SDK (`SceneService::open`) reads
//! the identical document the GUI saved.
//!
//! All editing logic lives here as pure functions (template
//! creation via C10, snapping, IK re-solve via C05, weight
//! renormalisation via C07, walk baking via C11, clip sampling
//! via C08). The wasm bridge computes the next state with these
//! functions and commits it through `Command::SetRigStudioState`,
//! so undo/redo ride the document operation log. React never
//! computes FK/IK/weights: it captures intent (numbers) and
//! renders FK positions the bridge evaluates with
//! [`evaluate_fk`].
//!
//! Bevy preview integration (TASK-237): `editor-bevy`'s
//! `rig_runtime` spawns and poses live rigs from this state by
//! resolving each [`RigInstance`] against its [`RigDefinition`]
//! (`spawn_rig_studio` / `sync_rig_studio` over the existing
//! `editor-bevy::rig::spawn_rig` seam). The Studio viewport
//! remains an SVG over Rust-evaluated FK for editing; the Bevy
//! preview is the playback/rendering surface. Declared NOT_RUN
//! here: graph-editor curve widgets (key editing is numeric).
//!
//! TASK-235 (R02): definition / instance / selection separation.
//! Format v2 adds two document registries to this same state
//! (no parallel store): [`RigDefinition`] — the reusable
//! structural rig (skeleton + slot rig + joint limits + skinned
//! mesh) registered once under a [`StableId`] — and
//! [`RigInstance`] — one instantiation of a definition with its
//! own pose, active skin, IK goals and clips. Editor selection
//! ([`RigStudioState::selected_instance`]) is view state kept in
//! this studio aggregate; it never lives inside a definition.
//! Legacy v1 documents (flat-only JSON) migrate losslessly on
//! load via `normalized()`: one definition extracted from the
//! flat fields plus one default instance, every skeleton/bone/
//! slot StableId preserved. GUI multi-instance switching is
//! NOT_RUN (the wasm bridge edits the selected instance); the
//! model API (`add_instance` / `select_instance` / per-instance
//! FK) is the tested surface R03 consumes.
//!
//! TASK-824: pose/rest editing completed the TRS surface —
//! `set_bone_scale`, `set_bone_rest` (shared base, keys keep
//! precedence), `clear_bone_pose_override`, per-effector IK
//! targets with `preview_ik_target` (report without
//! persisting) and `invert_ik_bend`, chain bind lengths
//! ([`IkChainLengths`]), and translation/scale clip-key edits
//! beside the rotation one.
//!
//! TASK-761: the animation tracks window reads a typed
//! projection of the active clip ([`RigStudioState::animation_tracks`]):
//! one row per (track, channel) keyed by bone [`StableId`] —
//! never by display name or DOM label — with rotation rows as
//! the editable lanes and the pelvis translation row marked
//! query-only (consultation). Sampling stays the pure C08
//! [`BoneClip::sample`] over the same clip `generate_walk_clip`
//! baked and `set_active_clip` loads.
//!
//! TASK-258 (F01): canonical rig authority. The registries
//! above are the *only* writable authority: every mutator edits
//! the selected instance / its definition directly, and
//! internal consumers read the resolved pair
//! ([`RigStudioState::selected_pair`]). The flat C12 fields
//! survive solely as a *derived compatibility view* — refreshed
//! one-way from the selected instance by
//! `refresh_compat_view()` (never folded back; the only
//! flat→registry direction left is the one-time v1 migration
//! when no registry exists yet) — because the WASM state JSON
//! the frontend renders still carries them. `validate()`
//! rejects a state whose compatibility view diverges from the
//! canonical selection, so a stale mirror fails loud instead
//! of silently becoming a second authority.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

use crate::bone_clip::{BoneClip, BoneClipError, ClipChannel, LoopMode};
use crate::document::{SceneDocument, Vec2};
use crate::geometry::MeshGeometry;
use crate::ids::StableId;
use crate::rig::{BoneLocalTransform, BoneRoleKind, Pose, RigError, Side, Skeleton, evaluate_fk};
use crate::rig_ik::{BendDirection, IkError, IkGoal, IkResult, JointLimit, solve_rig};
use crate::rig_motion::{GaitParams, MotionError, MotionGenerator, Terrain};
use crate::rig_templates::{
    RigTemplateBundle, RigTemplateError, RigTemplateKind, RigTemplateParams, generate_rig_template,
};
use crate::skinning::{BoneWeight, SkinnedMesh, SkinningError, VertexWeights, auto_weights};
use crate::slots::{SlotError, SlotRig};

/// `extension_data` key the studio state persists under.
pub const RIG_STUDIO_KEY: &str = "rig_studio";

/// Serialized format version for [`RigStudioState`].
/// v2 (TASK-235) adds the definition/instance registries; v1
/// (flat-only C12 JSON) still loads and migrates on read.
pub const RIG_STUDIO_FORMAT_VERSION: u32 = 2;

/// Legacy flat-only C12 format version (TASK-218).
pub const RIG_STUDIO_LEGACY_FORMAT_VERSION: u32 = 1;

fn default_format_version() -> u32 {
    RIG_STUDIO_FORMAT_VERSION
}

fn default_pose() -> Pose {
    Pose::new("studio_pose")
}

/// Errors from studio-state construction, editing and validation.
/// Every variant is loud: a rejected edit leaves the state (and
/// the document) untouched.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum RigStudioError {
    /// Template generation failed (C10).
    #[error("rig template: {0}")]
    Template(#[from] RigTemplateError),
    /// Skeleton / pose validation failed (C04).
    #[error("rig: {0}")]
    Rig(#[from] RigError),
    /// Slot rig validation failed (C06).
    #[error("slots: {0}")]
    Slot(#[from] SlotError),
    /// Skinning validation failed (C07).
    #[error("skinning: {0}")]
    Skinning(#[from] SkinningError),
    /// Clip validation failed (C08).
    #[error("bone clip: {0}")]
    Clip(#[from] BoneClipError),
    /// IK solve failed (C05).
    #[error("ik: {0}")]
    Ik(#[from] IkError),
    /// Motion generation failed (C11).
    #[error("motion: {0}")]
    Motion(#[from] MotionError),
    /// Unsupported serialized studio format version.
    #[error("unsupported rig studio format version: {0} (expected {RIG_STUDIO_FORMAT_VERSION})")]
    UnsupportedVersion(u32),
    /// The edit names a rig definition the registry does not contain.
    #[error("unknown rig definition '{0}'")]
    UnknownDefinition(StableId),
    /// The edit names a rig instance the registry does not contain.
    #[error("unknown rig instance '{0}'")]
    UnknownInstance(StableId),
    /// A rig instance references a definition that is not registered.
    #[error("rig instance '{instance}' references unknown definition '{definition}'")]
    OrphanInstance {
        /// Instance whose definition is missing.
        instance: StableId,
        /// Definition id that does not resolve.
        definition: StableId,
    },
    /// The edit names something the state does not contain, or a
    /// numeric input is not finite / out of range.
    #[error("invalid rig studio edit: {0}")]
    Invalid(String),
}

/// A reusable rig definition (TASK-235): the structural rig —
/// skeleton, slot rig, joint limits and bind skinned mesh —
/// registered once in the document and shared by every instance
/// that references it. Editing a definition changes the
/// structure (hence FK) for all its instances without touching
/// their poses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RigDefinition {
    /// Stable identity of the definition (instance reference key).
    pub id: StableId,
    /// Bone hierarchy + rest pose (C04/C10).
    pub skeleton: Skeleton,
    /// Slots, attachments and skins (C06).
    pub slot_rig: SlotRig,
    /// Per-bone joint limits from the creating template (C05/C10).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub joint_limits: BTreeMap<StableId, JointLimit>,
    /// Optional bind skinned mesh + per-vertex weights (C07).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skinned_mesh: Option<SkinnedMesh>,
}

/// One instantiation of a [`RigDefinition`] (TASK-235): its own
/// pose, active skin, IK goals and clips, independent of every
/// sibling instance of the same definition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RigInstance {
    /// Stable identity of the instance (selection key).
    pub id: StableId,
    /// Definition this instance instantiates.
    pub definition_id: StableId,
    /// Authored pose (per-bone overrides over rest).
    #[serde(default = "default_pose")]
    pub pose: Pose,
    /// Currently selected skin ([`SlotRig::skins`] id of the definition).
    pub active_skin: StableId,
    /// IK goals (C05) owned by this instance.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ik_goals: Vec<IkGoal>,
    /// Bone animation clips (C08), incl. baked motion (C11).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clips: Vec<BoneClip>,
    /// Clip loaded in this instance's timeline, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_clip: Option<String>,
    /// Remix provenance (TASK-251): stamped when this instance
    /// was created by `remix_character`, preserving source
    /// identity/fingerprint and declared license on the instance
    /// itself. Absent in pre-remix JSON, which still loads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remix_provenance: Option<crate::remix::RemixProvenance>,
    /// Character-recipe origin (TASK-785): stamped when this
    /// instance was generated from a high-level
    /// [`CharacterRecipe`](crate::character_blueprint::CharacterRecipe)
    /// (installed kit + version, template, parameters, seed and
    /// the verifiable blueprint output fingerprint). Absent on
    /// template/remix/hand-authored instances; pre-TASK-785 JSON
    /// still loads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character_origin: Option<crate::character_blueprint::CharacterOrigin>,
}

/// The whole persisted studio aggregate for one scene document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RigStudioState {
    /// Serialized format version ([`RIG_STUDIO_FORMAT_VERSION`]).
    #[serde(default = "default_format_version")]
    pub format_version: u32,
    // TASK-258: the flat fields below are a derived
    // compatibility view of the selected instance resolved
    // against its definition (see module docs). They are
    // refreshed by `refresh_compat_view()` after every
    // canonical edit and on load; editing them directly has
    // no effect on the registries and `validate()` rejects a
    // divergent view. v1 documents carry only these fields
    // and migrate into the registries on load.
    /// Bone hierarchy + rest pose (C04/C10). Derived view: the
    /// selected definition's skeleton.
    pub skeleton: Skeleton,
    /// Slots, attachments and skins (C06). Derived view: the
    /// selected definition's slot rig.
    pub slot_rig: SlotRig,
    /// Currently selected skin ([`SlotRig::skins`] id).
    /// Derived view: the selected instance's active skin.
    pub active_skin: StableId,
    /// Current authored pose (per-bone overrides over rest).
    /// Derived view: the selected instance's pose.
    #[serde(default = "default_pose")]
    pub pose: Pose,
    /// IK goals (C05); the Studio edits the first goal's target.
    /// Derived view: the selected instance's IK goals.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ik_goals: Vec<IkGoal>,
    /// Per-bone joint limits from the creating template (C05/C10).
    /// Derived view: the selected definition's joint limits.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub joint_limits: BTreeMap<StableId, JointLimit>,
    /// Optional skinned mesh + per-vertex weights (C07).
    /// Derived view: the selected definition's skinned mesh.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skinned_mesh: Option<SkinnedMesh>,
    /// Bone animation clips (C08), incl. baked motion (C11).
    /// Derived view: the selected instance's clips.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clips: Vec<BoneClip>,
    /// Clip loaded in the timeline, when any. Derived view:
    /// the selected instance's active clip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_clip: Option<String>,
    /// Reusable rig definitions (TASK-235, format v2) — the
    /// canonical structural authority (TASK-258). Empty only
    /// in legacy v1 data; `normalized()` extracts one
    /// definition from the flat fields on load.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub definitions: Vec<RigDefinition>,
    /// Rig instances (TASK-235, format v2) — the canonical
    /// per-instance authority (TASK-258); empty in legacy v1 data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instances: Vec<RigInstance>,
    /// Editor selection (TASK-235): which instance the flat
    /// compatibility view is derived from. View state of this
    /// studio aggregate — never part of a definition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_instance: Option<StableId>,
}

fn snap(value: f32, step: f32) -> Result<f32, RigStudioError> {
    if !value.is_finite() {
        return Err(RigStudioError::Invalid(format!(
            "value must be finite (got {value})"
        )));
    }
    if step.is_finite() && step > 0.0 {
        Ok((value / step).round() * step)
    } else {
        Ok(value)
    }
}

/// The bend opposite `goal`'s current side (TASK-824):
/// `Positive` ↔ `Negative` directly; a `Pole` goal follows
/// the side its middle joint currently sits on under `pose`
/// (counter-clockwise of root→target counts as positive,
/// matching the solver's perpendicular convention).
fn inverted_bend(
    skeleton: &Skeleton,
    pose: &Pose,
    goal: &IkGoal,
) -> Result<BendDirection, RigStudioError> {
    Ok(match goal.bend {
        BendDirection::Positive => BendDirection::Negative,
        BendDirection::Negative => BendDirection::Positive,
        BendDirection::Pole(_) => {
            let world = evaluate_fk(skeleton, Some(pose))?;
            let joint = |bone: &StableId| -> Result<Vec2, RigStudioError> {
                let eff = skeleton.effective_local(bone, Some(pose))?;
                Ok(world[bone].apply(Vec2::new(eff.pivot.x, eff.pivot.y)))
            };
            let p0 = joint(&goal.root)?;
            let p1 = joint(&goal.middle)?;
            let to_target = Vec2::new(goal.target.x - p0.x, goal.target.y - p0.y);
            let to_middle = Vec2::new(p1.x - p0.x, p1.y - p0.y);
            if to_target.x * to_middle.y - to_target.y * to_middle.x >= 0.0 {
                BendDirection::Negative
            } else {
                BendDirection::Positive
            }
        }
    })
}

/// The default two-bone IK goal for a template skeleton: the
/// left hand chain (`UpperArm → Forearm → Hand`) when present,
/// else the first `Hand`/`Foot`/`Paw`/`Effector` chain whose
/// parent/grandparent exist. Target starts at the effector's
/// rest world position, so merely creating the rig poses nothing.
fn derive_ik_goal(skeleton: &Skeleton) -> Option<IkGoal> {
    let effector = skeleton
        .bone_by_role_side_limb(BoneRoleKind::Hand, Side::Left, 0)
        .or_else(|| {
            skeleton.bones.iter().find(|b| {
                matches!(
                    b.role,
                    BoneRoleKind::Hand
                        | BoneRoleKind::Foot
                        | BoneRoleKind::Paw
                        | BoneRoleKind::Effector
                )
            })
        })?;
    let middle = skeleton.bone(effector.parent.as_ref()?)?;
    let root = skeleton.bone(middle.parent.as_ref()?)?;
    let world = evaluate_fk(skeleton, None).ok()?;
    let affine = world.get(&effector.id)?;
    Some(IkGoal {
        root: root.id.clone(),
        middle: middle.id.clone(),
        effector: effector.id.clone(),
        effector_local: crate::composition::RigPoint::new(0.0, 0.0),
        target: crate::composition::RigPoint::new(affine.e, affine.f),
        bend: Default::default(),
        root_limit: None,
        middle_limit: None,
    })
}

/// Bind mesh for the weights editor: one vertex per bone at its
/// rest world origin, weights from C07 `auto_weights` (rigid to
/// the bone itself when auto-weighting is unavailable).
fn default_skinned_mesh(skeleton: &Skeleton) -> Option<SkinnedMesh> {
    let world = evaluate_fk(skeleton, None).ok()?;
    let vertices: Vec<Vec2> = skeleton
        .bones
        .iter()
        .map(|b| {
            world
                .get(&b.id)
                .map(|a| Vec2::new(a.e, a.f))
                .unwrap_or_else(|| Vec2::new(0.0, 0.0))
        })
        .collect();
    if vertices.is_empty() {
        return None;
    }
    let mesh = MeshGeometry {
        vertices,
        indices: Vec::new(),
    };
    // Smooth C07 auto-weights when they keep every vertex anchored
    // to its own bone; otherwise rigid bind (vertex i <- bone i),
    // which the weights editor can then blend with undo.
    let rigid: Vec<VertexWeights> = skeleton
        .bones
        .iter()
        .map(|b| VertexWeights::rigid(b.id.clone()))
        .collect();
    let weights = auto_weights(skeleton, &mesh)
        .ok()
        .filter(|w| {
            w.len() == skeleton.bones.len()
                && w.iter()
                    .zip(&skeleton.bones)
                    .all(|(vw, b)| vw.influences.iter().any(|i| i.bone == b.id))
        })
        .unwrap_or(rigid);
    let m = SkinnedMesh::new(format!("{}_skin_mesh", skeleton.name), mesh, weights);
    m.validate_against(skeleton).ok().map(|_| m)
}

impl RigStudioState {
    /// Create a studio from a C10 template bundle: skeleton,
    /// slot rig (default skin active), empty pose, derived IK
    /// goal, template joint limits and a default skinned mesh.
    pub fn from_template(
        kind: RigTemplateKind,
        params: &RigTemplateParams,
        seed: u64,
    ) -> Result<Self, RigStudioError> {
        let bundle = generate_rig_template(kind, params, seed)?;
        Self::from_bundle(bundle)
    }

    /// Create a studio state from an already-generated C10
    /// template bundle (TASK-265 typed composition): the same
    /// assembly [`Self::from_template`] performs — slot rig's
    /// first skin active, derived IK goal, default skinned
    /// mesh, template joint limits — but over the caller's
    /// bundle instead of regenerating one, so a composition
    /// step can consume a referenced rig artifact verbatim.
    pub fn from_bundle(bundle: RigTemplateBundle) -> Result<Self, RigStudioError> {
        let active_skin = bundle
            .slot_rig
            .skins
            .first()
            .map(|s| s.id.clone())
            .ok_or_else(|| {
                RigStudioError::Invalid("template slot rig carries no skin".to_string())
            })?;
        let ik_goals = derive_ik_goal(&bundle.skeleton).into_iter().collect();
        let skinned_mesh = default_skinned_mesh(&bundle.skeleton);
        let state = Self {
            format_version: RIG_STUDIO_FORMAT_VERSION,
            skeleton: bundle.skeleton,
            slot_rig: bundle.slot_rig,
            active_skin,
            pose: Pose::new("studio_pose"),
            ik_goals,
            joint_limits: bundle.joint_limits,
            skinned_mesh,
            clips: Vec::new(),
            active_clip: None,
            definitions: Vec::new(),
            instances: Vec::new(),
            selected_instance: None,
        };
        // TASK-235: register the template rig as one definition
        // plus its default instance (format v2).
        let state = state.normalized();
        state.validate()?;
        Ok(state)
    }

    /// Normalize this state to format v2: a legacy flat-only
    /// (v1) state gains one definition extracted from its flat
    /// fields plus one default instance, with every
    /// skeleton/bone/slot StableId preserved; a v2 state has
    /// its compatibility view refreshed from the canonical
    /// registries (TASK-258 — the registries win, flat edits
    /// are discarded). Idempotent.
    pub fn normalized(mut self) -> Self {
        self.sync_or_migrate();
        self
    }

    /// One-way establishment of the derived-view invariant
    /// (TASK-258, see module docs): migrate a registry-less
    /// legacy (v1) state from its flat fields — the only
    /// remaining flat→registry direction, taken once at load —
    /// otherwise refresh the flat compatibility view from the
    /// selected instance + definition. Kept under its TASK-235
    /// name for existing callers; new code should read
    /// `refresh_compat_view` for what it now does to v2 states.
    pub fn sync_or_migrate(&mut self) {
        if self.definitions.is_empty() {
            self.migrate_from_flat();
            return;
        }
        self.refresh_compat_view();
    }

    /// Refresh the flat compatibility view from the canonical
    /// registries: the selected instance resolved against its
    /// definition becomes the flat fields. No-op when nothing
    /// is selected or registries are empty (a legacy state
    /// whose flat fields are still the only data — see
    /// `sync_or_migrate`).
    pub fn refresh_compat_view(&mut self) {
        let Some((def, inst)) = self.selected_pair().map(|(d, i)| (d.clone(), i.clone())) else {
            return;
        };
        self.skeleton = def.skeleton;
        self.slot_rig = def.slot_rig;
        self.joint_limits = def.joint_limits;
        self.skinned_mesh = def.skinned_mesh;
        self.pose = inst.pose;
        self.active_skin = inst.active_skin;
        self.ik_goals = inst.ik_goals;
        self.clips = inst.clips;
        self.active_clip = inst.active_clip;
        self.format_version = RIG_STUDIO_FORMAT_VERSION;
    }

    /// Migrate a registry-less legacy state in place (see
    /// `sync_or_migrate`); a v2 state is left untouched.
    fn ensure_registry(&mut self) {
        if self.definitions.is_empty() {
            self.migrate_from_flat();
        }
    }

    /// The selected instance resolved against its definition
    /// (TASK-258 read authority for internal consumers).
    /// `None` when registries are empty (unmigrated legacy),
    /// nothing is selected, or the selection is orphaned.
    pub fn selected_pair(&self) -> Option<(&RigDefinition, &RigInstance)> {
        let selected = self.selected_instance.as_ref()?;
        let inst = self.instances.iter().find(|i| &i.id == selected)?;
        let def = self
            .definitions
            .iter()
            .find(|d| d.id == inst.definition_id)?;
        Some((def, inst))
    }

    /// `(definition_id, instance_id)` of the selection, for
    /// canonical mutation. Loud when nothing is selected.
    fn selected_ids(&self) -> Result<(StableId, StableId), RigStudioError> {
        let inst_id = self
            .selected_instance
            .clone()
            .ok_or_else(|| RigStudioError::Invalid("no rig instance selected".to_string()))?;
        let def_id = self.instance(&inst_id)?.definition_id.clone();
        Ok((def_id, inst_id))
    }

    /// Extract the definition + default instance registries
    /// from the flat (legacy) fields. Ids are derived
    /// deterministically from the skeleton name, so reloading
    /// the same legacy document mints the same registry ids;
    /// once persisted they never change again.
    fn migrate_from_flat(&mut self) {
        let definition_id = StableId::new(format!("{}_definition", self.skeleton.name));
        let instance_id = StableId::new(format!("{}_default_instance", self.skeleton.name));
        self.definitions = vec![RigDefinition {
            id: definition_id.clone(),
            skeleton: self.skeleton.clone(),
            slot_rig: self.slot_rig.clone(),
            joint_limits: self.joint_limits.clone(),
            skinned_mesh: self.skinned_mesh.clone(),
        }];
        self.instances = vec![RigInstance {
            id: instance_id.clone(),
            definition_id,
            pose: self.pose.clone(),
            active_skin: self.active_skin.clone(),
            ik_goals: self.ik_goals.clone(),
            clips: self.clips.clone(),
            active_clip: self.active_clip.clone(),
            remix_provenance: None,
            character_origin: None,
        }];
        self.selected_instance = Some(instance_id);
        self.format_version = RIG_STUDIO_FORMAT_VERSION;
    }

    /// Validate the definition/instance registries (TASK-235).
    /// An instance whose definition is missing is an orphan —
    /// a typed error, never a panic, at resolve time.
    fn validate_registry(&self) -> Result<(), RigStudioError> {
        if self.definitions.is_empty() {
            return Ok(());
        }
        let mut def_ids: Vec<&StableId> = Vec::new();
        for def in &self.definitions {
            if def_ids.contains(&&def.id) {
                return Err(RigStudioError::Invalid(format!(
                    "duplicate rig definition '{}'",
                    def.id
                )));
            }
            def_ids.push(&def.id);
            def.skeleton.validate()?;
            def.slot_rig.validate_against(&def.skeleton)?;
            if let Some(mesh) = &def.skinned_mesh {
                mesh.validate_against(&def.skeleton)?;
            }
        }
        let mut inst_ids: Vec<&StableId> = Vec::new();
        for inst in &self.instances {
            if inst_ids.contains(&&inst.id) {
                return Err(RigStudioError::Invalid(format!(
                    "duplicate rig instance '{}'",
                    inst.id
                )));
            }
            inst_ids.push(&inst.id);
            let def = self
                .definitions
                .iter()
                .find(|d| d.id == inst.definition_id)
                .ok_or_else(|| RigStudioError::OrphanInstance {
                    instance: inst.id.clone(),
                    definition: inst.definition_id.clone(),
                })?;
            inst.pose.validate_against(&def.skeleton)?;
            if !def.slot_rig.skins.iter().any(|s| s.id == inst.active_skin) {
                return Err(RigStudioError::Invalid(format!(
                    "instance '{}' active skin '{}' is not in definition '{}'",
                    inst.id, inst.active_skin, def.id
                )));
            }
            for goal in &inst.ik_goals {
                for bone in [&goal.root, &goal.middle, &goal.effector] {
                    if def.skeleton.bone(bone).is_none() {
                        return Err(RigStudioError::Invalid(format!(
                            "instance '{}' ik goal references unknown bone '{bone}'",
                            inst.id
                        )));
                    }
                }
            }
            let mut clip_names: Vec<&str> = Vec::new();
            for clip in &inst.clips {
                clip.validate()?;
                if clip_names.contains(&clip.name.as_str()) {
                    return Err(RigStudioError::Invalid(format!(
                        "instance '{}' duplicate bone clip '{}'",
                        inst.id, clip.name
                    )));
                }
                clip_names.push(&clip.name);
                for track in &clip.tracks {
                    if def.skeleton.bone(&track.bone).is_none() {
                        return Err(RigStudioError::Invalid(format!(
                            "instance '{}' clip '{}' track references unknown bone '{}'",
                            inst.id, clip.name, track.bone
                        )));
                    }
                }
            }
            if let Some(active) = &inst.active_clip {
                if !clip_names.contains(&active.as_str()) {
                    return Err(RigStudioError::Invalid(format!(
                        "instance '{}' active clip '{active}' is not defined",
                        inst.id
                    )));
                }
            }
        }
        if let Some(selected) = &self.selected_instance {
            if !inst_ids.contains(&selected) {
                return Err(RigStudioError::UnknownInstance(selected.clone()));
            }
        }
        Ok(())
    }

    /// The registered definition with this id (typed error when absent).
    pub fn definition(&self, id: &StableId) -> Result<&RigDefinition, RigStudioError> {
        self.definitions
            .iter()
            .find(|d| &d.id == id)
            .ok_or_else(|| RigStudioError::UnknownDefinition(id.clone()))
    }

    /// The registered instance with this id (typed error when absent).
    pub fn instance(&self, id: &StableId) -> Result<&RigInstance, RigStudioError> {
        self.instances
            .iter()
            .find(|i| &i.id == id)
            .ok_or_else(|| RigStudioError::UnknownInstance(id.clone()))
    }

    /// Mutable registered definition (typed error when absent).
    /// Canonical write access (TASK-258): structural edits made
    /// here apply to every instance of the definition; call
    /// `refresh_compat_view()` afterwards when the edited
    /// definition is the selected one.
    pub fn definition_mut(&mut self, id: &StableId) -> Result<&mut RigDefinition, RigStudioError> {
        self.definitions
            .iter_mut()
            .find(|d| &d.id == id)
            .ok_or_else(|| RigStudioError::UnknownDefinition(id.clone()))
    }

    /// Mutable registered instance (typed error when absent).
    /// Canonical write access (TASK-258): pose/skin/clip edits
    /// made here touch only this instance; call
    /// `refresh_compat_view()` afterwards when editing the
    /// selected instance.
    pub fn instance_mut(&mut self, id: &StableId) -> Result<&mut RigInstance, RigStudioError> {
        self.instances
            .iter_mut()
            .find(|i| &i.id == id)
            .ok_or_else(|| RigStudioError::UnknownInstance(id.clone()))
    }

    /// Resolve an instance against its definition. An orphan
    /// instance fails with [`RigStudioError::OrphanInstance`].
    pub fn resolve_instance(
        &self,
        id: &StableId,
    ) -> Result<(&RigDefinition, &RigInstance), RigStudioError> {
        let inst = self.instance(id)?;
        let def = self
            .definitions
            .iter()
            .find(|d| d.id == inst.definition_id)
            .ok_or_else(|| RigStudioError::OrphanInstance {
                instance: inst.id.clone(),
                definition: inst.definition_id.clone(),
            })?;
        Ok((def, inst))
    }

    /// Add an instance of an existing definition (TASK-235) and
    /// select it. The new instance starts with an empty pose, the
    /// definition's first skin and a derived IK goal; it shares
    /// the definition's structure (no skeleton copy is registered).
    pub fn add_instance(
        &mut self,
        definition_id: &StableId,
        instance_id: StableId,
    ) -> Result<StableId, RigStudioError> {
        self.ensure_registry();
        let def = self.definition(definition_id)?.clone();
        if self.instances.iter().any(|i| i.id == instance_id) {
            return Err(RigStudioError::Invalid(format!(
                "rig instance '{instance_id}' already exists"
            )));
        }
        let active_skin = def
            .slot_rig
            .skins
            .first()
            .map(|s| s.id.clone())
            .ok_or_else(|| {
                RigStudioError::Invalid(format!("definition '{definition_id}' carries no skin"))
            })?;
        let ik_goals = derive_ik_goal(&def.skeleton).into_iter().collect();
        self.instances.push(RigInstance {
            pose: Pose::new(instance_id.as_str()),
            id: instance_id.clone(),
            definition_id: definition_id.clone(),
            active_skin,
            ik_goals,
            clips: Vec::new(),
            active_clip: None,
            remix_provenance: None,
            character_origin: None,
        });
        self.select_instance(&instance_id)?;
        Ok(instance_id)
    }

    /// Select an instance (TASK-258): selection is pure view
    /// state — the registries are already canonical because
    /// every mutator writes them directly, so switching the
    /// selection only re-derives the compatibility view from
    /// the newly selected instance + its definition.
    pub fn select_instance(&mut self, id: &StableId) -> Result<(), RigStudioError> {
        self.ensure_registry();
        self.resolve_instance(id)?;
        self.selected_instance = Some(id.clone());
        self.refresh_compat_view();
        self.validate()
    }

    /// FK world positions of one instance (TASK-235) without
    /// changing the editor selection: the instance's own pose
    /// evaluated over its definition's skeleton.
    pub fn instance_world_positions(
        &mut self,
        id: &StableId,
    ) -> Result<BTreeMap<StableId, Vec2>, RigStudioError> {
        self.ensure_registry();
        let (def, inst) = self.resolve_instance(id)?;
        let world = evaluate_fk(&def.skeleton, Some(&inst.pose))?;
        Ok(world
            .iter()
            .map(|(bid, a)| (bid.clone(), Vec2::new(a.e, a.f)))
            .collect())
    }

    /// Set one bone's rotation override on any instance
    /// (TASK-235/TASK-258): edits the instance's registry entry
    /// directly — selected or not — leaving the selection and
    /// siblings untouched; the compatibility view is refreshed
    /// afterwards (a no-op change when `id` is not selected).
    pub fn set_instance_bone_rotation(
        &mut self,
        id: &StableId,
        bone: &StableId,
        rotation_rad: f32,
        snap_rad: f32,
    ) -> Result<(), RigStudioError> {
        self.ensure_registry();
        let def_skeleton = self.resolve_instance(id)?.0.skeleton.clone();
        if def_skeleton.bone(bone).is_none() {
            return Err(RigStudioError::Invalid(format!("unknown bone '{bone}'")));
        }
        let rotation_rad = snap(rotation_rad, snap_rad)?;
        let inst = self.instance_mut(id)?;
        let entry = inst.pose.overrides.entry(bone.clone()).or_default();
        entry.rotation_rad = Some(rotation_rad);
        self.refresh_compat_view();
        self.validate()
    }

    /// Validate the whole aggregate against itself. Malformed
    /// persisted data fails here instead of evaluating garbage.
    /// A state with registries validates the canonical
    /// definitions/instances plus the derived-view invariant
    /// (TASK-258: the flat compatibility view must equal the
    /// selected instance resolved against its definition — a
    /// divergent view is a stale mirror, rejected loud rather
    /// than treated as a second authority). A registry-less
    /// legacy state validates its flat fields as before.
    pub fn validate(&self) -> Result<(), RigStudioError> {
        if self.format_version != RIG_STUDIO_FORMAT_VERSION
            && self.format_version != RIG_STUDIO_LEGACY_FORMAT_VERSION
        {
            return Err(RigStudioError::UnsupportedVersion(self.format_version));
        }
        if !self.definitions.is_empty() {
            self.validate_registry()?;
            if let Some((def, inst)) = self.selected_pair() {
                let divergent = [
                    ("skeleton", self.skeleton != def.skeleton),
                    ("slot_rig", self.slot_rig != def.slot_rig),
                    ("joint_limits", self.joint_limits != def.joint_limits),
                    ("skinned_mesh", self.skinned_mesh != def.skinned_mesh),
                    ("pose", self.pose != inst.pose),
                    ("active_skin", self.active_skin != inst.active_skin),
                    ("ik_goals", self.ik_goals != inst.ik_goals),
                    ("clips", self.clips != inst.clips),
                    ("active_clip", self.active_clip != inst.active_clip),
                ]
                .into_iter()
                .find_map(|(field, differs)| differs.then_some(field));
                if let Some(field) = divergent {
                    return Err(RigStudioError::Invalid(format!(
                        "compatibility view field '{field}' diverges from canonical instance '{}' (definition '{}'); call refresh_compat_view()",
                        inst.id, def.id
                    )));
                }
            }
            return Ok(());
        }
        self.skeleton.validate()?;
        self.slot_rig.validate_against(&self.skeleton)?;
        if !self.slot_rig.skins.iter().any(|s| s.id == self.active_skin) {
            return Err(RigStudioError::Invalid(format!(
                "active skin '{}' is not in the slot rig",
                self.active_skin
            )));
        }
        self.pose.validate_against(&self.skeleton)?;
        for goal in &self.ik_goals {
            for bone in [&goal.root, &goal.middle, &goal.effector] {
                if self.skeleton.bone(bone).is_none() {
                    return Err(RigStudioError::Invalid(format!(
                        "ik goal references unknown bone '{bone}'"
                    )));
                }
            }
        }
        if let Some(mesh) = &self.skinned_mesh {
            mesh.validate_against(&self.skeleton)?;
        }
        let mut clip_names: Vec<&str> = Vec::new();
        for clip in &self.clips {
            clip.validate()?;
            if clip_names.contains(&clip.name.as_str()) {
                return Err(RigStudioError::Invalid(format!(
                    "duplicate bone clip '{}'",
                    clip.name
                )));
            }
            clip_names.push(&clip.name);
            for track in &clip.tracks {
                if self.skeleton.bone(&track.bone).is_none() {
                    return Err(RigStudioError::Invalid(format!(
                        "clip '{}' track references unknown bone '{}'",
                        clip.name, track.bone
                    )));
                }
            }
        }
        if let Some(active) = &self.active_clip {
            if !clip_names.contains(&active.as_str()) {
                return Err(RigStudioError::Invalid(format!(
                    "active clip '{active}' is not defined"
                )));
            }
        }
        Ok(())
    }

    /// World origin per bone under `pose` (`None` = the
    /// selected instance's pose), via the one C04 FK evaluation
    /// over the selected definition's skeleton (TASK-258). An
    /// unmigrated legacy state falls back to its flat fields.
    pub fn world_positions(
        &self,
        pose: Option<&Pose>,
    ) -> Result<BTreeMap<StableId, Vec2>, RigStudioError> {
        let (skeleton, effective) = match self.selected_pair() {
            Some((def, inst)) => (&def.skeleton, pose.unwrap_or(&inst.pose)),
            None => (&self.skeleton, pose.unwrap_or(&self.pose)),
        };
        let world = evaluate_fk(skeleton, Some(effective))?;
        Ok(world
            .iter()
            .map(|(id, a)| (id.clone(), Vec2::new(a.e, a.f)))
            .collect())
    }

    /// World frame per bone under `pose` (`None` = the selected
    /// instance's pose): translation plus world rotation in radians,
    /// from the same single C04 FK evaluation as [`Self::world_positions`].
    /// TASK-758: the studio viewport draws each bone's orientation so a
    /// rotation override is visible even on a leaf bone (no descendants
    /// whose position would move).
    pub fn world_frames(
        &self,
        pose: Option<&Pose>,
    ) -> Result<BTreeMap<StableId, (Vec2, f32)>, RigStudioError> {
        let (skeleton, effective) = match self.selected_pair() {
            Some((def, inst)) => (&def.skeleton, pose.unwrap_or(&inst.pose)),
            None => (&self.skeleton, pose.unwrap_or(&self.pose)),
        };
        let world = evaluate_fk(skeleton, Some(effective))?;
        Ok(world
            .iter()
            .map(|(id, a)| (id.clone(), (Vec2::new(a.e, a.f), a.b.atan2(a.a))))
            .collect())
    }

    /// Set one bone's pose rotation override on the selected
    /// instance, snapped in Rust (`snap_rad <= 0` disables
    /// snapping). Other channels of an existing override are
    /// preserved. Canonical write (TASK-258): the instance
    /// registry entry is edited, then the view is refreshed.
    pub fn set_bone_rotation(
        &mut self,
        bone: &StableId,
        rotation_rad: f32,
        snap_rad: f32,
    ) -> Result<(), RigStudioError> {
        self.ensure_registry();
        let (def_id, inst_id) = self.selected_ids()?;
        if self.definition(&def_id)?.skeleton.bone(bone).is_none() {
            return Err(RigStudioError::Invalid(format!("unknown bone '{bone}'")));
        }
        let rotation_rad = snap(rotation_rad, snap_rad)?;
        let entry = self
            .instance_mut(&inst_id)?
            .pose
            .overrides
            .entry(bone.clone())
            .or_default();
        entry.rotation_rad = Some(rotation_rad);
        self.refresh_compat_view();
        self.validate()
    }

    /// Set one bone's pose translation override (parent space)
    /// on the selected instance, snapped in Rust (TASK-258
    /// canonical write).
    pub fn set_bone_translation(
        &mut self,
        bone: &StableId,
        x: f32,
        y: f32,
        snap_units: f32,
    ) -> Result<(), RigStudioError> {
        self.ensure_registry();
        let (def_id, inst_id) = self.selected_ids()?;
        if self.definition(&def_id)?.skeleton.bone(bone).is_none() {
            return Err(RigStudioError::Invalid(format!("unknown bone '{bone}'")));
        }
        let translation =
            crate::composition::RigPoint::new(snap(x, snap_units)?, snap(y, snap_units)?);
        let entry = self
            .instance_mut(&inst_id)?
            .pose
            .overrides
            .entry(bone.clone())
            .or_default();
        entry.translation = Some(translation);
        self.refresh_compat_view();
        self.validate()
    }

    /// Set one bone's pose scale override (parent space) on the
    /// selected instance, snapped in Rust (TASK-824: the third
    /// TRS channel of a pose key, mirroring
    /// [`Self::set_bone_translation`]). Other channels of an
    /// existing override are preserved. A snapped-to-zero or
    /// non-finite component is rejected before any write, so a
    /// bad edit leaves the state untouched.
    pub fn set_bone_scale(
        &mut self,
        bone: &StableId,
        x: f32,
        y: f32,
        snap_units: f32,
    ) -> Result<(), RigStudioError> {
        self.ensure_registry();
        let (def_id, inst_id) = self.selected_ids()?;
        if self.definition(&def_id)?.skeleton.bone(bone).is_none() {
            return Err(RigStudioError::Invalid(format!("unknown bone '{bone}'")));
        }
        let scale = Vec2::new(snap(x, snap_units)?, snap(y, snap_units)?);
        if !scale.x.is_finite() || !scale.y.is_finite() || scale.x == 0.0 || scale.y == 0.0 {
            return Err(RigStudioError::Invalid(format!(
                "bone scale must be finite and non-zero (got {scale:?})"
            )));
        }
        let entry = self
            .instance_mut(&inst_id)?
            .pose
            .overrides
            .entry(bone.clone())
            .or_default();
        entry.scale = Some(scale);
        self.refresh_compat_view();
        self.validate()
    }

    /// Replace one bone's *rest* transform in the selected
    /// definition's skeleton (TASK-824: the base definition a
    /// pose or clip key overrides). This is the shared base
    /// correction: instants without an override for the bone
    /// move with it, while an authored pose override or clip
    /// key for the bone keeps its value (field-wise precedence
    /// in `Skeleton::effective_local`) — editing rest never
    /// rewrites keys. Unknown bones and invalid transforms are
    /// rejected by `Skeleton::set_rest` before any write.
    pub fn set_bone_rest(
        &mut self,
        bone: &StableId,
        rest: BoneLocalTransform,
    ) -> Result<(), RigStudioError> {
        self.ensure_registry();
        let def_id = self.selected_ids()?.0;
        self.definition_mut(&def_id)?
            .skeleton
            .set_rest(bone, rest)?;
        self.refresh_compat_view();
        self.validate()
    }

    /// Remove one bone's pose override entry from the selected
    /// instance (TASK-824: restoring that bone to its rest base;
    /// restoring a whole chain is clearing each of its bones).
    /// An absent entry is a successful no-op; an unknown bone
    /// is rejected loud. Rest, clips, weights, skins, slots and
    /// every other bone's override are untouched.
    pub fn clear_bone_pose_override(&mut self, bone: &StableId) -> Result<(), RigStudioError> {
        self.ensure_registry();
        let (def_id, inst_id) = self.selected_ids()?;
        if self.definition(&def_id)?.skeleton.bone(bone).is_none() {
            return Err(RigStudioError::Invalid(format!("unknown bone '{bone}'")));
        }
        self.instance_mut(&inst_id)?.pose.overrides.remove(bone);
        self.refresh_compat_view();
        self.validate()
    }

    /// Move the selected instance's first IK goal target and
    /// re-solve (C05): its stored pose becomes the solution
    /// over its current pose (TASK-258 canonical write).
    /// Returns the solver report for the status readout.
    pub fn set_ik_target(&mut self, target: (f32, f32)) -> Result<IkResult, RigStudioError> {
        self.ensure_registry();
        let inst_id = self.selected_ids()?.1;
        if self.instance(&inst_id)?.ik_goals.is_empty() {
            return Err(RigStudioError::Invalid(
                "this rig has no IK goal to edit".to_string(),
            ));
        }
        self.apply_ik_goal_target(0, target)
    }

    /// Move the IK goal whose effector is `effector` and
    /// re-solve (TASK-824: chains are addressed by their stable
    /// effector identity, so several chains — both arms, both
    /// legs — stay independent instead of sharing the first
    /// goal's target). An effector with no goal is rejected
    /// loud before any write. Returns that goal's solver
    /// report; an unreachable target still commits the clamped
    /// solution, exactly like [`Self::set_ik_target`] — callers
    /// that must not persist an approximation gate on
    /// [`Self::preview_ik_target`] first.
    pub fn set_ik_target_for_effector(
        &mut self,
        effector: &StableId,
        target: (f32, f32),
    ) -> Result<IkResult, RigStudioError> {
        self.ensure_registry();
        let inst_id = self.selected_ids()?.1;
        let index = self
            .instance(&inst_id)?
            .ik_goals
            .iter()
            .position(|g| &g.effector == effector)
            .ok_or_else(|| {
                RigStudioError::Invalid(format!("no IK goal for effector '{effector}'"))
            })?;
        self.apply_ik_goal_target(index, target)
    }

    /// Shared commit core for goal-target edits: set goal
    /// `index`'s target, re-solve every goal in declared order
    /// over the current pose, store goals + solution pose.
    fn apply_ik_goal_target(
        &mut self,
        index: usize,
        target: (f32, f32),
    ) -> Result<IkResult, RigStudioError> {
        if !target.0.is_finite() || !target.1.is_finite() {
            return Err(RigStudioError::Invalid(
                "ik target must be finite".to_string(),
            ));
        }
        self.ensure_registry();
        let inst_id = self.selected_ids()?.1;
        let (skeleton, pose) = {
            let (def, inst) = self.resolve_instance(&inst_id)?;
            (def.skeleton.clone(), inst.pose.clone())
        };
        let mut goals = self.instance(&inst_id)?.ik_goals.clone();
        let goal = goals.get_mut(index).ok_or_else(|| {
            RigStudioError::Invalid("this rig has no IK goal to edit".to_string())
        })?;
        goal.target = crate::composition::RigPoint::new(target.0, target.1);
        let solution = solve_rig(
            &skeleton,
            Some(&pose),
            &crate::geometry::Affine2D::identity(),
            &goals,
            &[],
            crate::rig_ik::DEFAULT_IK_TOLERANCE,
        )?;
        let report = solution
            .ik
            .get(index)
            .cloned()
            .ok_or_else(|| RigStudioError::Invalid("ik produced no report".to_string()))?;
        let inst = self.instance_mut(&inst_id)?;
        inst.ik_goals = goals;
        inst.pose = solution.pose;
        self.refresh_compat_view();
        self.validate()?;
        Ok(report)
    }

    /// Solve a prospective target for `effector`'s goal over
    /// the current pose *without mutating this state*
    /// (TASK-824): the report carries the status, the clamped
    /// target, the achieved point and the error, so an
    /// unreachable request can be shown its distance and
    /// refused before anything is persisted. An unmigrated
    /// legacy state falls back to its flat fields, mirroring
    /// [`Self::sample_active_clip`].
    pub fn preview_ik_target(
        &self,
        effector: &StableId,
        target: (f32, f32),
    ) -> Result<IkResult, RigStudioError> {
        if !target.0.is_finite() || !target.1.is_finite() {
            return Err(RigStudioError::Invalid(
                "ik target must be finite".to_string(),
            ));
        }
        let (skeleton, pose, mut goals) = match self.selected_pair() {
            Some((def, inst)) => (
                def.skeleton.clone(),
                inst.pose.clone(),
                inst.ik_goals.clone(),
            ),
            None => (
                self.skeleton.clone(),
                self.pose.clone(),
                self.ik_goals.clone(),
            ),
        };
        let index = goals
            .iter()
            .position(|g| &g.effector == effector)
            .ok_or_else(|| {
                RigStudioError::Invalid(format!("no IK goal for effector '{effector}'"))
            })?;
        goals[index].target = crate::composition::RigPoint::new(target.0, target.1);
        let solution = solve_rig(
            &skeleton,
            Some(&pose),
            &crate::geometry::Affine2D::identity(),
            &goals,
            &[],
            crate::rig_ik::DEFAULT_IK_TOLERANCE,
        )?;
        solution
            .ik
            .get(index)
            .cloned()
            .ok_or_else(|| RigStudioError::Invalid("ik produced no report".to_string()))
    }

    /// Flip the bend side of `effector`'s goal and re-solve at
    /// its current target (TASK-824): root and effector stay
    /// put, the middle joint mirrors across the root→target
    /// line (the oriented-area sign flips). `Pole` goals
    /// materialise as the explicit side opposite the middle
    /// joint's current side. Returns the goal's solver report.
    pub fn invert_ik_bend(&mut self, effector: &StableId) -> Result<IkResult, RigStudioError> {
        self.ensure_registry();
        let inst_id = self.selected_ids()?.1;
        let (skeleton, pose) = {
            let (def, inst) = self.resolve_instance(&inst_id)?;
            (def.skeleton.clone(), inst.pose.clone())
        };
        let mut goals = self.instance(&inst_id)?.ik_goals.clone();
        let index = goals
            .iter()
            .position(|g| &g.effector == effector)
            .ok_or_else(|| {
                RigStudioError::Invalid(format!("no IK goal for effector '{effector}'"))
            })?;
        goals[index].bend = inverted_bend(&skeleton, &pose, &goals[index])?;
        let solution = solve_rig(
            &skeleton,
            Some(&pose),
            &crate::geometry::Affine2D::identity(),
            &goals,
            &[],
            crate::rig_ik::DEFAULT_IK_TOLERANCE,
        )?;
        let report = solution
            .ik
            .get(index)
            .cloned()
            .ok_or_else(|| RigStudioError::Invalid("ik produced no report".to_string()))?;
        let inst = self.instance_mut(&inst_id)?;
        inst.ik_goals = goals;
        inst.pose = solution.pose;
        self.refresh_compat_view();
        self.validate()?;
        Ok(report)
    }

    /// Bind lengths of `effector`'s chain (TASK-824): the
    /// root→middle and middle→effector pivot distances under
    /// the rest pose, computed exactly as the C05 solver
    /// measures its base segments. Pose edits and IK solves
    /// must preserve both lengths; their sum is the chain's
    /// maximum reach and `|l1 − l2|` its minimum.
    pub fn ik_chain_lengths(&self, effector: &StableId) -> Result<IkChainLengths, RigStudioError> {
        let (skeleton, goals) = match self.selected_pair() {
            Some((def, inst)) => (&def.skeleton, inst.ik_goals.as_slice()),
            None => (&self.skeleton, self.ik_goals.as_slice()),
        };
        let goal = goals
            .iter()
            .find(|g| &g.effector == effector)
            .ok_or_else(|| {
                RigStudioError::Invalid(format!("no IK goal for effector '{effector}'"))
            })?;
        let world = evaluate_fk(skeleton, None)?;
        // Pivot-applied joint points, mirroring the solver:
        // root/middle at their rest pivots, effector at its
        // goal-local point inside its own frame.
        let joint = |bone: &StableId| -> Result<Vec2, RigStudioError> {
            let eff = skeleton.effective_local(bone, None)?;
            Ok(world[bone].apply(Vec2::new(eff.pivot.x, eff.pivot.y)))
        };
        let p0 = joint(&goal.root)?;
        let p1 = joint(&goal.middle)?;
        let p_eff =
            world[&goal.effector].apply(Vec2::new(goal.effector_local.x, goal.effector_local.y));
        Ok(IkChainLengths {
            root: goal.root.clone(),
            middle: goal.middle.clone(),
            effector: goal.effector.clone(),
            l1: ((p1.x - p0.x).powi(2) + (p1.y - p0.y).powi(2)).sqrt(),
            l2: ((p_eff.x - p1.x).powi(2) + (p_eff.y - p1.y).powi(2)).sqrt(),
        })
    }

    /// Select the active skin on the selected instance (C06);
    /// fails loud when absent from its definition (TASK-258).
    pub fn set_active_skin(&mut self, skin: &StableId) -> Result<(), RigStudioError> {
        self.ensure_registry();
        let (def_id, inst_id) = self.selected_ids()?;
        if !self
            .definition(&def_id)?
            .slot_rig
            .skins
            .iter()
            .any(|s| &s.id == skin)
        {
            return Err(RigStudioError::Invalid(format!("unknown skin '{skin}'")));
        }
        self.instance_mut(&inst_id)?.active_skin = skin.clone();
        self.refresh_compat_view();
        self.validate()
    }

    /// Set one bone's raw influence on one vertex (C07): the
    /// stored list is renormalised to sum 1 by
    /// [`VertexWeights::normalized`], never clamped silently.
    pub fn set_vertex_weight(
        &mut self,
        vertex: usize,
        bone: &StableId,
        raw_weight: f32,
    ) -> Result<(), RigStudioError> {
        if !raw_weight.is_finite() || raw_weight < 0.0 {
            return Err(RigStudioError::Invalid(format!(
                "weight must be finite and >= 0 (got {raw_weight})"
            )));
        }
        // TASK-258: weights live on the definition (shared by
        // every instance), so the canonical edit targets the
        // selected instance's definition registry entry.
        // TASK-760: the bone is validated against the definition
        // skeleton before any write, so a rejected edit (unknown
        // bone) preserves the whole state (TASK-234 atomicity)
        // instead of mutating the mesh and only failing the
        // post-edit validation.
        self.ensure_registry();
        let def_id = self.selected_ids()?.0;
        if self.definition(&def_id)?.skeleton.bone(bone).is_none() {
            return Err(RigStudioError::Invalid(format!("unknown bone '{bone}'")));
        }
        {
            let mesh = self
                .definition_mut(&def_id)?
                .skinned_mesh
                .as_mut()
                .ok_or_else(|| {
                    RigStudioError::Invalid("this rig has no skinned mesh".to_string())
                })?;
            let current = mesh
                .weights
                .get(vertex)
                .ok_or_else(|| RigStudioError::Invalid(format!("vertex {vertex} out of range")))?;
            let mut raw: Vec<BoneWeight> = current
                .influences
                .iter()
                .filter(|i| i.bone != *bone)
                .cloned()
                .collect();
            raw.push(BoneWeight::new(bone.clone(), raw_weight));
            let normalized = VertexWeights::normalized(vertex, raw)?;
            mesh.weights[vertex] = normalized;
        }
        self.refresh_compat_view();
        self.validate()
    }

    /// Generate a walk cycle (C11) and bake it to an editable
    /// clip at 30 fps on the selected instance, loaded as its
    /// active clip (TASK-258 canonical write).
    pub fn generate_walk_clip(&mut self, clip_name: &str) -> Result<(), RigStudioError> {
        self.ensure_registry();
        let inst_id = self.selected_ids()?.1;
        let (skeleton, joint_limits) = {
            let (def, _) = self.resolve_instance(&inst_id)?;
            (def.skeleton.clone(), def.joint_limits.clone())
        };
        let terrain_y = skeleton
            .bones
            .iter()
            .find(|b| matches!(b.role, BoneRoleKind::Foot | BoneRoleKind::Paw))
            .and_then(|foot| {
                self.world_positions(None)
                    .ok()
                    .and_then(|w| w.get(&foot.id).copied())
            })
            .map(|p| p.y)
            .unwrap_or(0.0);
        let limits = if joint_limits.is_empty() {
            None
        } else {
            Some(&joint_limits)
        };
        let generator = MotionGenerator::walk(
            &skeleton,
            limits,
            GaitParams::default(),
            Terrain::flat(terrain_y),
        )?;
        let clip = generator.bake(clip_name, 30.0)?;
        let inst = self.instance_mut(&inst_id)?;
        match inst.clips.iter_mut().find(|c| c.name == clip.name) {
            Some(existing) => *existing = clip,
            None => inst.clips.push(clip),
        }
        inst.active_clip = Some(clip_name.to_string());
        self.refresh_compat_view();
        self.validate()
    }

    /// Load a clip in the selected instance's timeline
    /// (`None`/empty clears it; TASK-258 canonical write).
    pub fn set_active_clip(&mut self, clip_name: Option<&str>) -> Result<(), RigStudioError> {
        self.ensure_registry();
        let inst_id = self.selected_ids()?.1;
        let inst = self.instance_mut(&inst_id)?;
        match clip_name {
            None | Some("") => inst.active_clip = None,
            Some(name) => {
                if !inst.clips.iter().any(|c| c.name == name) {
                    return Err(RigStudioError::Invalid(format!(
                        "unknown bone clip '{name}'"
                    )));
                }
                inst.active_clip = Some(name.to_string());
            }
        }
        self.refresh_compat_view();
        self.validate()
    }

    /// Edit a rotation key's value ("editar curva" in the
    /// timeline): replaces `rotation_rad`, then revalidates.
    pub fn edit_clip_rotation_key(
        &mut self,
        clip_name: &str,
        bone: &StableId,
        key_index: usize,
        rotation_rad: f32,
    ) -> Result<(), RigStudioError> {
        if !rotation_rad.is_finite() {
            return Err(RigStudioError::Invalid(
                "rotation key value must be finite".to_string(),
            ));
        }
        self.ensure_registry();
        let inst_id = self.selected_ids()?.1;
        let clip = self
            .instance_mut(&inst_id)?
            .clips
            .iter_mut()
            .find(|c| c.name == clip_name)
            .ok_or_else(|| RigStudioError::Invalid(format!("unknown bone clip '{clip_name}'")))?;
        let track = clip
            .tracks
            .iter_mut()
            .find(|t| t.bone == *bone)
            .ok_or_else(|| {
                RigStudioError::Invalid(format!(
                    "clip '{clip_name}' has no track for bone '{bone}'"
                ))
            })?;
        let key = track.rotation.get_mut(key_index).ok_or_else(|| {
            RigStudioError::Invalid(format!(
                "clip '{clip_name}' bone '{bone}' has no rotation key {key_index}"
            ))
        })?;
        key.rotation_rad = rotation_rad;
        self.refresh_compat_view();
        self.validate()
    }

    /// Edit a translation key's value (TASK-824: the
    /// translation peer of [`Self::edit_clip_rotation_key`]):
    /// replaces `translation`, then revalidates. Only that
    /// key changes — neighbouring keys and other channels
    /// keep their values.
    pub fn edit_clip_translation_key(
        &mut self,
        clip_name: &str,
        bone: &StableId,
        key_index: usize,
        translation: crate::composition::RigPoint,
    ) -> Result<(), RigStudioError> {
        if !translation.x.is_finite() || !translation.y.is_finite() {
            return Err(RigStudioError::Invalid(
                "translation key value must be finite".to_string(),
            ));
        }
        self.ensure_registry();
        let inst_id = self.selected_ids()?.1;
        let clip = self
            .instance_mut(&inst_id)?
            .clips
            .iter_mut()
            .find(|c| c.name == clip_name)
            .ok_or_else(|| RigStudioError::Invalid(format!("unknown bone clip '{clip_name}'")))?;
        let track = clip
            .tracks
            .iter_mut()
            .find(|t| t.bone == *bone)
            .ok_or_else(|| {
                RigStudioError::Invalid(format!(
                    "clip '{clip_name}' has no track for bone '{bone}'"
                ))
            })?;
        let key = track.translation.get_mut(key_index).ok_or_else(|| {
            RigStudioError::Invalid(format!(
                "clip '{clip_name}' bone '{bone}' has no translation key {key_index}"
            ))
        })?;
        key.translation = translation;
        self.refresh_compat_view();
        self.validate()
    }

    /// Edit a scale key's value (TASK-824: the scale peer of
    /// [`Self::edit_clip_rotation_key`]): replaces `scale`,
    /// then revalidates. A zero component is rejected before
    /// any write. Only that key changes — neighbouring keys
    /// and other channels keep their values.
    pub fn edit_clip_scale_key(
        &mut self,
        clip_name: &str,
        bone: &StableId,
        key_index: usize,
        scale: Vec2,
    ) -> Result<(), RigStudioError> {
        if !scale.x.is_finite() || !scale.y.is_finite() || scale.x == 0.0 || scale.y == 0.0 {
            return Err(RigStudioError::Invalid(
                "scale key value must be finite and non-zero".to_string(),
            ));
        }
        self.ensure_registry();
        let inst_id = self.selected_ids()?.1;
        let clip = self
            .instance_mut(&inst_id)?
            .clips
            .iter_mut()
            .find(|c| c.name == clip_name)
            .ok_or_else(|| RigStudioError::Invalid(format!("unknown bone clip '{clip_name}'")))?;
        let track = clip
            .tracks
            .iter_mut()
            .find(|t| t.bone == *bone)
            .ok_or_else(|| {
                RigStudioError::Invalid(format!(
                    "clip '{clip_name}' has no track for bone '{bone}'"
                ))
            })?;
        let key = track.scale.get_mut(key_index).ok_or_else(|| {
            RigStudioError::Invalid(format!(
                "clip '{clip_name}' bone '{bone}' has no scale key {key_index}"
            ))
        })?;
        key.scale = scale;
        self.refresh_compat_view();
        self.validate()
    }

    /// Sample the selected instance's active clip at `t_ms`
    /// (C08) without mutating; an unmigrated legacy state
    /// falls back to its flat fields (TASK-258).
    pub fn sample_active_clip(&self, t_ms: f32) -> Result<Option<Pose>, RigStudioError> {
        let (active, clips) = match self.selected_pair() {
            Some((_, inst)) => (inst.active_clip.as_ref(), inst.clips.as_slice()),
            None => (self.active_clip.as_ref(), self.clips.as_slice()),
        };
        let Some(name) = active else {
            return Ok(None);
        };
        let clip = clips
            .iter()
            .find(|c| &c.name == name)
            .ok_or_else(|| RigStudioError::Invalid(format!("unknown bone clip '{name}'")))?;
        Ok(Some(clip.sample(t_ms)?))
    }

    /// Typed projection of the selected instance's active clip
    /// for the animation tracks window (TASK-761). One row per
    /// (track, channel) with keys present, keyed by bone
    /// [`StableId`]; the bone display name rides along as
    /// presentation data only, so renaming a bone (or switching
    /// UI language) can never change a track's identity.
    /// Rotation rows are the editable lanes; every other channel
    /// row — in the baked walk, the pelvis translation row — is
    /// marked `query_only` (consultation). `Ok(None)` when no
    /// clip is active. An unmigrated legacy state falls back to
    /// its flat fields, mirroring [`Self::sample_active_clip`].
    pub fn animation_tracks(&self) -> Result<Option<AnimationTracksView>, RigStudioError> {
        let (skeleton, active, clips) = match self.selected_pair() {
            Some((def, inst)) => (
                &def.skeleton,
                inst.active_clip.as_ref(),
                inst.clips.as_slice(),
            ),
            None => (
                &self.skeleton,
                self.active_clip.as_ref(),
                self.clips.as_slice(),
            ),
        };
        let Some(name) = active else {
            return Ok(None);
        };
        let clip = clips
            .iter()
            .find(|c| &c.name == name)
            .ok_or_else(|| RigStudioError::Invalid(format!("unknown bone clip '{name}'")))?;
        let bone_name = |id: &StableId| {
            skeleton
                .bones
                .iter()
                .find(|b| &b.id == id)
                .map(|b| b.name.clone())
                .unwrap_or_default()
        };
        let mut tracks = Vec::new();
        for track in &clip.tracks {
            let channels: [(ClipChannel, Vec<AnimationTrackKey>); 3] = [
                (
                    ClipChannel::Rotation,
                    track
                        .rotation
                        .iter()
                        .map(|k| AnimationTrackKey {
                            time_ms: k.time_ms,
                            rotation_rad: Some(k.rotation_rad),
                            translation: None,
                            scale: None,
                        })
                        .collect(),
                ),
                (
                    ClipChannel::Translation,
                    track
                        .translation
                        .iter()
                        .map(|k| AnimationTrackKey {
                            time_ms: k.time_ms,
                            rotation_rad: None,
                            translation: Some(k.translation),
                            scale: None,
                        })
                        .collect(),
                ),
                (
                    ClipChannel::Scale,
                    track
                        .scale
                        .iter()
                        .map(|k| AnimationTrackKey {
                            time_ms: k.time_ms,
                            rotation_rad: None,
                            translation: None,
                            scale: Some(k.scale),
                        })
                        .collect(),
                ),
            ];
            for (channel, keys) in channels {
                if keys.is_empty() {
                    continue;
                }
                tracks.push(AnimationTrackRow {
                    bone: track.bone.clone(),
                    bone_name: bone_name(&track.bone),
                    channel,
                    query_only: channel != ClipChannel::Rotation,
                    keys,
                });
            }
        }
        Ok(Some(AnimationTracksView {
            clip_name: clip.name.clone(),
            duration_ms: clip.duration_ms,
            loop_mode: clip.loop_mode,
            tracks,
        }))
    }
}

/// Bind lengths of one IK chain (TASK-824): root, middle and
/// effector identities plus the two rest-pose segment lengths
/// the C05 solver measures (`l1 + l2` is the maximum reach,
/// `|l1 − l2|` the minimum).
#[derive(Debug, Clone, PartialEq)]
pub struct IkChainLengths {
    /// Chain root bone.
    pub root: StableId,
    /// Middle bone.
    pub middle: StableId,
    /// Effector bone (the goal's addressing identity).
    pub effector: StableId,
    /// Root→middle pivot distance under rest.
    pub l1: f32,
    /// Middle→effector pivot distance under rest.
    pub l2: f32,
}

/// One typed key inside an [`AnimationTrackRow`] (TASK-761):
/// exactly the channel field of the row's channel is `Some`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationTrackKey {
    /// Key time in milliseconds from clip start.
    pub time_ms: f32,
    /// Rotation value (radians) on rotation rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation_rad: Option<f32>,
    /// Translation value (parent space) on translation rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation: Option<crate::composition::RigPoint>,
    /// Scale value on scale rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<Vec2>,
}

/// One (bone, channel) lane of the animation tracks window
/// (TASK-761). Identity is `bone` ([`StableId`]); `bone_name` is
/// display data only. `query_only` rows (every non-rotation
/// channel, e.g. the baked pelvis translation) are consultation
/// lanes in this window, never key-edit surfaces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationTrackRow {
    /// Bone this lane animates (stable identity).
    pub bone: StableId,
    /// Bone display name at projection time (presentation only).
    pub bone_name: String,
    /// Typed animation channel of this lane.
    pub channel: ClipChannel,
    /// Consultation lane when `true` (non-rotation channels).
    pub query_only: bool,
    /// Typed keys of this lane, in clip order.
    pub keys: Vec<AnimationTrackKey>,
}

/// The active clip as the animation tracks window consumes it
/// (TASK-761): clip identity, duration and loop mode plus the
/// typed per-channel track rows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationTracksView {
    /// Active clip name.
    pub clip_name: String,
    /// Clip duration in milliseconds.
    pub duration_ms: f32,
    /// How sample times outside `[0, duration]` resolve.
    pub loop_mode: LoopMode,
    /// Typed track rows (rotation lanes first per bone, in clip
    /// track order).
    pub tracks: Vec<AnimationTrackRow>,
}

impl SceneDocument {
    /// The persisted rig studio state, when this document has one
    /// (absent key or malformed stored value both yield `None`,
    /// mirroring `animation_clips()`; the raw value stays
    /// preserved in `extension_data` either way).
    pub fn rig_studio(&self) -> Option<RigStudioState> {
        match self.extension_data.get(RIG_STUDIO_KEY) {
            // Legacy v1 documents migrate to v2 on read
            // (definition + default instance extracted, ids
            // kept); v2 states get their view refreshed from
            // the canonical registries (TASK-258).
            Some(value) => serde_json::from_value::<RigStudioState>(value.clone())
                .ok()
                .map(|s: RigStudioState| s.normalized()),
            None => None,
        }
    }

    /// Store (or with `None`, remove) the rig studio state. An
    /// invalid state is still stored verbatim — validation is the
    /// command/bridge gate, mirroring `set_animation_clips`.
    pub fn set_rig_studio(&mut self, state: Option<RigStudioState>) {
        match state {
            None => {
                self.extension_data.remove(RIG_STUDIO_KEY);
            }
            Some(mut state) => {
                // TASK-258: persist the canonical v2 registries
                // with the compatibility view derived from them
                // (legacy registry-less states migrate here).
                state.sync_or_migrate();
                if let Ok(value) = serde_json::to_value(&state) {
                    self.extension_data
                        .insert(RIG_STUDIO_KEY.to_string(), value);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn biped() -> RigStudioState {
        RigStudioState::from_template(
            RigTemplateKind::Biped,
            &RigTemplateParams {
                size: 180.0,
                segments: 2,
                limb_pairs: 0,
                limb_segments: 0,
            },
            7,
        )
        .unwrap()
    }

    #[test]
    fn create_from_template_carries_roles_skin_ik_and_mesh() {
        let state = biped();
        assert!(state.skeleton.bones.len() > 10);
        assert!(
            state
                .skeleton
                .bones
                .iter()
                .any(|b| b.role == BoneRoleKind::Hand && b.side == Side::Left)
        );
        assert_eq!(state.ik_goals.len(), 1);
        assert_eq!(state.ik_goals[0].effector.as_str(), "hand_left");
        let mesh = state.skinned_mesh.as_ref().expect("default mesh");
        assert_eq!(mesh.weights.len(), state.skeleton.bones.len());
        state.validate().unwrap();
    }

    #[test]
    fn document_roundtrip_preserves_state_and_none_removes_key() {
        let mut doc = SceneDocument::default();
        assert!(doc.rig_studio().is_none());
        let state = biped();
        doc.set_rig_studio(Some(state.clone()));
        let json = serde_json::to_string(&doc).unwrap();
        assert!(json.contains(RIG_STUDIO_KEY));
        let back: SceneDocument = serde_json::from_str(&json).unwrap();
        assert_eq!(back.rig_studio(), Some(state));
        let mut cleared = back;
        cleared.set_rig_studio(None);
        assert!(!cleared.extension_data.contains_key(RIG_STUDIO_KEY));
    }

    #[test]
    fn rotation_snaps_in_rust_and_unknown_bone_fails_loud() {
        let mut state = biped();
        let bone = StableId::new("hand_left");
        state.set_bone_rotation(&bone, 0.30, 0.25).unwrap();
        let applied = state.pose.overrides[&bone].rotation_rad.unwrap();
        assert!(
            (applied - 0.25).abs() < 1e-6,
            "snapped to 0.25, got {applied}"
        );
        assert!(
            state
                .set_bone_rotation(&StableId::new("nope"), 0.1, 0.0)
                .is_err()
        );
    }

    #[test]
    fn ik_target_reposes_effector_chain() {
        let mut state = biped();
        let before = state
            .world_positions(None)
            .unwrap()
            .get(&StableId::new("hand_left"))
            .copied()
            .unwrap();
        // Reachable-ish target in front of the rest hand.
        let report = state
            .set_ik_target((before.x + 25.0, before.y - 20.0))
            .unwrap();
        assert!(report.error < 30.0, "ik error {}", report.error);
        let after = state
            .world_positions(None)
            .unwrap()
            .get(&StableId::new("hand_left"))
            .copied()
            .unwrap();
        assert!(
            (after.x - before.x).abs() > 1.0 || (after.y - before.y).abs() > 1.0,
            "hand must move under IK: {before:?} -> {after:?}"
        );
    }

    #[test]
    fn vertex_weight_renormalises_to_one() {
        let mut state = biped();
        // Reweight an existing influence of vertex 0 (C07 caps a
        // vertex at MAX_INFLUENCES_PER_VERTEX; adding past the cap
        // fails loud instead of dropping an influence silently).
        let dominant = state.skinned_mesh.as_ref().unwrap().weights[0]
            .influences
            .iter()
            .max_by(|a, b| a.weight.total_cmp(&b.weight))
            .unwrap()
            .bone
            .clone();
        state.set_vertex_weight(0, &dominant, 3.0).unwrap();
        let mesh = state.skinned_mesh.as_ref().unwrap();
        let sum: f32 = mesh.weights[0].influences.iter().map(|i| i.weight).sum();
        assert!((sum - 1.0).abs() < 1e-4, "weights sum to {sum}");
        let applied = mesh.weights[0]
            .influences
            .iter()
            .find(|i| i.bone == dominant)
            .unwrap()
            .weight;
        assert!(applied > 0.5, "dominant bone renormalised up: {applied}");
        assert!(state.set_vertex_weight(0, &dominant, -1.0).is_err());
    }

    #[test]
    fn task760_invalid_vertex_weight_preserves_state() {
        // TASK-760 AC2: a rejected weight edit (negative, non-finite,
        // unknown bone, out-of-range vertex) leaves the whole state
        // byte-identical — validation happens before any write, so
        // the caller never observes a half-applied mesh.
        let mut state = biped();
        let dominant = state.skinned_mesh.as_ref().unwrap().weights[0]
            .influences
            .iter()
            .max_by(|a, b| a.weight.total_cmp(&b.weight))
            .unwrap()
            .bone
            .clone();
        let before = state.clone();
        assert!(state.set_vertex_weight(0, &dominant, -1.0).is_err());
        assert_eq!(state, before, "negative weight mutated state");
        assert!(state.set_vertex_weight(0, &dominant, f32::NAN).is_err());
        assert_eq!(state, before, "NaN weight mutated state");
        // Unknown bone on a vertex with spare influence capacity:
        // the edit must fail on the bone check, not slip past the
        // influence cap and mutate the mesh before validation.
        let def_id = state.definitions[0].id.clone();
        state
            .definition_mut(&def_id)
            .unwrap()
            .skinned_mesh
            .as_mut()
            .unwrap()
            .weights[0] = crate::skinning::VertexWeights::rigid(dominant.clone());
        state.refresh_compat_view();
        state.validate().unwrap();
        let before = state.clone();
        assert!(
            state
                .set_vertex_weight(0, &StableId::new("no_such_bone"), 1.0)
                .is_err()
        );
        assert_eq!(state, before, "unknown-bone weight mutated state");
        assert!(
            state.set_vertex_weight(9999, &dominant, 1.0).is_err(),
            "out-of-range vertex must fail"
        );
        assert_eq!(state, before, "out-of-range vertex mutated state");
    }

    #[test]
    fn task760_selection_switch_exposes_per_instance_ik_skin_and_shared_weights() {
        // TASK-760 AC1 (domain read side): switching the selected
        // instance re-derives the flat view from that instance —
        // its own IK goal target and active skin — while vertex
        // weights stay on the shared definition, visible from
        // either selection.
        let (mut state, def_id, first, second) = two_instances();
        let hand = state
            .world_positions(None)
            .unwrap()
            .get(&StableId::new("hand_left"))
            .copied()
            .unwrap();
        // Diverge IK targets per instance (second is selected).
        state.set_ik_target((hand.x + 20.0, hand.y - 10.0)).unwrap();
        let second_target = state.ik_goals[0].target;
        state.select_instance(&first).unwrap();
        state.set_ik_target((hand.x - 15.0, hand.y + 25.0)).unwrap();
        let first_target = state.ik_goals[0].target;
        assert_ne!(first_target, second_target);
        assert_eq!(state.ik_goals[0].effector.as_str(), "hand_left");
        // Diverge active skins when the template carries a second.
        let skins: Vec<StableId> = state
            .definition(&def_id)
            .unwrap()
            .slot_rig
            .skins
            .iter()
            .map(|s| s.id.clone())
            .collect();
        if skins.len() > 1 {
            state.set_active_skin(&skins[1]).unwrap();
            assert_eq!(state.active_skin, skins[1]);
        }
        let first_skin = state.active_skin.clone();
        // Weights are definition scope: editing while `second` is
        // selected is visible after switching back to `first`.
        let dominant = state.skinned_mesh.as_ref().unwrap().weights[0]
            .influences
            .iter()
            .max_by(|a, b| a.weight.total_cmp(&b.weight))
            .unwrap()
            .bone
            .clone();
        state.select_instance(&second).unwrap();
        state.set_vertex_weight(0, &dominant, 3.0).unwrap();
        let shared = state
            .definition(&def_id)
            .unwrap()
            .skinned_mesh
            .as_ref()
            .unwrap()
            .weights[0]
            .clone();
        state.select_instance(&first).unwrap();
        // Flat view now follows `first`: own IK target + skin...
        assert_eq!(state.ik_goals[0].target, first_target);
        assert_eq!(state.active_skin, first_skin);
        assert_eq!(
            state.instance(&second).unwrap().ik_goals[0].target,
            second_target,
            "second instance keeps its own IK target"
        );
        // ...while the weight edit stays on the shared definition.
        assert_eq!(
            state.skinned_mesh.as_ref().unwrap().weights[0],
            shared,
            "definition weights visible from either instance"
        );
        assert_eq!(state.definitions.len(), 1);
    }

    #[test]
    fn walk_bakes_editable_clip_and_key_edit_validates() {
        let mut state = biped();
        state.generate_walk_clip("walk").unwrap();
        let clip = state.clips.iter().find(|c| c.name == "walk").unwrap();
        assert!(clip.duration_ms > 0.0);
        assert!(!clip.tracks.is_empty());
        assert_eq!(state.active_clip.as_deref(), Some("walk"));
        let track = clip.tracks.iter().find(|t| !t.rotation.is_empty()).unwrap();
        let (bone, before) = (track.bone.clone(), track.rotation[0].rotation_rad);
        state
            .edit_clip_rotation_key("walk", &bone, 0, before + 0.5)
            .unwrap();
        let edited = state
            .clips
            .iter()
            .find(|c| c.name == "walk")
            .unwrap()
            .tracks
            .iter()
            .find(|t| t.bone == bone)
            .unwrap();
        assert!((edited.rotation[0].rotation_rad - (before + 0.5)).abs() < 1e-6);
        assert!(
            state
                .edit_clip_rotation_key("walk", &bone, 999, 0.0)
                .is_err()
        );
        let pose = state
            .sample_active_clip(100.0)
            .unwrap()
            .expect("active clip");
        assert_eq!(pose.name, "walk");
    }

    // ── TASK-762: chosen rotation key by identity, not cursor ──

    fn walk_chest_keys(state: &RigStudioState, clip_name: &str) -> Vec<(f32, f32)> {
        let clip = state
            .clips
            .iter()
            .find(|c| c.name == clip_name)
            .unwrap_or_else(|| panic!("clip {clip_name}"));
        let track = clip
            .tracks
            .iter()
            .find(|t| t.bone.as_str() == "chest")
            .expect("chest track");
        track
            .rotation
            .iter()
            .map(|k| (k.time_ms, k.rotation_rad))
            .collect()
    }

    #[test]
    fn task762_chest_key3_identity_is_index_not_cursor_time() {
        // AC1/AC3 (domain): the 10 ms scrub slider rounds key
        // times, so editing must address the chosen key by
        // (clip, bone, index) — never by the cursor instant.
        // Fractional ascending times prove the point: only key
        // 3 changes; every time and every neighbour value is
        // byte-identical afterwards.
        let mut state = biped();
        state.generate_walk_clip("walk").unwrap();
        {
            let inst = &mut state.instances[0];
            let clip = inst.clips.iter_mut().find(|c| c.name == "walk").unwrap();
            let track = clip
                .tracks
                .iter_mut()
                .find(|t| t.bone.as_str() == "chest")
                .expect("chest track");
            assert!(track.rotation.len() > 4, "chest lane needs keys past 3");
            let n = track.rotation.len() as f32;
            let span = clip.duration_ms * 0.9;
            for (i, key) in track.rotation.iter_mut().enumerate() {
                key.time_ms = span * (i as f32) / (n - 1.0) + 0.391;
            }
        }
        state.refresh_compat_view();
        let before = walk_chest_keys(&state, "walk");
        assert!(
            before.iter().any(|(t, _)| t.fract().abs() > 1e-4),
            "fixture times must be fractional: {before:?}"
        );
        state
            .edit_clip_rotation_key("walk", &StableId::new("chest"), 3, 0.37)
            .unwrap();
        let after = walk_chest_keys(&state, "walk");
        assert_eq!(after.len(), before.len(), "key count unchanged");
        for (i, (b, a)) in before.iter().zip(&after).enumerate() {
            assert_eq!(a.0, b.0, "key {i} time must not move");
            if i == 3 {
                assert!((a.1 - 0.37).abs() < 1e-6, "key 3 takes 0.37 rad");
            } else {
                assert_eq!(a.1, b.1, "neighbour key {i} untouched");
            }
        }
    }

    #[test]
    fn task762_invalid_index_unknown_clip_and_nonfinite_write_nothing() {
        // AC3 (domain): every rejected edit leaves the whole
        // studio state untouched — no partial writes.
        let mut state = biped();
        state.generate_walk_clip("walk").unwrap();
        let snapshot = state.clone();
        let chest = StableId::new("chest");
        assert!(
            state
                .edit_clip_rotation_key("walk", &chest, 999, 0.37)
                .is_err(),
            "index past the lane end must fail"
        );
        assert!(
            state
                .edit_clip_rotation_key("no-such-clip", &chest, 3, 0.37)
                .is_err(),
            "unknown clip must fail"
        );
        assert!(
            state
                .edit_clip_rotation_key("walk", &chest, 3, f32::NAN)
                .is_err(),
            "non-finite value must fail"
        );
        assert_eq!(state, snapshot, "rejected key edits mutate nothing");
    }

    #[test]
    fn task762_expired_reference_writes_named_clip_never_the_next() {
        // AC3 (domain): a reference captured for clip "walk"
        // (clip, bone, index) applied after the active clip
        // switched to "walk_b" edits "walk" only — the next
        // clip's chest lane stays byte-identical.
        let mut state = biped();
        state.generate_walk_clip("walk").unwrap();
        state.generate_walk_clip("walk_b").unwrap();
        assert_eq!(state.active_clip.as_deref(), Some("walk_b"));
        let walk_b_before: Vec<f32> = walk_chest_keys(&state, "walk_b")
            .iter()
            .map(|(_, v)| *v)
            .collect();
        state
            .edit_clip_rotation_key("walk", &StableId::new("chest"), 3, 0.37)
            .unwrap();
        let walk = walk_chest_keys(&state, "walk");
        assert!(
            (walk[3].1 - 0.37).abs() < 1e-6,
            "the named clip received the edit"
        );
        let walk_b_after: Vec<f32> = walk_chest_keys(&state, "walk_b")
            .iter()
            .map(|(_, v)| *v)
            .collect();
        assert_eq!(walk_b_before, walk_b_after, "next clip untouched");
        assert_eq!(
            state.active_clip.as_deref(),
            Some("walk_b"),
            "editing a non-active named clip does not move the playhead clip"
        );
    }

    // ── TASK-235 (R02): definition / instance / selection ──

    fn two_instances() -> (RigStudioState, StableId, StableId, StableId) {
        let mut state = biped();
        let def_id = state.definitions[0].id.clone();
        let first = state.instances[0].id.clone();
        let second = StableId::new("hero_b");
        state.add_instance(&def_id, second.clone()).unwrap();
        assert_eq!(state.selected_instance.as_ref(), Some(&second));
        (state, def_id, first, second)
    }

    #[test]
    fn ac1_two_instances_share_definition_but_poses_are_independent() {
        let (mut state, def_id, first, second) = two_instances();
        // One definition registered once: adding an instance does
        // not copy the skeleton into a second registry entry.
        assert_eq!(state.definitions.len(), 1);
        assert_eq!(state.definitions[0].id, def_id);
        assert_eq!(state.instances.len(), 2);
        assert!(state.instances.iter().all(|i| i.definition_id == def_id));

        // Pose the selected instance B; A's FK must not move.
        let a_fk_before = state.instance_world_positions(&first).unwrap();
        let hand = StableId::new("hand_left");
        // Rotate the forearm (parent of the hand): rotating the
        // hand bone itself would not move its own world origin.
        state
            .set_bone_rotation(&StableId::new("forearm_left"), 0.6, 0.0)
            .unwrap();
        let b_fk = state.instance_world_positions(&second).unwrap();
        let a_fk_after = state.instance_world_positions(&first).unwrap();
        assert_eq!(a_fk_before, a_fk_after, "editing B's pose moved A");
        assert_ne!(
            b_fk[&hand], a_fk_after[&hand],
            "B's own pose must move its hand"
        );

        // Editing the shared structure (forearm rest offset)
        // through A is reflected in both instances' FK while
        // B's pose overrides stay exactly as authored.
        let b_pose_before = state.instance(&second).unwrap().pose.clone();
        state.select_instance(&first).unwrap();
        // TASK-258: structural edits go through the canonical
        // definition registry, never the derived flat view.
        let def_id = state.definitions[0].id.clone();
        let fore = state
            .definition_mut(&def_id)
            .unwrap()
            .skeleton
            .bones
            .iter_mut()
            .find(|b| b.id.as_str() == "forearm_left")
            .expect("forearm_left");
        let old = fore.rest.translation;
        fore.rest.translation = crate::composition::RigPoint::new(old.x + 30.0, old.y);
        state.refresh_compat_view();
        let a_fk_struct = state.instance_world_positions(&first).unwrap();
        let b_fk_struct = state.instance_world_positions(&second).unwrap();
        assert_ne!(a_fk_struct[&hand], a_fk_after[&hand]);
        assert_ne!(b_fk_struct[&hand], b_fk[&hand]);
        // B's pose overrides stay exactly as authored.
        assert_eq!(state.instance(&second).unwrap().pose, b_pose_before);
        assert_eq!(state.definitions.len(), 1);
    }

    #[test]
    fn ac2_legacy_v1_document_migrates_without_loss_and_roundtrips() {
        // Build a state with clips/weights, then forge the exact
        // legacy v1 JSON shape (flat fields only, version 1) the
        // C12 writer produced.
        let mut legacy_src = biped();
        legacy_src.generate_walk_clip("walk").unwrap();
        let bone_ids: Vec<StableId> = legacy_src
            .skeleton
            .bones
            .iter()
            .map(|b| b.id.clone())
            .collect();
        let slot_ids: Vec<StableId> = legacy_src
            .slot_rig
            .slots
            .iter()
            .map(|s| s.id.clone())
            .collect();
        let mut v1 = serde_json::to_value(&legacy_src).unwrap();
        let obj = v1.as_object_mut().unwrap();
        obj.remove("definitions");
        obj.remove("instances");
        obj.remove("selected_instance");
        obj.insert(
            "format_version".to_string(),
            serde_json::json!(RIG_STUDIO_LEGACY_FORMAT_VERSION),
        );

        let mut doc = SceneDocument::default();
        doc.extension_data.insert(RIG_STUDIO_KEY.to_string(), v1);
        let migrated = doc.rig_studio().expect("legacy document loads");

        // No loss: ids, structure, skin, weights and clips kept.
        assert_eq!(migrated.format_version, RIG_STUDIO_FORMAT_VERSION);
        assert_eq!(migrated.definitions.len(), 1);
        assert_eq!(migrated.instances.len(), 1);
        assert!(migrated.selected_instance.is_some());
        let got_bones: Vec<StableId> = migrated
            .skeleton
            .bones
            .iter()
            .map(|b| b.id.clone())
            .collect();
        assert_eq!(got_bones, bone_ids);
        let got_slots: Vec<StableId> = migrated
            .slot_rig
            .slots
            .iter()
            .map(|s| s.id.clone())
            .collect();
        assert_eq!(got_slots, slot_ids);
        assert_eq!(migrated.active_skin, legacy_src.active_skin);
        assert_eq!(migrated.skinned_mesh, legacy_src.skinned_mesh);
        assert_eq!(migrated.clips, legacy_src.clips);
        assert_eq!(migrated.active_clip, legacy_src.active_clip);
        // The extracted definition carries the same structure.
        assert_eq!(migrated.definitions[0].skeleton, legacy_src.skeleton);
        assert_eq!(migrated.definitions[0].slot_rig, legacy_src.slot_rig);

        // Roundtrip: save migrated -> reload -> equivalent data.
        let mut doc2 = SceneDocument::default();
        doc2.set_rig_studio(Some(migrated.clone()));
        let json = serde_json::to_string(&doc2).unwrap();
        let back: SceneDocument = serde_json::from_str(&json).unwrap();
        assert_eq!(back.rig_studio(), Some(migrated));
    }

    #[test]
    fn ac2_instance_pose_edit_undoes_without_touching_sibling() {
        let (mut state, _def_id, first, second) = two_instances();
        state.select_instance(&first).unwrap();
        let hand = StableId::new("hand_left");
        // Snapshot mirrors the SetRigStudioState undo inverse
        // (processor captures previous state, restores on undo).
        let undo_snapshot = state.clone().normalized();
        let sibling_before = state.instance(&second).unwrap().clone();
        state
            .set_instance_bone_rotation(&first, &hand, 0.5, 0.0)
            .unwrap();
        assert_ne!(state.instance(&first).unwrap().pose, undo_snapshot.pose);
        assert_eq!(
            state.instance(&second).unwrap(),
            &sibling_before,
            "editing A must not touch B"
        );
        // Undo = restore the captured previous state.
        state = undo_snapshot.clone();
        assert_eq!(state.pose, undo_snapshot.pose);
        assert_eq!(state.instance(&second).unwrap(), &sibling_before);
        assert_eq!(state.selected_instance, undo_snapshot.selected_instance);
    }

    #[test]
    fn task258_flat_view_is_derived_not_authority() {
        let mut state = biped();
        let hand = StableId::new("hand_left");
        state.set_bone_rotation(&hand, 0.5, 0.0).unwrap();
        let selected = state.selected_instance.clone().expect("selected");
        // Canonical write: instance registry and derived view agree.
        assert_eq!(state.pose, state.instance(&selected).unwrap().pose);
        state.validate().unwrap();

        // A hand-edited flat field is not a second authority:
        // validate rejects the divergence loud...
        state.pose = Pose::new("forged_flat_pose");
        let err = state.validate().unwrap_err();
        assert!(
            matches!(&err, RigStudioError::Invalid(msg) if msg.contains("diverges")),
            "got {err:?}"
        );
        // ...and one-way refresh re-derives the view from the
        // canonical instance, discarding the forged edit.
        state.refresh_compat_view();
        state.validate().unwrap();
        assert_eq!(state.pose, state.instance(&selected).unwrap().pose);
        assert_ne!(state.pose.name, "forged_flat_pose");
    }

    #[test]
    fn orphan_instance_and_unknown_ids_are_typed_errors() {
        let (mut state, def_id, _first, second) = two_instances();
        // Unknown definition on add: typed, no instance created.
        let err = state
            .add_instance(&StableId::new("nope_definition"), StableId::new("hero_c"))
            .unwrap_err();
        assert_eq!(
            err,
            RigStudioError::UnknownDefinition(StableId::new("nope_definition"))
        );
        assert_eq!(state.instances.len(), 2);

        // Orphan: hand-craft an instance pointing nowhere.
        state.instances.push(RigInstance {
            id: StableId::new("orphan"),
            definition_id: StableId::new("ghost_definition"),
            pose: Pose::new("orphan_pose"),
            active_skin: state.active_skin.clone(),
            ik_goals: Vec::new(),
            clips: Vec::new(),
            active_clip: None,
            remix_provenance: None,
            character_origin: None,
        });
        let resolved = state.resolve_instance(&StableId::new("orphan"));
        assert!(matches!(
            resolved,
            Err(RigStudioError::OrphanInstance { .. })
        ));
        let validated = state.clone().normalized().validate();
        assert!(matches!(
            validated,
            Err(RigStudioError::OrphanInstance { .. })
        ));
        // Unknown instance resolution is typed too.
        assert_eq!(
            state.resolve_instance(&StableId::new("missing")),
            Err(RigStudioError::UnknownInstance(StableId::new("missing")))
        );
        // The healthy instance still resolves against the definition.
        let (def, inst) = state.resolve_instance(&second).unwrap();
        assert_eq!(def.id, def_id);
        assert_eq!(inst.id, second);
    }

    #[test]
    fn task761_generate_and_set_active_clip_produce_same_clip_and_sampling() {
        // TASK-761 AC2: `generate_walk_clip` (which loads the clip
        // active) and an explicit unload+reload through
        // `set_active_clip` land on the identical clip, and Rust
        // sampling of both paths agrees at 0 / mid / final under
        // the clip's own loop mode.
        let mut generated = biped();
        generated.generate_walk_clip("walk").unwrap();
        let duration = generated
            .clips
            .iter()
            .find(|c| c.name == "walk")
            .unwrap()
            .duration_ms;
        assert!(duration > 0.0);

        let mut reloaded = biped();
        reloaded.generate_walk_clip("walk").unwrap();
        reloaded.set_active_clip(None).unwrap();
        assert_eq!(reloaded.active_clip, None);
        reloaded.set_active_clip(Some("walk")).unwrap();

        assert_eq!(reloaded.clips, generated.clips);
        assert_eq!(reloaded.active_clip, generated.active_clip);
        assert_eq!(reloaded.selected_instance, generated.selected_instance);

        let mid = duration / 2.0;
        for t in [0.0, mid, duration] {
            let a = generated.sample_active_clip(t).unwrap().expect("pose");
            let b = reloaded.sample_active_clip(t).unwrap().expect("pose");
            assert_eq!(a, b, "sampling diverged at t={t} ms");
        }
        // The baked walk loops: sampling at the final instant
        // wraps to the initial pose under the same loop mode.
        let clip = generated.clips.iter().find(|c| c.name == "walk").unwrap();
        assert_eq!(clip.loop_mode, crate::bone_clip::LoopMode::Loop);
        assert_eq!(
            generated.sample_active_clip(duration).unwrap(),
            generated.sample_active_clip(0.0).unwrap()
        );
        assert_ne!(
            generated.sample_active_clip(mid).unwrap(),
            generated.sample_active_clip(0.0).unwrap(),
            "mid-cycle pose must differ from the initial pose"
        );
    }

    #[test]
    fn task761_animation_tracks_projection_is_typed_with_pelvis_translation_as_query() {
        // TASK-761 AC1 (domain side): the tracks window reads a
        // typed projection of the active clip — twelve rotation
        // tracks plus the pelvis translation track identified as
        // query-only (consultation, not an editable rotation lane).
        let mut state = biped();
        state.generate_walk_clip("walk").unwrap();
        let view = state.animation_tracks().unwrap().expect("active clip");
        assert_eq!(view.clip_name, "walk");
        assert_eq!(view.loop_mode, crate::bone_clip::LoopMode::Loop);
        let clip = state.clips.iter().find(|c| c.name == "walk").unwrap();
        assert_eq!(view.duration_ms, clip.duration_ms);

        let rotation_rows: Vec<_> = view
            .tracks
            .iter()
            .filter(|r| r.channel == crate::bone_clip::ClipChannel::Rotation)
            .collect();
        assert_eq!(rotation_rows.len(), 12, "twelve rotation tracks");
        assert!(
            rotation_rows.iter().all(|r| !r.query_only),
            "rotation rows are the editable lanes"
        );
        assert!(
            rotation_rows.iter().all(|r| !r.keys.is_empty()),
            "every rotation row carries typed keys"
        );

        let query_rows: Vec<_> = view.tracks.iter().filter(|r| r.query_only).collect();
        assert_eq!(query_rows.len(), 1, "exactly one consultation row");
        assert_eq!(query_rows[0].bone.as_str(), "pelvis");
        assert_eq!(
            query_rows[0].channel,
            crate::bone_clip::ClipChannel::Translation
        );
        assert!(
            query_rows[0]
                .keys
                .iter()
                .all(|k| k.translation.is_some() && k.rotation_rad.is_none()),
            "pelvis query keys carry typed translations"
        );
        // Track identity is the bone StableId, never the display name.
        for row in &view.tracks {
            let bone = state
                .skeleton
                .bones
                .iter()
                .find(|b| b.id == row.bone)
                .expect("row bone exists in skeleton");
            assert_eq!(row.bone_name, bone.name);
        }
    }

    #[test]
    fn task761_renaming_a_bone_does_not_change_track_identity_or_sampling() {
        // TASK-761 AC4 (domain side): bone display names are
        // presentation data. Renaming bones in the canonical
        // definition changes neither track identities (StableIds)
        // nor sampled poses.
        let mut state = biped();
        state.generate_walk_clip("walk").unwrap();
        let before = state.animation_tracks().unwrap().expect("view");
        let pose_before = state.sample_active_clip(100.0).unwrap().expect("pose");

        let def_id = state.definitions[0].id.clone();
        {
            let def = state.definition_mut(&def_id).unwrap();
            for bone in &mut def.skeleton.bones {
                if bone.id.as_str() == "pelvis" {
                    bone.name = "PelvisRenamed".to_string();
                }
                if bone.id.as_str() == "thigh_left" {
                    bone.name = "ThighLeftRenamed".to_string();
                }
            }
        }
        state.refresh_compat_view();
        state.validate().unwrap();

        let after = state.animation_tracks().unwrap().expect("view");
        let ids_before: Vec<(&StableId, crate::bone_clip::ClipChannel)> =
            before.tracks.iter().map(|r| (&r.bone, r.channel)).collect();
        let ids_after: Vec<(&StableId, crate::bone_clip::ClipChannel)> =
            after.tracks.iter().map(|r| (&r.bone, r.channel)).collect();
        assert_eq!(ids_before, ids_after, "track identities survive a rename");
        assert!(
            after
                .tracks
                .iter()
                .any(|r| r.bone.as_str() == "pelvis" && r.bone_name == "PelvisRenamed"),
            "display name follows the rename while the id stays"
        );
        assert_eq!(
            state.sample_active_clip(100.0).unwrap().expect("pose"),
            pose_before,
            "renaming a bone must not change sampled poses"
        );
    }

    #[test]
    fn selection_is_studio_state_never_definition_state() {
        let (mut state, _def_id, first, second) = two_instances();
        state.select_instance(&first).unwrap();
        let def_before = state.definitions.clone();
        state.select_instance(&second).unwrap();
        assert_eq!(state.selected_instance.as_ref(), Some(&second));
        // Switching selection changes no definition bytes.
        assert_eq!(state.definitions, def_before);
        state.select_instance(&first).unwrap();
        assert_eq!(state.definitions, def_before);
    }
}
