//! Shared rigging contract (TASK-236, R03; renamed TASK-281).
//!
//! The semantic rigging operations the GUI (WASM bridge), native
//! tooling and tests all drive live here as data ([`RigOp`]), with
//! their outcome ([`RigOutcome`]), structured errors
//! ([`RigContractError`]) and content revision ([`rig_revision`]).
//! This module is the pure contract — vocabulary, revision and
//! envelope construction, no orchestration. The one orchestration
//! implementing these ops — revision guard, pure-model edit on a
//! clone, validation, `Command` envelope construction — is
//! `editor_application::RigService`; the WASM bridge reaches that
//! same implementation through the
//! [`crate::ports::RigServicePort`] cell, exactly like the session
//! and project-store ports, so `editor-bevy` never imports
//! `editor-application` (H1.4 dependency direction). TASK-281
//! renamed this module from `rig_service` so "service" denotes
//! only the application orchestration.
//!
//! Revisions: [`rig_revision`] is the SHA-256 hex digest of the
//! canonical JSON of a [`RigStudioState`] (compact, object keys
//! sorted recursively — the single rule in [`crate::revision`]),
//! scoped to the rig aggregate. A guarded op passes the revision
//! it started from;
//! when the document has moved on, the op fails with
//! [`RigContractError::RevisionConflict`] and produces no outcome,
//! so nothing can be mutated by the loser. The [`RigDelta`]
//! reports before/after revisions plus the top-level sections
//! that actually changed.
//!
//! TASK-260: the expected revision is the token the *consumer*
//! observed (via a read or a previous mutation response) and
//! threads to the commit unchanged — surfaces must not re-derive
//! it from the document at apply time (that would be a preflight
//! read, not a compare-and-swap on the consumer's intention).
//! [`RigOutcome`] always carries the full next state and its
//! commit envelope in-process (the commit needs them); what a
//! transport serializes back is governed by [`RigResponseMode`]:
//! delta + confirmation by default, the full snapshot only on
//! explicit opt-in.

use serde_json::{Value, json};
use thiserror::Error;

use crate::character_blueprint::{CharacterBlueprintError, CharacterRecipe};
use crate::command::{Command, CommandEnvelope};
use crate::document::SceneDocument;
use crate::error_code::ErrorCode;
use crate::ids::StableId;
use crate::principal::Principal;
use crate::rig::BoneLocalTransform;
use crate::rig_ik::IkResult;
use crate::rig_studio::{RigStudioError, RigStudioState};
use crate::rig_templates::{RigTemplateKind, RigTemplateParams};

/// SHA-256 hex digest of the canonical JSON encoding of `state`.
/// Equal states always yield equal revisions, on every surface.
pub fn rig_revision(state: &RigStudioState) -> String {
    crate::revision::revision_of_json(state)
}

/// Revision of the rig state persisted in `doc`, or `None` when
/// the document carries no rig studio state.
pub fn current_rig_revision(doc: &SceneDocument) -> Option<String> {
    doc.rig_studio().as_ref().map(rig_revision)
}

/// One semantic rigging mutation, expressed as data so every
/// surface (native service callers, the WASM bridge through the
/// port) describes the same operation the same way.
#[derive(Debug, Clone)]
pub enum RigOp {
    /// Create a rig from a C10 template bundle (replaces any
    /// existing rig, guarded by the expected revision).
    CreateFromTemplate {
        /// Template kind.
        kind: RigTemplateKind,
        /// Template parameters.
        params: RigTemplateParams,
        /// Deterministic generation seed.
        seed: u64,
    },
    /// Create by template slug + size (the bridge's shape):
    /// kind and remaining params come from the kind defaults.
    CreateFromTemplateSlug {
        /// Template slug (`"biped"`, `"quadruped"`, …).
        slug: String,
        /// Rig size in world units.
        size: f32,
        /// Deterministic generation seed.
        seed: u64,
    },
    /// Instantiate one high-level character recipe (TASK-785):
    /// generates the blueprint for `recipe.template` under its
    /// installed kit identity and merges a new origin-stamped
    /// editable instance into the current rig (starting one when
    /// the document carries none). One call per character —
    /// never per bone. Atomic: any recipe/generation/validation
    /// failure produces no outcome and mutates nothing.
    InstantiateCharacterRecipe {
        /// Installed-kit recipe (kit id + version, template,
        /// parameters, seed).
        recipe: CharacterRecipe,
    },
    /// Set a bone's pose rotation override (radians, snapped).
    SetBoneRotation {
        /// Bone to pose.
        bone: StableId,
        /// Rotation in radians.
        rotation_rad: f32,
        /// Snap step (`<= 0` disables snapping).
        snap_rad: f32,
    },
    /// Set a bone's pose translation override (parent space).
    SetBoneTranslation {
        /// Bone to pose.
        bone: StableId,
        /// X offset.
        x: f32,
        /// Y offset.
        y: f32,
        /// Snap step (`<= 0` disables snapping).
        snap_units: f32,
    },
    /// Set a bone's pose scale override (parent space).
    /// TASK-824: the scale peer of `SetBoneTranslation`.
    SetBoneScale {
        /// Bone to pose.
        bone: StableId,
        /// X scale.
        x: f32,
        /// Y scale.
        y: f32,
        /// Snap step (`<= 0` disables snapping).
        snap_units: f32,
    },
    /// Replace a bone's rest transform in the selected
    /// definition (TASK-824): the shared base correction.
    /// Pose overrides and clip keys keep precedence over it.
    SetBoneRest {
        /// Bone whose rest transform changes.
        bone: StableId,
        /// New rest local transform.
        rest: BoneLocalTransform,
    },
    /// Remove a bone's pose override entry (TASK-824):
    /// restores that bone to its rest base. Absent entries
    /// are a successful no-op.
    ClearBonePoseOverride {
        /// Bone to restore.
        bone: StableId,
    },
    /// Move the IK goal target; the re-solved pose is committed.
    SetIkTarget {
        /// Target X.
        x: f32,
        /// Target Y.
        y: f32,
    },
    /// Move one chain's IK goal target, addressed by its
    /// effector bone (TASK-824); the re-solved pose is
    /// committed and reported in `RigOutcome::ik_report`.
    SetIkTargetForGoal {
        /// Effector bone owning the goal.
        effector: StableId,
        /// Target X.
        x: f32,
        /// Target Y.
        y: f32,
    },
    /// Flip one chain's bend side and re-solve at its current
    /// target (TASK-824); reported in `RigOutcome::ik_report`.
    InvertIkBend {
        /// Effector bone owning the goal.
        effector: StableId,
    },
    /// Set one bone's raw influence on one vertex (renormalised).
    SetVertexWeight {
        /// Vertex index in the skinned mesh.
        vertex: u32,
        /// Influencing bone.
        bone: StableId,
        /// Raw (pre-normalisation) weight.
        weight: f32,
    },
    /// Select the active skin.
    SetActiveSkin {
        /// Skin id in the slot rig.
        skin: StableId,
    },
    /// Generate a walk cycle baked to a clip (loaded active).
    GenerateWalkClip {
        /// Name for the baked clip.
        clip_name: String,
    },
    /// Load a clip in the timeline (`None` clears it).
    SetActiveClip {
        /// Clip name, or `None` to clear.
        clip_name: Option<String>,
    },
    /// Edit one rotation key's value in a clip.
    EditClipRotationKey {
        /// Clip holding the key.
        clip_name: String,
        /// Bone owning the track.
        bone: StableId,
        /// Rotation-key index inside the track.
        key_index: u32,
        /// New key value (radians).
        rotation_rad: f32,
    },
    /// Edit one translation key's value in a clip (TASK-824).
    EditClipTranslationKey {
        /// Clip holding the key.
        clip_name: String,
        /// Bone owning the track.
        bone: StableId,
        /// Translation-key index inside the track.
        key_index: u32,
        /// New key X (parent space).
        x: f32,
        /// New key Y (parent space).
        y: f32,
    },
    /// Edit one scale key's value in a clip (TASK-824).
    EditClipScaleKey {
        /// Clip holding the key.
        clip_name: String,
        /// Bone owning the track.
        bone: StableId,
        /// Scale-key index inside the track.
        key_index: u32,
        /// New key X scale.
        x: f32,
        /// New key Y scale.
        y: f32,
    },
    /// Add an instance of a registered definition (TASK-235).
    AddInstance {
        /// Definition to instantiate.
        definition_id: StableId,
        /// Id for the new instance.
        instance_id: StableId,
    },
    /// Select an instance (flat mirror follows the selection).
    SelectInstance {
        /// Instance to select.
        instance_id: StableId,
    },
    /// Set a bone rotation on any instance (selected or not).
    SetInstanceBoneRotation {
        /// Target instance.
        instance_id: StableId,
        /// Bone to pose.
        bone: StableId,
        /// Rotation in radians.
        rotation_rad: f32,
        /// Snap step (`<= 0` disables snapping).
        snap_rad: f32,
    },
}

/// What one applied rig op changed: revisions before/after plus
/// the top-level state sections whose value differs. An op that
/// re-sets the current value reports an empty `changed` and equal
/// revisions — a genuine no-op, detected rather than assumed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RigDelta {
    /// Revision before the op (`None` when no rig existed).
    pub before_revision: Option<String>,
    /// Revision after the op.
    pub after_revision: Option<String>,
    /// Changed top-level sections (`"pose"`, `"ik_goals"`, …);
    /// creation reports `["rig_studio"]`.
    pub changed: Vec<String>,
}

impl RigDelta {
    /// The delta as a JSON object for bridge responses.
    pub fn to_json(&self) -> Value {
        json!({
            "before_revision": self.before_revision,
            "after_revision": self.after_revision,
            "changed": self.changed,
        })
    }
}

/// How much of a mutation outcome a transport surface
/// serializes back to the mutating caller (TASK-260). The
/// in-process [`RigOutcome`] always carries the full state (the
/// commit needs it); this mode only governs the wire shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RigResponseMode {
    /// Delta + confirmation only: after-revision and
    /// [`RigDelta`] (plus surface extras such as FK/IK), no
    /// full state. The default for mutators, which either hold
    /// the state already or refetch it explicitly.
    #[default]
    Delta,
    /// The full next [`RigStudioState`] rides the response
    /// (`state` on the WASM bridge, `rig_state` in CLI/MCP
    /// envelopes), for consumers that render from the response
    /// and explicitly opt in.
    Snapshot,
}

impl RigResponseMode {
    /// Whether this mode includes the full next state.
    pub fn includes_snapshot(self) -> bool {
        matches!(self, RigResponseMode::Snapshot)
    }

    /// Stable wire name of this mode (`"delta"` / `"snapshot"`).
    pub fn as_str(self) -> &'static str {
        match self {
            RigResponseMode::Delta => "delta",
            RigResponseMode::Snapshot => "snapshot",
        }
    }

    /// Map a surface's explicit opt-in flag to a mode.
    pub fn from_include_snapshot(include_snapshot: bool) -> Self {
        if include_snapshot {
            RigResponseMode::Snapshot
        } else {
            RigResponseMode::Delta
        }
    }
}

/// Successful result of one rig op: the next state, the undoable
/// `SetRigStudioState` envelope carrying it (apply through the
/// document operation log — native processor or WASM session —
/// so undo/redo ride the existing history), the delta, and the
/// IK report when the op re-solved IK.
#[derive(Debug, Clone)]
pub struct RigOutcome {
    /// The validated next studio state.
    pub state: RigStudioState,
    /// Undoable command envelope committing `state`.
    pub envelope: CommandEnvelope,
    /// Before/after revisions and changed sections.
    pub delta: RigDelta,
    /// Solver report for `SetIkTarget`, otherwise `None`.
    pub ik_report: Option<IkResult>,
}

/// Structured rig service errors. Foreign-key failures keep
/// their typed model identity ([`RigStudioError::UnknownDefinition`],
/// [`RigStudioError::UnknownInstance`],
/// [`RigStudioError::OrphanInstance`]) instead of collapsing into
/// a message string; [`Self::code`] / [`Self::error_object`] are
/// the stable machine-readable contract every surface exposes.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum RigContractError {
    /// The document carries no rig studio state to edit.
    #[error("no rig studio state in the active scene")]
    NoRigState,
    /// No rig service is registered (WASM bridge before init).
    #[error("rig service unavailable")]
    ServiceUnavailable,
    /// The expected revision no longer matches the document:
    /// another writer moved first. Nothing was mutated.
    #[error("revision conflict: expected {expected}, actual {actual:?}")]
    RevisionConflict {
        /// Revision the caller expected (`""` = expect absent).
        expected: String,
        /// Revision currently stored (`None` when absent).
        actual: Option<String>,
    },
    /// Malformed caller input that is not a model rejection
    /// (e.g. an unknown template slug).
    #[error("invalid rig service input: {0}")]
    InvalidInput(String),
    /// A pure-model edit/validation rejection, kinds preserved.
    #[error("{0}")]
    Model(#[from] RigStudioError),
    /// A character recipe/blueprint rejection (TASK-785):
    /// missing seed, kit/template mismatch, invalid build or
    /// palette, template parameter validation. Nothing mutated.
    #[error("{0}")]
    CharacterBlueprint(#[from] CharacterBlueprintError),
}

impl RigContractError {
    /// Stable machine-readable code shared by every surface.
    pub fn code(&self) -> ErrorCode {
        match self {
            RigContractError::NoRigState => ErrorCode::NoRigState,
            RigContractError::ServiceUnavailable => ErrorCode::ServiceUnavailable,
            RigContractError::RevisionConflict { .. } => ErrorCode::RevisionConflict,
            RigContractError::InvalidInput(_) => ErrorCode::InvalidInput,
            RigContractError::CharacterBlueprint(_) => ErrorCode::InvalidInput,
            RigContractError::Model(inner) => match inner {
                RigStudioError::UnknownDefinition(_) => ErrorCode::UnknownDefinition,
                RigStudioError::UnknownInstance(_) => ErrorCode::UnknownInstance,
                RigStudioError::OrphanInstance { .. } => ErrorCode::OrphanInstance,
                RigStudioError::UnsupportedVersion(_) => ErrorCode::UnsupportedVersion,
                RigStudioError::Template(_) => ErrorCode::RigTemplateError,
                RigStudioError::Rig(_) => ErrorCode::RigError,
                RigStudioError::Slot(_) => ErrorCode::SlotError,
                RigStudioError::Skinning(_) => ErrorCode::SkinningError,
                RigStudioError::Clip(_) => ErrorCode::BoneClipError,
                RigStudioError::Ik(_) => ErrorCode::IkError,
                RigStudioError::Motion(_) => ErrorCode::MotionError,
                RigStudioError::Invalid(_) => ErrorCode::InvalidInput,
            },
        }
    }

    /// Human-readable message, identical on every surface.
    pub fn message(&self) -> String {
        match self {
            RigContractError::RevisionConflict { expected, actual } => {
                let actual = actual.as_deref().unwrap_or("<absent>");
                format!(
                    "rig state revision conflict: expected {expected}, actual {actual}; refusing to overwrite"
                )
            }
            RigContractError::Model(inner) => inner.to_string(),
            other => other.to_string(),
        }
    }

    /// The shared `error` object: `{code, message}` plus the
    /// typed detail fields of FK/conflict failures
    /// (`definition`, `instance`, `expected_revision`,
    /// `actual_revision`). Surfaces wrap it unchanged.
    pub fn error_object(&self) -> Value {
        let mut error = json!({ "code": self.code().as_str(), "message": self.message() });
        match self {
            RigContractError::RevisionConflict { expected, actual } => {
                error["expected_revision"] = json!(expected);
                error["actual_revision"] = json!(actual);
            }
            RigContractError::Model(RigStudioError::UnknownDefinition(id)) => {
                error["definition"] = json!(id.as_str());
            }
            RigContractError::Model(RigStudioError::UnknownInstance(id)) => {
                error["instance"] = json!(id.as_str());
            }
            RigContractError::Model(RigStudioError::OrphanInstance {
                instance,
                definition,
            }) => {
                error["instance"] = json!(instance.as_str());
                error["definition"] = json!(definition.as_str());
            }
            _ => {}
        }
        error
    }
}

/// Per-section values of one state, read from the canonical
/// registries (TASK-258): the selected instance resolved
/// against its definition. A registry-less legacy state falls
/// back to its flat fields (the only data it carries).
#[allow(clippy::too_many_arguments)]
fn canonical_sections(
    state: &RigStudioState,
) -> (
    &crate::rig::Skeleton,
    &crate::slots::SlotRig,
    &StableId,
    &crate::rig::Pose,
    &[crate::rig_ik::IkGoal],
    &std::collections::BTreeMap<StableId, crate::rig_ik::JointLimit>,
    &Option<crate::skinning::SkinnedMesh>,
    &[crate::bone_clip::BoneClip],
    &Option<String>,
) {
    match state.selected_pair() {
        Some((def, inst)) => (
            &def.skeleton,
            &def.slot_rig,
            &inst.active_skin,
            &inst.pose,
            &inst.ik_goals,
            &def.joint_limits,
            &def.skinned_mesh,
            &inst.clips,
            &inst.active_clip,
        ),
        None => (
            &state.skeleton,
            &state.slot_rig,
            &state.active_skin,
            &state.pose,
            &state.ik_goals,
            &state.joint_limits,
            &state.skinned_mesh,
            &state.clips,
            &state.active_clip,
        ),
    }
}

/// Top-level sections whose value differs between two states
/// (the delta's `changed` list, in field order). Section
/// values are compared over the canonical registries
/// (TASK-258), with a flat fallback for legacy states.
pub fn changed_sections(before: &RigStudioState, after: &RigStudioState) -> Vec<String> {
    let b = canonical_sections(before);
    let a = canonical_sections(after);
    let mut changed = Vec::new();
    if b.0 != a.0 {
        changed.push("skeleton".to_string());
    }
    if b.1 != a.1 {
        changed.push("slot_rig".to_string());
    }
    if b.2 != a.2 {
        changed.push("active_skin".to_string());
    }
    if b.3 != a.3 {
        changed.push("pose".to_string());
    }
    if b.4 != a.4 {
        changed.push("ik_goals".to_string());
    }
    if b.5 != a.5 {
        changed.push("joint_limits".to_string());
    }
    if b.6 != a.6 {
        changed.push("skinned_mesh".to_string());
    }
    if b.7 != a.7 {
        changed.push("clips".to_string());
    }
    if b.8 != a.8 {
        changed.push("active_clip".to_string());
    }
    if before.definitions != after.definitions {
        changed.push("definitions".to_string());
    }
    if before.instances != after.instances {
        changed.push("instances".to_string());
    }
    if before.selected_instance != after.selected_instance {
        changed.push("selected_instance".to_string());
    }
    changed
}

/// Build the [`RigDelta`] between an optional previous state and
/// the next state.
pub fn delta_between(before: Option<&RigStudioState>, after: &RigStudioState) -> RigDelta {
    match before {
        None => RigDelta {
            before_revision: None,
            after_revision: Some(rig_revision(after)),
            changed: vec!["rig_studio".to_string()],
        },
        Some(previous) => RigDelta {
            before_revision: Some(rig_revision(previous)),
            after_revision: Some(rig_revision(after)),
            changed: changed_sections(previous, after),
        },
    }
}

/// The undoable envelope committing `next`, authored by
/// `principal` (typed TASK-281; the wire string is
/// [`Principal::to_wire`]) — the one command construction every
/// surface shares (its inverse, captured by the processor from
/// the document's previous state, is what undo applies).
pub fn envelope_for(next: &RigStudioState, principal: &Principal) -> CommandEnvelope {
    CommandEnvelope {
        command: Command::SetRigStudioState {
            state: Some(next.clone()),
        },
        metadata: crate::command::CommandMetadata::now(principal.clone()),
    }
}
