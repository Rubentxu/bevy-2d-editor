//! Native rigging authoring over the stored scene document
//! (TASK-238, R05).
//!
//! Persists the shared semantic rig service's
//! ([`crate::rig_service::RigService`], TASK-236) outcomes through
//! the same filesystem store and revision discipline as every
//! other native authoring op: read the scene, run the one
//! [`RigOp`](editor_model::rig_service::RigOp) through the
//! service on the parsed document, commit the resulting state,
//! and write back under the read-revision guard
//! (`mutate_scene`). The service's undoable
//! `SetRigStudioState` envelope carries the committed state;
//! committing it natively is the processor's own semantics
//! (`editor-bevy` `processor`: validate, then
//! `doc.set_rig_studio(state)`) — the service has already
//! validated, so the direct set is byte-equivalent. Undo history
//! stays in the GUI session, exactly as for the TASK-192/193 ops.
//!
//! Two revision guards, kept distinct on purpose:
//! - the *rig* revision (`expected_rig_revision`) is the
//!   `RigService` contract (SHA-256 of the canonical rig-studio
//!   JSON): a stale writer gets the service's structured
//!   `revision_conflict` error — with its `expected_revision` /
//!   `actual_revision` fields naming *rig* revisions — and
//!   nothing is written;
//! - the *scene* revision guards the write itself inside
//!   `mutate_scene` (read revision), so a concurrent scene write
//!   between read and save surfaces as the shared
//!   `SemanticError::RevisionConflict` instead of a silent
//!   overwrite. Both failures carry code `revision_conflict`
//!   (exit 4 at the CLI) and leave the stored scene untouched.
//!
//! Rig failures keep their service codes and typed fields
//! verbatim ([`RigStoreError::Rig`]): `no_rig_state`,
//! `revision_conflict`, `invalid_input`, `unknown_definition`,
//! `unknown_instance`, `orphan_instance`, … exactly as the WASM
//! bridge's `{ok:false, error}` envelope exposes them, so CLI,
//! MCP (which forwards the CLI dispatch error object unchanged)
//! and the GUI all surface equivalent errors by construction.
//! Store failures keep the shared [`SemanticError`] vocabulary.

use editor_model::rig_service::{RigOp, RigOutcome, RigServiceError, rig_revision};
use serde::Serialize;

use crate::rig_service::RigService;
use crate::scene_service::{SceneInfo, SceneService, SemanticError};

/// Authorship stamped on rig envelopes produced by the native
/// surfaces (the GUI bridge stamps `"user"` for the human session;
/// agent-driven surfaces stamp their own identity, like the
/// service's other callers).
pub const RIG_CLI_AUTHORSHIP: &str = "agent:editor-cli";

/// Failure of one native rig operation: portable store/scene
/// failures keep the shared [`SemanticError`] vocabulary, rig
/// service rejections keep their exact service error (code,
/// message and typed FK/conflict fields).
#[derive(Debug)]
pub enum RigStoreError {
    /// Scene/store failure (`not_found`, scene-level
    /// `revision_conflict`, `invalid_input`, `store_error`).
    Semantic(SemanticError),
    /// Rig service rejection, verbatim from `RigService`.
    Rig(RigServiceError),
}

impl From<SemanticError> for RigStoreError {
    fn from(error: SemanticError) -> Self {
        RigStoreError::Semantic(error)
    }
}

impl From<RigServiceError> for RigStoreError {
    fn from(error: RigServiceError) -> Self {
        RigStoreError::Rig(error)
    }
}

/// Bounded summary of the rig studio state stored in one scene:
/// enough to discover ids and revisions for guarded follow-up ops
/// without returning the whole state (full state stays available
/// through the GUI bridge / scene document itself). `rig_revision`
/// is `None` exactly when the scene carries no rig studio state.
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
        let service = RigService::new(RIG_CLI_AUTHORSHIP);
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
                Err(RigStoreError::Semantic(SemanticError::RevisionConflict {
                    path: path.to_string(),
                    expected: read_revision,
                    actual,
                }))
            }
        }
    }
}
