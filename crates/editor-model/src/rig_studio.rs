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
pub const RIG_STUDIO_FORMAT_VERSION: u32 = 1;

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
    /// The edit names something the state does not contain, or a
    /// numeric input is not finite / out of range.
    #[error("invalid rig studio edit: {0}")]
    Invalid(String),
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
        };
        state.validate()?;
        Ok(state)
    }

    /// Validate the whole aggregate against itself. Malformed
    /// persisted data fails here instead of evaluating garbage.
    pub fn validate(&self) -> Result<(), RigStudioError> {
        if self.format_version != RIG_STUDIO_FORMAT_VERSION {
            return Err(RigStudioError::UnsupportedVersion(self.format_version));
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
        self.validate()?;
        Ok(report)
    }

    /// Select the active skin (C06); fails loud when absent.
    pub fn set_active_skin(&mut self, skin: &StableId) -> Result<(), RigStudioError> {
        if !self.slot_rig.skins.iter().any(|s| &s.id == skin) {
            return Err(RigStudioError::Invalid(format!("unknown skin '{skin}'")));
        }
        self.active_skin = skin.clone();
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
            Some(value) => serde_json::from_value(value.clone()).ok(),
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
            Some(state) => {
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
}
