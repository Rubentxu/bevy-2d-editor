//! Shared semantic rigging service (TASK-236, R03).
//!
//! One orchestration executes every rig mutation — create from
//! template, bone pose edits, IK re-solve, skin weights, active
//! skin, walk bake / clip edits, instance add/select/edit — for
//! native surfaces and, through the
//! [`editor_model::ports::RigServicePort`] cell, for the WASM
//! rig bridge alike. The service never mutates the document it
//! is given: it guards on the expected content revision, runs
//! the pure `editor-model` edit on a clone of the persisted
//! [`RigStudioState`], revalidates, and returns a [`RigOutcome`]
//! whose undoable `SetRigStudioState` envelope the caller applies
//! through the existing document operation log (native processor
//! or the GUI session), so undo/redo are the log's own. A
//! revision conflict or a model rejection produces no outcome —
//! there is nothing to apply, and the document is untouched by
//! construction. Foreign-key failures keep their typed
//! `UnknownDefinition` / `UnknownInstance` / `OrphanInstance`
//! identity (see [`RigServiceError`]).

use editor_model::SceneDocument;
use editor_model::ids::StableId;
use editor_model::ports::RigServicePort;
use editor_model::rig_ik::IkResult;
use editor_model::rig_service::{
    RigOp, RigOutcome, RigServiceError, current_rig_revision, delta_between, envelope_for,
    rig_revision,
};
use editor_model::rig_studio::RigStudioState;
use editor_model::rig_templates::{RigTemplateKind, RigTemplateParams};

/// Resolve a template slug to its kind (shared by the slug op).
fn kind_for_slug(slug: &str) -> Result<RigTemplateKind, RigServiceError> {
    RigTemplateKind::all()
        .iter()
        .copied()
        .find(|k| k.slug() == slug)
        .ok_or_else(|| {
            RigServiceError::InvalidInput(format!("unknown rig template '{slug}'"))
        })
}

/// The one orchestration behind every surface: revision guard,
/// pure edit on a clone, sync + validate, envelope + delta.
/// Native inherent methods and the port trait both delegate
/// here, so the WASM bridge provably runs this same code.
fn apply_rig_op_core(
    doc: &SceneDocument,
    authorship: &str,
    expected_revision: Option<&str>,
    op: &RigOp,
) -> Result<RigOutcome, RigServiceError> {
    let current = doc.rig_studio();
    let actual_revision = current.as_ref().map(rig_revision);
    if let Some(expected) = expected_revision {
        let expected_norm: Option<String> = if expected.is_empty() {
            None
        } else {
            Some(expected.to_string())
        };
        if expected_norm != actual_revision {
            return Err(RigServiceError::RevisionConflict {
                expected: expected.to_string(),
                actual: actual_revision,
            });
        }
    }

    let mut ik_report: Option<IkResult> = None;
    let mut next: RigStudioState = match op {
        RigOp::CreateFromTemplate { kind, params, seed } => {
            RigStudioState::from_template(*kind, params, *seed)?
        }
        RigOp::CreateFromTemplateSlug { slug, size, seed } => {
            let kind = kind_for_slug(slug)?;
            let mut params = kind.default_params();
            params.size = *size;
            RigStudioState::from_template(kind, &params, *seed)?
        }
        edit => {
            let mut state = current.clone().ok_or(RigServiceError::NoRigState)?;
            match edit {
                RigOp::SetBoneRotation {
                    bone,
                    rotation_rad,
                    snap_rad,
                } => state.set_bone_rotation(bone, *rotation_rad, *snap_rad)?,
                RigOp::SetBoneTranslation {
                    bone,
                    x,
                    y,
                    snap_units,
                } => state.set_bone_translation(bone, *x, *y, *snap_units)?,
                RigOp::SetIkTarget { x, y } => {
                    ik_report = Some(state.set_ik_target((*x, *y))?);
                }
                RigOp::SetVertexWeight {
                    vertex,
                    bone,
                    weight,
                } => state.set_vertex_weight(*vertex as usize, bone, *weight)?,
                RigOp::SetActiveSkin { skin } => state.set_active_skin(skin)?,
                RigOp::GenerateWalkClip { clip_name } => {
                    state.generate_walk_clip(clip_name)?;
                }
                RigOp::SetActiveClip { clip_name } => {
                    state.set_active_clip(clip_name.as_deref())?;
                }
                RigOp::EditClipRotationKey {
                    clip_name,
                    bone,
                    key_index,
                    rotation_rad,
                } => state.edit_clip_rotation_key(
                    clip_name,
                    bone,
                    *key_index as usize,
                    *rotation_rad,
                )?,
                RigOp::AddInstance {
                    definition_id,
                    instance_id,
                } => {
                    state.add_instance(definition_id, instance_id.clone())?;
                }
                RigOp::SelectInstance { instance_id } => {
                    state.select_instance(instance_id)?;
                }
                RigOp::SetInstanceBoneRotation {
                    instance_id,
                    bone,
                    rotation_rad,
                    snap_rad,
                } => state.set_instance_bone_rotation(
                    instance_id,
                    bone,
                    *rotation_rad,
                    *snap_rad,
                )?,
                RigOp::CreateFromTemplate { .. } | RigOp::CreateFromTemplateSlug { .. } => {
                    unreachable!("create ops are handled above")
                }
            }
            state
        }
    };

    // Model mutators already sync/validate; synchronize once more
    // so the persisted mirror is folded into the v2 registries
    // before the envelope (and its revision) are computed.
    next.sync_or_migrate();
    next.validate()?;

    let delta = delta_between(current.as_ref(), &next);
    let envelope = envelope_for(&next, authorship);
    Ok(RigOutcome {
        state: next,
        envelope,
        delta,
        ik_report,
    })
}

/// Native semantic rigging service. Stateless apart from command
/// authorship; every method is a guarded
/// [`RigOp`](editor_model::rig_service::RigOp) application
/// against a borrowed document — apply the returned outcome's
/// envelope through the operation log to commit.
#[derive(Debug, Clone)]
pub struct RigService {
    authorship: String,
}

impl RigService {
    /// A service authoring commands as `authorship`
    /// (`"user"`, `"agent:<id>"`, …), like `CommandMetadata`.
    pub fn new(authorship: impl Into<String>) -> Self {
        Self {
            authorship: authorship.into(),
        }
    }

    /// Command authorship stamped on produced envelopes.
    pub fn authorship(&self) -> &str {
        &self.authorship
    }

    /// Current rig revision of `doc` (`None` = no rig state) —
    /// the value guarded callers pass back as `expected`.
    pub fn current_revision(doc: &SceneDocument) -> Option<String> {
        current_rig_revision(doc)
    }

    /// Full operation-shape entry point (the port's contract).
    pub fn apply_op(
        &self,
        doc: &SceneDocument,
        expected_revision: Option<&str>,
        op: &RigOp,
    ) -> Result<RigOutcome, RigServiceError> {
        apply_rig_op_core(doc, &self.authorship, expected_revision, op)
    }

    /// Create a rig from a template bundle.
    pub fn create_from_template(
        &self,
        doc: &SceneDocument,
        expected_revision: Option<&str>,
        kind: RigTemplateKind,
        params: &RigTemplateParams,
        seed: u64,
    ) -> Result<RigOutcome, RigServiceError> {
        self.apply_op(
            doc,
            expected_revision,
            &RigOp::CreateFromTemplate {
                kind,
                params: params.clone(),
                seed,
            },
        )
    }

    /// Create a rig by template slug + size (bridge shape).
    pub fn create_from_template_slug(
        &self,
        doc: &SceneDocument,
        expected_revision: Option<&str>,
        slug: &str,
        size: f32,
        seed: u64,
    ) -> Result<RigOutcome, RigServiceError> {
        self.apply_op(
            doc,
            expected_revision,
            &RigOp::CreateFromTemplateSlug {
                slug: slug.to_string(),
                size,
                seed,
            },
        )
    }

    /// Set a bone's pose rotation override (radians, snapped).
    pub fn set_bone_rotation(
        &self,
        doc: &SceneDocument,
        expected_revision: Option<&str>,
        bone: &StableId,
        rotation_rad: f32,
        snap_rad: f32,
    ) -> Result<RigOutcome, RigServiceError> {
        self.apply_op(
            doc,
            expected_revision,
            &RigOp::SetBoneRotation {
                bone: bone.clone(),
                rotation_rad,
                snap_rad,
            },
        )
    }

    /// Set a bone's pose translation override (parent space).
    pub fn set_bone_translation(
        &self,
        doc: &SceneDocument,
        expected_revision: Option<&str>,
        bone: &StableId,
        x: f32,
        y: f32,
        snap_units: f32,
    ) -> Result<RigOutcome, RigServiceError> {
        self.apply_op(
            doc,
            expected_revision,
            &RigOp::SetBoneTranslation {
                bone: bone.clone(),
                x,
                y,
                snap_units,
            },
        )
    }

    /// Move the IK goal target; the outcome carries the report.
    pub fn set_ik_target(
        &self,
        doc: &SceneDocument,
        expected_revision: Option<&str>,
        target: (f32, f32),
    ) -> Result<RigOutcome, RigServiceError> {
        self.apply_op(
            doc,
            expected_revision,
            &RigOp::SetIkTarget {
                x: target.0,
                y: target.1,
            },
        )
    }

    /// Set one bone's raw influence on one vertex (renormalised).
    pub fn set_vertex_weight(
        &self,
        doc: &SceneDocument,
        expected_revision: Option<&str>,
        vertex: u32,
        bone: &StableId,
        weight: f32,
    ) -> Result<RigOutcome, RigServiceError> {
        self.apply_op(
            doc,
            expected_revision,
            &RigOp::SetVertexWeight {
                vertex,
                bone: bone.clone(),
                weight,
            },
        )
    }

    /// Select the active skin.
    pub fn set_active_skin(
        &self,
        doc: &SceneDocument,
        expected_revision: Option<&str>,
        skin: &StableId,
    ) -> Result<RigOutcome, RigServiceError> {
        self.apply_op(
            doc,
            expected_revision,
            &RigOp::SetActiveSkin {
                skin: skin.clone(),
            },
        )
    }

    /// Generate a walk cycle baked to a clip (loaded active).
    pub fn generate_walk_clip(
        &self,
        doc: &SceneDocument,
        expected_revision: Option<&str>,
        clip_name: &str,
    ) -> Result<RigOutcome, RigServiceError> {
        self.apply_op(
            doc,
            expected_revision,
            &RigOp::GenerateWalkClip {
                clip_name: clip_name.to_string(),
            },
        )
    }

    /// Load a clip in the timeline (`None` clears it).
    pub fn set_active_clip(
        &self,
        doc: &SceneDocument,
        expected_revision: Option<&str>,
        clip_name: Option<&str>,
    ) -> Result<RigOutcome, RigServiceError> {
        self.apply_op(
            doc,
            expected_revision,
            &RigOp::SetActiveClip {
                clip_name: clip_name.map(str::to_string),
            },
        )
    }

    /// Edit one rotation key's value in a clip.
    pub fn edit_clip_rotation_key(
        &self,
        doc: &SceneDocument,
        expected_revision: Option<&str>,
        clip_name: &str,
        bone: &StableId,
        key_index: u32,
        rotation_rad: f32,
    ) -> Result<RigOutcome, RigServiceError> {
        self.apply_op(
            doc,
            expected_revision,
            &RigOp::EditClipRotationKey {
                clip_name: clip_name.to_string(),
                bone: bone.clone(),
                key_index,
                rotation_rad,
            },
        )
    }

    /// Add an instance of a registered definition and select it.
    pub fn add_instance(
        &self,
        doc: &SceneDocument,
        expected_revision: Option<&str>,
        definition_id: &StableId,
        instance_id: &StableId,
    ) -> Result<RigOutcome, RigServiceError> {
        self.apply_op(
            doc,
            expected_revision,
            &RigOp::AddInstance {
                definition_id: definition_id.clone(),
                instance_id: instance_id.clone(),
            },
        )
    }

    /// Select an instance (flat mirror follows the selection).
    pub fn select_instance(
        &self,
        doc: &SceneDocument,
        expected_revision: Option<&str>,
        instance_id: &StableId,
    ) -> Result<RigOutcome, RigServiceError> {
        self.apply_op(
            doc,
            expected_revision,
            &RigOp::SelectInstance {
                instance_id: instance_id.clone(),
            },
        )
    }

    /// Set a bone rotation on any instance (selected or not).
    pub fn set_instance_bone_rotation(
        &self,
        doc: &SceneDocument,
        expected_revision: Option<&str>,
        instance_id: &StableId,
        bone: &StableId,
        rotation_rad: f32,
        snap_rad: f32,
    ) -> Result<RigOutcome, RigServiceError> {
        self.apply_op(
            doc,
            expected_revision,
            &RigOp::SetInstanceBoneRotation {
                instance_id: instance_id.clone(),
                bone: bone.clone(),
                rotation_rad,
                snap_rad,
            },
        )
    }
}

impl RigServicePort for RigService {
    fn apply_rig_op(
        &self,
        doc: &SceneDocument,
        authorship: &str,
        expected_revision: Option<&str>,
        op: &RigOp,
    ) -> Result<RigOutcome, RigServiceError> {
        apply_rig_op_core(doc, authorship, expected_revision, op)
    }
}
