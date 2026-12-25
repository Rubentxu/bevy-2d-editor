//! Shared semantic rigging service (TASK-236, R03; TASK-281).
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
//! identity (see [`RigContractError`]).
//!
//! TASK-281: the pure vocabulary lives in
//! `editor_model::rig_contract`; this service is the single rig
//! orchestration and also owns native persistence authorship —
//! the former `rig_authoring` module (`SceneService::get_rig` /
//! `apply_rig_op`, `RigInfo`, `RigStoreError`) is folded into the
//! persistence section at the end of this file, authoring as
//! [`RigService::editor_cli`] instead of a free-form string.

use editor_model::Principal;
use editor_model::SceneDocument;
use editor_model::ids::StableId;
use editor_model::ports::RigServicePort;
use editor_model::rig_contract::{
    RigContractError, RigOp, RigOutcome, current_rig_revision, delta_between, envelope_for,
    rig_revision,
};
use editor_model::rig_ik::IkResult;
use editor_model::rig_studio::RigStudioState;
use editor_model::rig_templates::{RigTemplateKind, RigTemplateParams};

/// Resolve a template slug to its kind (shared by the slug op).
fn kind_for_slug(slug: &str) -> Result<RigTemplateKind, RigContractError> {
    RigTemplateKind::all()
        .iter()
        .copied()
        .find(|k| k.slug() == slug)
        .ok_or_else(|| RigContractError::InvalidInput(format!("unknown rig template '{slug}'")))
}

/// The one orchestration behind every surface: revision guard,
/// pure edit on a clone, sync + validate, envelope + delta.
/// Native inherent methods and the port trait both delegate
/// here, so the WASM bridge provably runs this same code.
fn apply_rig_op_core(
    doc: &SceneDocument,
    principal: &Principal,
    expected_revision: Option<&str>,
    op: &RigOp,
) -> Result<RigOutcome, RigContractError> {
    let current = doc.rig_studio();
    let actual_revision = current.as_ref().map(rig_revision);
    if let Some(expected) = expected_revision {
        let expected_norm: Option<String> = if expected.is_empty() {
            None
        } else {
            Some(expected.to_string())
        };
        if expected_norm != actual_revision {
            return Err(RigContractError::RevisionConflict {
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
            let mut state = current.clone().ok_or(RigContractError::NoRigState)?;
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
                } => {
                    state.set_instance_bone_rotation(instance_id, bone, *rotation_rad, *snap_rad)?
                }
                RigOp::CreateFromTemplate { .. } | RigOp::CreateFromTemplateSlug { .. } => {
                    unreachable!("create ops are handled above")
                }
            }
            state
        }
    };

    // Model mutators already write the canonical registries
    // and validate (TASK-258); refresh the derived
    // compatibility view once more so the persisted state and
    // its revision are computed from a consistent aggregate.
    next.refresh_compat_view();
    next.validate()?;

    let delta = delta_between(current.as_ref(), &next);
    let envelope = envelope_for(&next, principal);
    Ok(RigOutcome {
        state: next,
        envelope,
        delta,
        ik_report,
    })
}

/// Native semantic rigging service — the one rig
/// orchestration (TASK-281: the model module is now the pure
/// `rig_contract`, so "service" denotes only this type). Stateless
/// apart from the typed [`Principal`] authoring produced
/// envelopes (and, through [`Self::editor_cli`], the native
/// persistence path in this module); every method is a guarded
/// [`RigOp`](editor_model::rig_contract::RigOp) application
/// against a borrowed document — apply the returned outcome's
/// envelope through the operation log to commit, or use the
/// store-backed `SceneService` persistence helpers below.
#[derive(Debug, Clone)]
pub struct RigService {
    principal: Principal,
}

impl RigService {
    /// A service authoring commands as `principal`, typed
    /// (TASK-281) instead of the former free-form authorship
    /// string; the envelope wire form is
    /// [`Principal::to_wire`] (`"user"`, `"agent:<id>"`, …).
    pub fn new(principal: Principal) -> Self {
        Self { principal }
    }

    /// The native CLI/MCP persistence author (TASK-281): wire
    /// `"agent:editor-cli"`, the former `RIG_CLI_AUTHORSHIP`.
    /// Persistence through `SceneService::apply_rig_op` stamps
    /// envelopes as this principal.
    pub fn editor_cli() -> Self {
        Self::new(Principal::Agent("editor-cli".to_string()))
    }

    /// Typed author stamped on produced envelopes.
    pub fn principal(&self) -> &Principal {
        &self.principal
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
    ) -> Result<RigOutcome, RigContractError> {
        apply_rig_op_core(doc, &self.principal, expected_revision, op)
    }

    /// Create a rig from a template bundle.
    pub fn create_from_template(
        &self,
        doc: &SceneDocument,
        expected_revision: Option<&str>,
        kind: RigTemplateKind,
        params: &RigTemplateParams,
        seed: u64,
    ) -> Result<RigOutcome, RigContractError> {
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
    ) -> Result<RigOutcome, RigContractError> {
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
    ) -> Result<RigOutcome, RigContractError> {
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
    ) -> Result<RigOutcome, RigContractError> {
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
    ) -> Result<RigOutcome, RigContractError> {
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
    ) -> Result<RigOutcome, RigContractError> {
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
    ) -> Result<RigOutcome, RigContractError> {
        self.apply_op(
            doc,
            expected_revision,
            &RigOp::SetActiveSkin { skin: skin.clone() },
        )
    }

    /// Generate a walk cycle baked to a clip (loaded active).
    pub fn generate_walk_clip(
        &self,
        doc: &SceneDocument,
        expected_revision: Option<&str>,
        clip_name: &str,
    ) -> Result<RigOutcome, RigContractError> {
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
    ) -> Result<RigOutcome, RigContractError> {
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
    ) -> Result<RigOutcome, RigContractError> {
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
    ) -> Result<RigOutcome, RigContractError> {
        self.apply_op(
            doc,
            expected_revision,
            &RigOp::AddInstance {
                definition_id: definition_id.clone(),
                instance_id: instance_id.clone(),
            },
        )
    }

    /// Select an instance (the derived compatibility view
    /// follows the canonical selection — TASK-258).
    pub fn select_instance(
        &self,
        doc: &SceneDocument,
        expected_revision: Option<&str>,
        instance_id: &StableId,
    ) -> Result<RigOutcome, RigContractError> {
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
    ) -> Result<RigOutcome, RigContractError> {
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
        principal: &Principal,
        expected_revision: Option<&str>,
        op: &RigOp,
    ) -> Result<RigOutcome, RigContractError> {
        apply_rig_op_core(doc, principal, expected_revision, op)
    }
}

// ─────────────────────────────────────────────────────────────────────
// Native persistence (TASK-238; folded from `rig_authoring`, TASK-281)
//
// Persists this service's outcomes through the same filesystem
// store and revision discipline as every other native authoring
// op: read the scene, run the one
// [`RigOp`](editor_model::rig_contract::RigOp) through
// [`RigService::editor_cli`] on the parsed document, commit the
// resulting state, and write back under the read-revision guard
// (`mutate_scene` discipline spelled out below). The service's
// undoable `SetRigStudioState` envelope carries the committed
// state; committing it natively is the processor's own semantics
// (`editor-bevy` `processor`: validate, then
// `doc.set_rig_studio(state)`) — the service has already
// validated, so the direct set is byte-equivalent. Undo history
// stays in the GUI session, exactly as for the TASK-192/193 ops.
//
// Two revision guards, kept distinct on purpose:
// - the *rig* revision (`expected_rig_revision`) is the
//   `RigService` contract (SHA-256 of the canonical rig-studio
//   JSON): a stale writer gets the service's structured
//   `revision_conflict` error — with its `expected_revision` /
//   `actual_revision` fields naming *rig* revisions — and
//   nothing is written;
// - the *scene* revision guards the write itself (read
//   revision), so a concurrent scene write between read and save
//   surfaces as the shared `SemanticError::RevisionConflict`
//   instead of a silent overwrite. Both failures carry code
//   `revision_conflict` (exit 4 at the CLI) and leave the stored
//   scene untouched.
//
// TASK-260 distinguishes the stages: the service guard above is
// the *preflight* (checked against the document as read); the
// store write under the scene read revision is the *commit CAS*.
// When the commit CAS refuses because another writer landed
// first, the stored scene is re-read and the rig revision
// re-checked: if the rig itself moved under the guarded
// consumer, the failure surfaces as the typed rig
// `RevisionConflict` (rig `expected_revision` /
// `actual_revision`), not the scene-level one. A scene-only race
// (rig unmoved, or unguarded caller) keeps the scene-level
// conflict.
//
// Rig failures keep their service codes and typed fields
// verbatim ([`RigStoreError::Rig`]): `no_rig_state`,
// `revision_conflict`, `invalid_input`, `unknown_definition`,
// `unknown_instance`, `orphan_instance`, … exactly as the WASM
// bridge's `{ok:false, error}` envelope exposes them, so CLI,
// MCP (which forwards the CLI dispatch error object unchanged)
// and the GUI all surface equivalent errors by construction.
// Store failures keep the shared `SemanticError` vocabulary.

#[cfg(not(target_arch = "wasm32"))]
use serde::Serialize;

#[cfg(not(target_arch = "wasm32"))]
use crate::scene_service::{SceneInfo, SceneService, SemanticError};

/// Failure of one native rig operation: portable store/scene
/// failures keep the shared [`SemanticError`] vocabulary, rig
/// service rejections keep their exact contract error (code,
/// message and typed FK/conflict fields).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub enum RigStoreError {
    /// Scene/store failure (`not_found`, scene-level
    /// `revision_conflict`, `invalid_input`, `store_error`).
    Semantic(SemanticError),
    /// Rig contract rejection, verbatim from `RigService`.
    Rig(RigContractError),
}

#[cfg(not(target_arch = "wasm32"))]
impl From<SemanticError> for RigStoreError {
    fn from(error: SemanticError) -> Self {
        RigStoreError::Semantic(error)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<RigContractError> for RigStoreError {
    fn from(error: RigContractError) -> Self {
        RigStoreError::Rig(error)
    }
}

/// Bounded summary of the rig studio state stored in one scene:
/// enough to discover ids and revisions for guarded follow-up ops
/// without returning the whole state (full state stays available
/// through the GUI bridge / scene document itself). `rig_revision`
/// is `None` exactly when the scene carries no rig studio state.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RigInfo {
    /// Logical store path of the scene.
    pub path: String,
    /// Rig content revision (`None` = no rig state stored).
    pub rig_revision: Option<String>,
    /// Number of bones in the flat (selected-instance) skeleton.
    pub bone_count: usize,
    /// Skin ids in the flat slot rig, in order.
    pub skin_ids: Vec<String>,
    /// Currently selected skin id.
    pub active_skin: Option<String>,
    /// Bone-clip names, in order.
    pub clip_names: Vec<String>,
    /// Clip loaded in the timeline, when any.
    pub active_clip: Option<String>,
    /// Registered definition ids (TASK-235).
    pub definition_ids: Vec<String>,
    /// Instance ids (TASK-235).
    pub instance_ids: Vec<String>,
    /// Selected instance id (TASK-258 canonical selection).
    pub selected_instance: Option<String>,
}

#[cfg(not(target_arch = "wasm32"))]
impl SceneService {
    /// Summarize the rig studio state persisted in the scene at
    /// `path` (TASK-238 `rig.get`): revision plus bounded identity
    /// lists. A scene without rig state is a successful read with
    /// `rig_revision: None` and empty lists — mutations against it
    /// are the ones that fail with `no_rig_state`.
    pub fn get_rig(&self, path: &str) -> Result<RigInfo, SemanticError> {
        let (_, doc) = self.read_scene(path)?;
        Ok(match doc.rig_studio() {
            None => RigInfo {
                path: path.to_string(),
                rig_revision: None,
                bone_count: 0,
                skin_ids: Vec::new(),
                active_skin: None,
                clip_names: Vec::new(),
                active_clip: None,
                definition_ids: Vec::new(),
                instance_ids: Vec::new(),
                selected_instance: None,
            },
            // TASK-258: identity lists are read from the
            // canonical selected definition/instance.
            Some(state) => RigInfo {
                path: path.to_string(),
                rig_revision: Some(rig_revision(&state)),
                bone_count: state
                    .selected_pair()
                    .map_or(0, |(def, _)| def.skeleton.bones.len()),
                skin_ids: state.selected_pair().map_or_else(Vec::new, |(def, _)| {
                    def.slot_rig
                        .skins
                        .iter()
                        .map(|skin| skin.id.as_str().to_string())
                        .collect()
                }),
                active_skin: state
                    .selected_pair()
                    .map(|(_, inst)| inst.active_skin.as_str().to_string()),
                clip_names: state.selected_pair().map_or_else(Vec::new, |(_, inst)| {
                    inst.clips.iter().map(|clip| clip.name.clone()).collect()
                }),
                active_clip: state
                    .selected_pair()
                    .and_then(|(_, inst)| inst.active_clip.clone()),
                definition_ids: state
                    .definitions
                    .iter()
                    .map(|def| def.id.as_str().to_string())
                    .collect(),
                instance_ids: state
                    .instances
                    .iter()
                    .map(|inst| inst.id.as_str().to_string())
                    .collect(),
                selected_instance: state
                    .selected_instance
                    .as_ref()
                    .map(|id| id.as_str().to_string()),
            },
        })
    }

    /// Apply one semantic rig op to the scene at `path` and persist
    /// the result (TASK-238): the rig-revision guard runs inside
    /// the service, the write is guarded by the scene read
    /// revision. On any failure nothing is written. The returned
    /// outcome carries the service delta (before/after rig
    /// revisions, changed sections) and the IK report for
    /// `SetIkTarget`, identical to what the GUI bridge commits.
    /// Persistence authors as [`RigService::editor_cli`]
    /// (TASK-281) — the service owns this authorship.
    pub fn apply_rig_op(
        &self,
        path: &str,
        op: &RigOp,
        expected_rig_revision: Option<&str>,
    ) -> Result<(SceneInfo, RigOutcome), RigStoreError> {
        use crate::adapters::filesystem::{ReplaceOutcome, content_revision};
        use crate::scene_service::canonical_scene_bytes;

        // Same read-modify-write discipline as `mutate_scene`
        // (authoring.rs), spelled out here because the closure
        // error must stay the service error, not `SemanticError`:
        // the write is guarded by the scene revision read at
        // operation start, so a concurrent scene write surfaces as
        // the shared scene-level `revision_conflict`.
        let (bytes, mut doc) = self.read_scene(path)?;
        let read_revision = content_revision(&bytes);
        let service = RigService::editor_cli();
        let outcome = service.apply_op(&doc, expected_rig_revision, op)?;
        doc.set_rig_studio(Some(outcome.state.clone()));
        let new_bytes = canonical_scene_bytes(&doc);
        match self
            .store()
            .replace_if_revision(path, Some(&read_revision), &new_bytes)
            .map_err(SemanticError::from_store)?
        {
            ReplaceOutcome::Written => Ok((Self::summary(path, &new_bytes, &doc), outcome)),
            ReplaceOutcome::RevisionConflict { actual } => {
                // Commit-stage CAS re-check (TASK-260): the store
                // refused under the scene read revision. Re-read
                // and re-check the *rig* revision the consumer
                // guarded on; a rig that moved in between surfaces
                // as the typed rig conflict, distinguishable from
                // the preflight guard and from a scene-only race.
                let rig_conflict = self.read_scene(path).ok().and_then(|(_, current)| {
                    commit_stage_rig_conflict(expected_rig_revision, &current)
                });
                match rig_conflict {
                    Some(error) => Err(RigStoreError::Rig(error)),
                    None => Err(RigStoreError::Semantic(SemanticError::RevisionConflict {
                        path: path.to_string(),
                        expected: read_revision,
                        actual,
                    })),
                }
            }
        }
    }
}

/// Commit-stage rig conflict check (TASK-260): given the rig
/// revision a consumer guarded its op on and the document as
/// currently stored, decide whether the rig moved under that
/// consumer. Normalization mirrors the service guard:
/// `Some("")` expects absent, `Some(rev)` expects exactly
/// `rev`, `None` (unguarded) never conflicts here. A mismatch
/// yields the typed conflict with the *rig* revisions; a match
/// (or an unguarded caller) yields `None`, leaving the
/// scene-level conflict in charge.
#[cfg(not(target_arch = "wasm32"))]
fn commit_stage_rig_conflict(
    expected_rig_revision: Option<&str>,
    doc: &SceneDocument,
) -> Option<RigContractError> {
    let expected = expected_rig_revision?;
    let actual = current_rig_revision(doc);
    let expected_norm: Option<String> = if expected.is_empty() {
        None
    } else {
        Some(expected.to_string())
    };
    if expected_norm == actual {
        None
    } else {
        Some(RigContractError::RevisionConflict {
            expected: expected.to_string(),
            actual,
        })
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use editor_model::rig_studio::RigStudioState;
    use editor_model::rig_templates::{RigTemplateKind, RigTemplateParams};
    use serde_json::Value;

    fn doc_with_rig() -> (SceneDocument, String) {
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
        let revision = rig_revision(&state);
        let mut doc = SceneDocument::default();
        doc.set_rig_studio(Some(state));
        (doc, revision)
    }

    #[test]
    fn commit_stage_distinguishes_rig_move_from_scene_only_race() {
        let (doc, revision) = doc_with_rig();

        // Rig unmoved under the consumer: no rig conflict (the
        // scene-level conflict stays in charge).
        assert!(commit_stage_rig_conflict(Some(&revision), &doc).is_none());
        // Unguarded caller: never a rig conflict at commit stage.
        assert!(commit_stage_rig_conflict(None, &doc).is_none());

        // Another writer moved the rig: typed rig conflict naming
        // the consumer's expected and the winner's actual.
        let err = commit_stage_rig_conflict(Some(""), &doc).expect("expect-absent vs present");
        assert_eq!(err.code().as_str(), "revision_conflict");
        assert_eq!(err.error_object()["expected_revision"], "");
        assert_eq!(err.error_object()["actual_revision"], revision);
        let err = commit_stage_rig_conflict(Some("stale-rev"), &doc).expect("stale vs present");
        assert_eq!(err.error_object()["expected_revision"], "stale-rev");
        assert_eq!(err.error_object()["actual_revision"], revision);

        // Absent rig: expect-absent matches, any revision conflicts
        // with `actual: null`.
        let empty = SceneDocument::default();
        assert!(commit_stage_rig_conflict(Some(""), &empty).is_none());
        let err = commit_stage_rig_conflict(Some("some-rev"), &empty).expect("rev vs absent");
        assert_eq!(err.error_object()["actual_revision"], Value::Null);
    }

    #[test]
    fn editor_cli_principal_wire_is_the_historical_cli_authorship() {
        // TASK-281: typed replacement for the former
        // `RIG_CLI_AUTHORSHIP` string — wire must stay identical.
        assert_eq!(
            RigService::editor_cli().principal().to_wire(),
            "agent:editor-cli"
        );
        assert_eq!(RigService::editor_cli().principal().kind(), "agent");
    }
}
