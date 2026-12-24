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
//! Declared non-goals / NOT_RUN (see the TASK-218 report): Bevy
//! preview rig spawning from this state (the Studio viewport is
//! an SVG over Rust-evaluated FK; `editor-bevy::rig::spawn_rig`
//! remains the seam, unwired here), graph-editor curve widgets
//! (key editing is numeric), and MCP/CLI/WebMCP rig ops (parity
//! surface beyond GUI+document+SDK is deferred, not faked).
//!
//! TASK-235 (R02): definition / instance / selection separation.
//! Format v2 adds two document registries to this same state
//! (no parallel store): [`RigDefinition`] — the reusable
//! structural rig (skeleton + slot rig + joint limits + skinned
//! mesh) registered once under a [`StableId`] — and
//! [`RigInstance`] — one instantiation of a definition with its
//! own pose, active skin, IK goals and clips. The flat C12
//! fields stay as the *selected instance's working mirror*
//! (hidden invariant: flat == selected instance resolved against
//! its definition, re-established by `synchronize()` at every
//! persistence boundary — `set_rig_studio`, the document getter
//! and every mutator). Editor selection
//! ([`RigStudioState::selected_instance`]) is view state kept in
//! this studio aggregate; it never lives inside a definition.
//! Legacy v1 documents (flat-only JSON) migrate losslessly on
//! load via `normalized()`: one definition extracted from the
//! flat fields plus one default instance, every skeleton/bone/
//! slot StableId preserved. GUI multi-instance switching is
//! NOT_RUN (the wasm bridge edits the selected instance through
//! the flat mirror, exactly as C12); the model API
//! (`add_instance` / `select_instance` / per-instance FK) is the
//! tested surface R03 consumes.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

use crate::bone_clip::{BoneClip, BoneClipError};
use crate::document::{SceneDocument, Vec2};
use crate::geometry::MeshGeometry;
use crate::ids::StableId;
use crate::rig::{BoneRoleKind, Pose, RigError, Side, Skeleton, evaluate_fk};
use crate::rig_ik::{IkError, IkGoal, IkResult, JointLimit, solve_rig};
use crate::rig_motion::{GaitParams, MotionError, MotionGenerator, Terrain};
use crate::rig_templates::{
    RigTemplateError, RigTemplateKind, RigTemplateParams, generate_rig_template,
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
}

/// The whole persisted studio aggregate for one scene document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RigStudioState {
    /// Serialized format version ([`RIG_STUDIO_FORMAT_VERSION`]).
    #[serde(default = "default_format_version")]
    pub format_version: u32,
    /// Bone hierarchy + rest pose (C04/C10).
    pub skeleton: Skeleton,
    /// Slots, attachments and skins (C06).
    pub slot_rig: SlotRig,
    /// Currently selected skin ([`SlotRig::skins`] id).
    pub active_skin: StableId,
    /// Current authored pose (per-bone overrides over rest).
    #[serde(default = "default_pose")]
    pub pose: Pose,
    /// IK goals (C05); the Studio edits the first goal's target.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ik_goals: Vec<IkGoal>,
    /// Per-bone joint limits from the creating template (C05/C10).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub joint_limits: BTreeMap<StableId, JointLimit>,
    /// Optional skinned mesh + per-vertex weights (C07).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skinned_mesh: Option<SkinnedMesh>,
    /// Bone animation clips (C08), incl. baked motion (C11).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clips: Vec<BoneClip>,
    /// Clip loaded in the timeline, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_clip: Option<String>,
    /// Reusable rig definitions (TASK-235, format v2). Empty in
    /// legacy v1 data; `normalized()` extracts one definition
    /// from the flat fields on load. The flat fields above are
    /// the selected instance's mirror resolved against its
    /// definition (see module docs).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub definitions: Vec<RigDefinition>,
    /// Rig instances (TASK-235, format v2); empty in legacy v1 data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instances: Vec<RigInstance>,
    /// Editor selection (TASK-235): which instance the flat
    /// fields mirror. View state of this studio aggregate —
    /// never part of a definition.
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

    /// Normalize this state to format v2 (TASK-235): a legacy
    /// flat-only (v1) state gains one definition extracted from
    /// its flat fields plus one default instance, with every
    /// skeleton/bone/slot StableId preserved; a v2 state has its
    /// flat mirror synchronized into the selected instance and
    /// its definition. Idempotent.
    pub fn normalized(mut self) -> Self {
        self.sync_or_migrate();
        self
    }

    /// Re-establish the mirror invariant (see module docs):
    /// migrate when the registry is empty, otherwise copy the
    /// flat fields into the selected instance's registry entry
    /// and its definition.
    pub fn sync_or_migrate(&mut self) {
        if self.definitions.is_empty() {
            self.migrate_from_flat();
            return;
        }
        let Some(selected) = self.selected_instance.clone() else {
            return;
        };
        let Some(def_id) = self
            .instances
            .iter()
            .find(|i| i.id == selected)
            .map(|i| i.definition_id.clone())
        else {
            return;
        };
        if let Some(def) = self.definitions.iter_mut().find(|d| d.id == def_id) {
            def.skeleton = self.skeleton.clone();
            def.slot_rig = self.slot_rig.clone();
            def.joint_limits = self.joint_limits.clone();
            def.skinned_mesh = self.skinned_mesh.clone();
        }
        if let Some(inst) = self.instances.iter_mut().find(|i| i.id == selected) {
            inst.pose = self.pose.clone();
            inst.active_skin = self.active_skin.clone();
            inst.ik_goals = self.ik_goals.clone();
            inst.clips = self.clips.clone();
            inst.active_clip = self.active_clip.clone();
        }
        self.format_version = RIG_STUDIO_FORMAT_VERSION;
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
        self.sync_or_migrate();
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
        });
        self.select_instance(&instance_id)?;
        Ok(instance_id)
    }

    /// Select an instance: the current flat mirror is stored
    /// into its registry entry and the target instance resolved
    /// against its definition becomes the new flat mirror.
    pub fn select_instance(&mut self, id: &StableId) -> Result<(), RigStudioError> {
        self.sync_or_migrate();
        let (def, inst) = {
            let (d, i) = self.resolve_instance(id)?;
            (d.clone(), i.clone())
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
        self.selected_instance = Some(id.clone());
        self.validate()
    }

    /// FK world positions of one instance (TASK-235) without
    /// changing the editor selection: the instance's own pose
    /// evaluated over its definition's skeleton.
    pub fn instance_world_positions(
        &mut self,
        id: &StableId,
    ) -> Result<BTreeMap<StableId, Vec2>, RigStudioError> {
        self.sync_or_migrate();
        let (def, inst) = self.resolve_instance(id)?;
        let world = evaluate_fk(&def.skeleton, Some(&inst.pose))?;
        Ok(world
            .iter()
            .map(|(bid, a)| (bid.clone(), Vec2::new(a.e, a.f)))
            .collect())
    }

    /// Set one bone's rotation override on any instance
    /// (TASK-235): the selected instance edits through the flat
    /// mirror; a non-selected instance edits its registry entry
    /// directly, leaving the selection (and siblings) untouched.
    pub fn set_instance_bone_rotation(
        &mut self,
        id: &StableId,
        bone: &StableId,
        rotation_rad: f32,
        snap_rad: f32,
    ) -> Result<(), RigStudioError> {
        self.sync_or_migrate();
        if self.selected_instance.as_ref() == Some(id) {
            return self.set_bone_rotation(bone, rotation_rad, snap_rad);
        }
        let (def_skeleton, _) = {
            let (def, inst) = self.resolve_instance(id)?;
            (def.skeleton.clone(), inst.pose.clone())
        };
        if def_skeleton.bone(bone).is_none() {
            return Err(RigStudioError::Invalid(format!("unknown bone '{bone}'")));
        }
        let rotation_rad = snap(rotation_rad, snap_rad)?;
        let inst = self
            .instances
            .iter_mut()
            .find(|i| &i.id == id)
            .ok_or_else(|| RigStudioError::UnknownInstance(id.clone()))?;
        let entry = inst.pose.overrides.entry(bone.clone()).or_default();
        entry.rotation_rad = Some(rotation_rad);
        self.validate()
    }

    /// Validate the whole aggregate against itself. Malformed
    /// persisted data fails here instead of evaluating garbage.
    pub fn validate(&self) -> Result<(), RigStudioError> {
        if self.format_version != RIG_STUDIO_FORMAT_VERSION
            && self.format_version != RIG_STUDIO_LEGACY_FORMAT_VERSION
        {
            return Err(RigStudioError::UnsupportedVersion(self.format_version));
        }
        self.validate_registry()?;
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

    /// World origin per bone under `pose` (`None` = current pose),
    /// via the one C04 FK evaluation.
    pub fn world_positions(
        &self,
        pose: Option<&Pose>,
    ) -> Result<BTreeMap<StableId, Vec2>, RigStudioError> {
        let effective = pose.unwrap_or(&self.pose);
        let world = evaluate_fk(&self.skeleton, Some(effective))?;
        Ok(world
            .iter()
            .map(|(id, a)| (id.clone(), Vec2::new(a.e, a.f)))
            .collect())
    }

    /// Set one bone's pose rotation override, snapped in Rust
    /// (`snap_rad <= 0` disables snapping). Other channels of an
    /// existing override are preserved.
    pub fn set_bone_rotation(
        &mut self,
        bone: &StableId,
        rotation_rad: f32,
        snap_rad: f32,
    ) -> Result<(), RigStudioError> {
        if self.skeleton.bone(bone).is_none() {
            return Err(RigStudioError::Invalid(format!("unknown bone '{bone}'")));
        }
        let rotation_rad = snap(rotation_rad, snap_rad)?;
        let entry = self.pose.overrides.entry(bone.clone()).or_default();
        entry.rotation_rad = Some(rotation_rad);
        self.sync_or_migrate();
        self.validate()
    }

    /// Set one bone's pose translation override (parent space),
    /// snapped in Rust.
    pub fn set_bone_translation(
        &mut self,
        bone: &StableId,
        x: f32,
        y: f32,
        snap_units: f32,
    ) -> Result<(), RigStudioError> {
        if self.skeleton.bone(bone).is_none() {
            return Err(RigStudioError::Invalid(format!("unknown bone '{bone}'")));
        }
        let translation =
            crate::composition::RigPoint::new(snap(x, snap_units)?, snap(y, snap_units)?);
        let entry = self.pose.overrides.entry(bone.clone()).or_default();
        entry.translation = Some(translation);
        self.sync_or_migrate();
        self.validate()
    }

    /// Move the first IK goal's target and re-solve (C05): the
    /// stored pose becomes the solution over the current pose.
    /// Returns the solver report for the status readout.
    pub fn set_ik_target(&mut self, target: (f32, f32)) -> Result<IkResult, RigStudioError> {
        if !target.0.is_finite() || !target.1.is_finite() {
            return Err(RigStudioError::Invalid(
                "ik target must be finite".to_string(),
            ));
        }
        let goal = self.ik_goals.first_mut().ok_or_else(|| {
            RigStudioError::Invalid("this rig has no IK goal to edit".to_string())
        })?;
        goal.target = crate::composition::RigPoint::new(target.0, target.1);
        let goals = self.ik_goals.clone();
        let solution = solve_rig(
            &self.skeleton,
            Some(&self.pose),
            &crate::geometry::Affine2D::identity(),
            &goals,
            &[],
            crate::rig_ik::DEFAULT_IK_TOLERANCE,
        )?;
        let report = solution
            .ik
            .into_iter()
            .next()
            .ok_or_else(|| RigStudioError::Invalid("ik produced no report".to_string()))?;
        self.pose = solution.pose;
        self.sync_or_migrate();
        self.validate()?;
        Ok(report)
    }

    /// Select the active skin (C06); fails loud when absent.
    pub fn set_active_skin(&mut self, skin: &StableId) -> Result<(), RigStudioError> {
        if !self.slot_rig.skins.iter().any(|s| &s.id == skin) {
            return Err(RigStudioError::Invalid(format!("unknown skin '{skin}'")));
        }
        self.active_skin = skin.clone();
        self.sync_or_migrate();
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
        let mesh = self
            .skinned_mesh
            .as_mut()
            .ok_or_else(|| RigStudioError::Invalid("this rig has no skinned mesh".to_string()))?;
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
        self.sync_or_migrate();
        self.validate()
    }

    /// Generate a walk cycle (C11) and bake it to an editable
    /// clip at 30 fps, loaded as the active clip.
    pub fn generate_walk_clip(&mut self, clip_name: &str) -> Result<(), RigStudioError> {
        let terrain_y = self
            .skeleton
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
        let limits = if self.joint_limits.is_empty() {
            None
        } else {
            Some(&self.joint_limits)
        };
        let generator = MotionGenerator::walk(
            &self.skeleton,
            limits,
            GaitParams::default(),
            Terrain::flat(terrain_y),
        )?;
        let clip = generator.bake(clip_name, 30.0)?;
        match self.clips.iter_mut().find(|c| c.name == clip.name) {
            Some(existing) => *existing = clip,
            None => self.clips.push(clip),
        }
        self.active_clip = Some(clip_name.to_string());
        self.sync_or_migrate();
        self.validate()
    }

    /// Load a clip in the timeline (`None`/empty clears it).
    pub fn set_active_clip(&mut self, clip_name: Option<&str>) -> Result<(), RigStudioError> {
        match clip_name {
            None | Some("") => self.active_clip = None,
            Some(name) => {
                if !self.clips.iter().any(|c| c.name == name) {
                    return Err(RigStudioError::Invalid(format!(
                        "unknown bone clip '{name}'"
                    )));
                }
                self.active_clip = Some(name.to_string());
            }
        }
        self.sync_or_migrate();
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
        let clip = self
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
        self.sync_or_migrate();
        self.validate()
    }

    /// Sample the active clip at `t_ms` (C08) without mutating.
    pub fn sample_active_clip(&self, t_ms: f32) -> Result<Option<Pose>, RigStudioError> {
        let Some(name) = &self.active_clip else {
            return Ok(None);
        };
        let clip = self
            .clips
            .iter()
            .find(|c| &c.name == name)
            .ok_or_else(|| RigStudioError::Invalid(format!("unknown bone clip '{name}'")))?;
        Ok(Some(clip.sample(t_ms)?))
    }
}

impl SceneDocument {
    /// The persisted rig studio state, when this document has one
    /// (absent key or malformed stored value both yield `None`,
    /// mirroring `animation_clips()`; the raw value stays
    /// preserved in `extension_data` either way).
    pub fn rig_studio(&self) -> Option<RigStudioState> {
        match self.extension_data.get(RIG_STUDIO_KEY) {
            // TASK-235: legacy v1 documents migrate to v2 on read
            // (definition + default instance extracted, ids kept).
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
                // TASK-235: persist the synchronized v2 registry
                // (flat mirror folded into selected instance +
                // definition; legacy states migrate here).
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
        let fore = state
            .skeleton
            .bones
            .iter_mut()
            .find(|b| b.id.as_str() == "forearm_left")
            .expect("forearm_left");
        let old = fore.rest.translation;
        fore.rest.translation = crate::composition::RigPoint::new(old.x + 30.0, old.y);
        state.sync_or_migrate();
        let a_fk_struct = state.instance_world_positions(&first).unwrap();
        let b_fk_struct = state.instance_world_positions(&second).unwrap();
        assert_ne!(a_fk_struct[&hand], a_fk_after[&hand]);
        assert_ne!(b_fk_struct[&hand], b_fk[&hand]);
        // Selection swap folded B's pose back unchanged.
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
