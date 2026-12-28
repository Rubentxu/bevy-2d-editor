//! Rig studio commands (TASK-238/260). Parsing (the `RigCommand` subcommand
//! enum), its command-name mapping and its handler live
//! here together (TASK-703); the shared envelope/error/
//! exit-code contract stays in `super` (mod.rs).

use crate::scene_service::SceneInfo;
use clap::Subcommand;
use editor_model::ids::StableId;
use editor_model::rig_contract::{RigOp, RigOutcome, RigResponseMode};
use serde_json::{Value, json};
use std::path::PathBuf;

use super::{CliError, Outcome, authoring_service, scene_envelope};

#[derive(Debug, Subcommand)]
pub(super) enum RigCommand {
    /// Summarize the rig studio state stored in a scene (TASK-238).
    /// `--expected-revision` is not taken: reads are unguarded.
    RigGet {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
    },
    /// Create a rig from a template slug (TASK-238, slug form of
    /// `RigOp::CreateFromTemplateSlug`). `--seed` defaults to 42,
    /// like the GUI bridge. `--expected-revision` is the *rig*
    /// revision (`""` = expect no rig state yet), not the scene
    /// revision other authoring ops guard on — see `rig-get`.
    RigCreate {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        slug: String,
        #[arg(long)]
        size: f32,
        #[arg(long, default_value_t = 42)]
        seed: u64,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Set a bone's pose rotation override, radians (TASK-238).
    RigSetBoneRotation {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        bone: String,
        #[arg(long, allow_negative_numbers = true)]
        rotation_rad: f32,
        #[arg(long, default_value_t = 0.0)]
        snap_rad: f32,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Set a bone's pose translation override, parent space (TASK-238).
    RigSetBoneTranslation {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        bone: String,
        #[arg(long, allow_negative_numbers = true)]
        x: f32,
        #[arg(long, allow_negative_numbers = true)]
        y: f32,
        #[arg(long, default_value_t = 0.0)]
        snap_units: f32,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Move the IK goal target; the re-solved pose is committed and
    /// the solver report rides the envelope as `ik` (TASK-238).
    RigSetIkTarget {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long, allow_negative_numbers = true)]
        x: f32,
        #[arg(long, allow_negative_numbers = true)]
        y: f32,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Set one bone's raw influence on one vertex (renormalised) (TASK-238).
    RigSetVertexWeight {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        vertex: u32,
        #[arg(long)]
        bone: String,
        #[arg(long)]
        weight: f32,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Select the active skin by id (TASK-238).
    RigSetActiveSkin {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        skin: String,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Generate a walk cycle baked to a clip (loaded active) (TASK-238).
    RigGenerateWalkClip {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        clip_name: String,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Load a clip in the timeline; omit `--clip-name` to clear (TASK-238).
    RigSetActiveClip {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        clip_name: Option<String>,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Edit one rotation key's value in a clip (TASK-238).
    RigEditClipRotationKey {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        clip_name: String,
        #[arg(long)]
        bone: String,
        #[arg(long)]
        key_index: u32,
        #[arg(long, allow_negative_numbers = true)]
        rotation_rad: f32,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Add an instance of a registered definition (TASK-238).
    RigAddInstance {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        definition_id: String,
        #[arg(long)]
        instance_id: String,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Select an instance (TASK-238).
    RigSelectInstance {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        instance_id: String,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
    /// Set a bone rotation on any instance, selected or not (TASK-238).
    RigSetInstanceBoneRotation {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        instance_id: String,
        #[arg(long)]
        bone: String,
        #[arg(long, allow_negative_numbers = true)]
        rotation_rad: f32,
        #[arg(long, default_value_t = 0.0)]
        snap_rad: f32,
        #[arg(long)]
        expected_revision: Option<String>,
        /// Include the full next rig state as `rig_state` in the
        /// response (TASK-260 snapshot opt-in; default delta-only).
        #[arg(long)]
        include_snapshot: bool,
    },
}

impl RigCommand {
    pub(super) fn name(&self) -> &'static str {
        match self {
            RigCommand::RigGet { .. } => "rig-get",
            RigCommand::RigCreate { .. } => "rig-create",
            RigCommand::RigSetBoneRotation { .. } => "rig-set-bone-rotation",
            RigCommand::RigSetBoneTranslation { .. } => "rig-set-bone-translation",
            RigCommand::RigSetIkTarget { .. } => "rig-set-ik-target",
            RigCommand::RigSetVertexWeight { .. } => "rig-set-vertex-weight",
            RigCommand::RigSetActiveSkin { .. } => "rig-set-active-skin",
            RigCommand::RigGenerateWalkClip { .. } => "rig-generate-walk-clip",
            RigCommand::RigSetActiveClip { .. } => "rig-set-active-clip",
            RigCommand::RigEditClipRotationKey { .. } => "rig-edit-clip-rotation-key",
            RigCommand::RigAddInstance { .. } => "rig-add-instance",
            RigCommand::RigSelectInstance { .. } => "rig-select-instance",
            RigCommand::RigSetInstanceBoneRotation { .. } => "rig-set-instance-bone-rotation",
        }
    }
}

/// Open the shared authoring service over a project directory.
/// Success envelope for a rig mutation (TASK-238): shared scene
/// summary fields (scene `revision` included) plus the rig result —
/// `rig_revision` (after), the service `delta`, and `ik` on IK ops
/// in the bridge's own field shape (`wasm_rig_studio::ok_response`
/// subset: status/error/achieved/target). TASK-260: the reply is
/// delta + confirmation by default; `--include-snapshot` opts in
/// to the full next state under `rig_state`.
fn rig_envelope(
    info: &SceneInfo,
    command: &str,
    outcome: &RigOutcome,
    include_snapshot: bool,
) -> Value {
    let mut extra = json!({
        "rig_revision": outcome.delta.after_revision,
        "delta": outcome.delta.to_json(),
    });
    if RigResponseMode::from_include_snapshot(include_snapshot).includes_snapshot() {
        extra["rig_state"] = serde_json::to_value(&outcome.state).expect("rig state serializes");
    }
    if let Some(report) = &outcome.ik_report {
        extra["ik"] = json!({
            "status": format!("{:?}", report.status),
            "error": report.error,
            "achieved_x": report.achieved.x,
            "achieved_y": report.achieved.y,
            "target_x": report.target.x,
            "target_y": report.target.y,
        });
    }
    scene_envelope(info, command, extra)
}

/// Rig studio commands (TASK-238/260).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
pub(super) fn run_rig_command(command: RigCommand) -> Result<Outcome, CliError> {
    match command {
        RigCommand::RigGet { project_dir, path } => {
            let service = authoring_service(&project_dir)?;
            let rig = service.get_rig(&path)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "rig-get",
                "rig": serde_json::to_value(&rig).expect("rig info serializes"),
            })))
        }
        RigCommand::RigCreate {
            project_dir,
            path,
            slug,
            size,
            seed,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::CreateFromTemplateSlug { slug, size, seed };
            let (info, outcome) = service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-create",
                &outcome,
                include_snapshot,
            )))
        }
        RigCommand::RigSetBoneRotation {
            project_dir,
            path,
            bone,
            rotation_rad,
            snap_rad,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::SetBoneRotation {
                bone: StableId::new(bone),
                rotation_rad,
                snap_rad,
            };
            let (info, outcome) = service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-set-bone-rotation",
                &outcome,
                include_snapshot,
            )))
        }
        RigCommand::RigSetBoneTranslation {
            project_dir,
            path,
            bone,
            x,
            y,
            snap_units,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::SetBoneTranslation {
                bone: StableId::new(bone),
                x,
                y,
                snap_units,
            };
            let (info, outcome) = service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-set-bone-translation",
                &outcome,
                include_snapshot,
            )))
        }
        RigCommand::RigSetIkTarget {
            project_dir,
            path,
            x,
            y,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::SetIkTarget { x, y };
            let (info, outcome) = service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-set-ik-target",
                &outcome,
                include_snapshot,
            )))
        }
        RigCommand::RigSetVertexWeight {
            project_dir,
            path,
            vertex,
            bone,
            weight,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::SetVertexWeight {
                vertex,
                bone: StableId::new(bone),
                weight,
            };
            let (info, outcome) = service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-set-vertex-weight",
                &outcome,
                include_snapshot,
            )))
        }
        RigCommand::RigSetActiveSkin {
            project_dir,
            path,
            skin,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::SetActiveSkin {
                skin: StableId::new(skin),
            };
            let (info, outcome) = service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-set-active-skin",
                &outcome,
                include_snapshot,
            )))
        }
        RigCommand::RigGenerateWalkClip {
            project_dir,
            path,
            clip_name,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::GenerateWalkClip { clip_name };
            let (info, outcome) = service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-generate-walk-clip",
                &outcome,
                include_snapshot,
            )))
        }
        RigCommand::RigSetActiveClip {
            project_dir,
            path,
            clip_name,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::SetActiveClip { clip_name };
            let (info, outcome) = service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-set-active-clip",
                &outcome,
                include_snapshot,
            )))
        }
        RigCommand::RigEditClipRotationKey {
            project_dir,
            path,
            clip_name,
            bone,
            key_index,
            rotation_rad,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::EditClipRotationKey {
                clip_name,
                bone: StableId::new(bone),
                key_index,
                rotation_rad,
            };
            let (info, outcome) = service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-edit-clip-rotation-key",
                &outcome,
                include_snapshot,
            )))
        }
        RigCommand::RigAddInstance {
            project_dir,
            path,
            definition_id,
            instance_id,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::AddInstance {
                definition_id: StableId::new(definition_id),
                instance_id: StableId::new(instance_id),
            };
            let (info, outcome) = service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-add-instance",
                &outcome,
                include_snapshot,
            )))
        }
        RigCommand::RigSelectInstance {
            project_dir,
            path,
            instance_id,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::SelectInstance {
                instance_id: StableId::new(instance_id),
            };
            let (info, outcome) = service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-select-instance",
                &outcome,
                include_snapshot,
            )))
        }
        RigCommand::RigSetInstanceBoneRotation {
            project_dir,
            path,
            instance_id,
            bone,
            rotation_rad,
            snap_rad,
            expected_revision,
            include_snapshot,
        } => {
            let service = authoring_service(&project_dir)?;
            let op = RigOp::SetInstanceBoneRotation {
                instance_id: StableId::new(instance_id),
                bone: StableId::new(bone),
                rotation_rad,
                snap_rad,
            };
            let (info, outcome) = service.apply_rig_op(&path, &op, expected_revision.as_deref())?;
            Ok(Outcome::Json(rig_envelope(
                &info,
                "rig-set-instance-bone-rotation",
                &outcome,
                include_snapshot,
            )))
        }
    }
}
