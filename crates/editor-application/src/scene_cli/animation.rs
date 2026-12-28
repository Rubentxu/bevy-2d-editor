//! Animation clip and marker commands (TASK-195). Parsing (the `AnimationCommand` subcommand
//! enum), its command-name mapping and its handler live
//! here together (TASK-703); the shared envelope/error/
//! exit-code contract stays in `super` (mod.rs).

use clap::Subcommand;
use editor_model::animation_clip::{AnimationClip, AnimationMarker};
use serde_json::{Value, json};
use std::path::PathBuf;

use super::{CliError, Outcome, authoring_service, invalid_input, scene_envelope};

#[derive(Debug, Subcommand)]
pub(super) enum AnimationCommand {
    /// Create or replace one scene animation clip (TASK-193).
    /// `--clip` is a JSON AnimationClip object.
    AnimClipUpsert {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        clip: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Remove one scene animation clip by name (TASK-193).
    AnimClipRemove {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Rename one scene animation clip (TASK-193).
    AnimClipRename {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        old_name: String,
        #[arg(long)]
        new_name: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// List a scene's animation clips (TASK-193).
    AnimClipList {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
    },
    /// Add one timed marker to a clip (TASK-193).
    AnimMarkerAdd {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        clip_name: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        elapsed_ms: u32,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Remove one timed marker from a clip (TASK-193).
    AnimMarkerRemove {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        clip_name: String,
        #[arg(long)]
        marker_name: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Assign a clip to an entity's Sprite2D; omit `--clip-name` to clear (TASK-193).
    /// `--auto-play` (`true`/`false`, default `true` — the preview
    /// runtime's absent-key default) is written as `clip_auto_play`
    /// together with the clip (TASK-419 shared assign semantics).
    AnimAssign {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        entity_id: String,
        #[arg(long)]
        clip_name: Option<String>,
        #[arg(long, value_parser = clap::value_parser!(bool))]
        auto_play: Option<bool>,
        #[arg(long)]
        expected_revision: Option<String>,
    },
}

impl AnimationCommand {
    pub(super) fn name(&self) -> &'static str {
        match self {
            AnimationCommand::AnimClipUpsert { .. } => "anim-clip-upsert",
            AnimationCommand::AnimClipRemove { .. } => "anim-clip-remove",
            AnimationCommand::AnimClipRename { .. } => "anim-clip-rename",
            AnimationCommand::AnimClipList { .. } => "anim-clip-list",
            AnimationCommand::AnimMarkerAdd { .. } => "anim-marker-add",
            AnimationCommand::AnimMarkerRemove { .. } => "anim-marker-remove",
            AnimationCommand::AnimAssign { .. } => "anim-assign",
        }
    }
}

/// Animation clip and marker commands (TASK-195).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
pub(super) fn run_animation_command(command: AnimationCommand) -> Result<Outcome, CliError> {
    match command {
        AnimationCommand::AnimClipUpsert {
            project_dir,
            path,
            clip,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let clip: AnimationClip = serde_json::from_str(&clip)
                .map_err(|e| invalid_input(format!("--clip is not an AnimationClip: {e}")))?;
            let (info, stored, previous) =
                service.upsert_animation_clip(&path, clip, expected_revision.as_deref())?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "anim-clip-upsert",
                json!({
                    "clip": serde_json::to_value(&stored).expect("clip serializes"),
                    "previous_clip": serde_json::to_value(&previous).expect("previous serializes"),
                }),
            )))
        }
        AnimationCommand::AnimClipRemove {
            project_dir,
            path,
            name,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, report) =
                service.remove_animation_clip(&path, &name, expected_revision.as_deref())?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "anim-clip-remove",
                json!({
                    "clip": serde_json::to_value(&report.removed_clip).expect("clip serializes"),
                    "linked_entities": report.linked_entities,
                    "linked_instances": report.linked_instances,
                    "previous_autoplays": report.previous_autoplays,
                }),
            )))
        }
        AnimationCommand::AnimClipRename {
            project_dir,
            path,
            old_name,
            new_name,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, report) = service.rename_animation_clip(
                &path,
                &old_name,
                &new_name,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "anim-clip-rename",
                json!({
                    "renamed": report.renamed,
                    "clip": report.new_name,
                    "linked_entities": report.linked_entities,
                    "linked_instances": report.linked_instances,
                }),
            )))
        }
        AnimationCommand::AnimClipList { project_dir, path } => {
            let service = authoring_service(&project_dir)?;
            let clips = service.list_animation_clips(&path)?;
            let listed: Vec<Value> = clips
                .iter()
                .map(|c| serde_json::to_value(c).expect("clip serializes"))
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "anim-clip-list",
                "path": path,
                "count": listed.len(),
                "clips": listed,
            })))
        }
        AnimationCommand::AnimMarkerAdd {
            project_dir,
            path,
            clip_name,
            name,
            elapsed_ms,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let marker = AnimationMarker { name, elapsed_ms };
            let (info, clip) = service.add_animation_marker(
                &path,
                &clip_name,
                marker,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "anim-marker-add",
                json!({ "clip": serde_json::to_value(&clip).expect("clip serializes") }),
            )))
        }
        AnimationCommand::AnimMarkerRemove {
            project_dir,
            path,
            clip_name,
            marker_name,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, clip) = service.remove_animation_marker(
                &path,
                &clip_name,
                &marker_name,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "anim-marker-remove",
                json!({ "clip": serde_json::to_value(&clip).expect("clip serializes") }),
            )))
        }
        AnimationCommand::AnimAssign {
            project_dir,
            path,
            entity_id,
            clip_name,
            auto_play,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            // Default true mirrors the preview runtime's absent-key
            // default (and the GUI checkbox default); the shared
            // assign always writes the explicit value (TASK-419).
            let (info, report) = service.assign_animation_clip(
                &path,
                &entity_id,
                clip_name.as_deref(),
                auto_play.unwrap_or(true),
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "anim-assign",
                json!({
                    "previous_clip": report.previous_clip,
                    "previous_clip_auto_play": report.previous_auto_play,
                    "clip": report.clip,
                    "clip_auto_play": report.auto_play,
                }),
            )))
        }
    }
}
