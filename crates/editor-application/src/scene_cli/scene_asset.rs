//! Instance placement and scene-asset file commands (TASK-192). Parsing (the `SceneAssetCommand` subcommand
//! enum), its command-name mapping and its handler live
//! here together (TASK-703); the shared envelope/error/
//! exit-code contract stays in `super` (mod.rs).

use clap::Subcommand;
use serde_json::{Value, json};
use std::path::PathBuf;

use super::{
    CliError, Outcome, authoring_service, invalid_input, parse_components, parse_json_arg,
    scene_envelope,
};

#[derive(Debug, Subcommand)]
pub(super) enum SceneAssetCommand {
    /// Place a Scene Asset as a new Scene Instance (TASK-192).
    /// `--translation` is a JSON object (e.g. `{"x":1,"y":2}`).
    InstancePlace {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        /// Logical path of the Scene Asset, e.g. `characters/hero`.
        #[arg(long)]
        asset_ref: String,
        #[arg(long)]
        translation: Option<String>,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Remove a placed Scene Instance (TASK-192).
    InstanceRemove {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        instance_id: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Import a binary texture file into `resources/` of the project
    /// (TASK-192), writing its `.meta.json` sidecar.
    AssetImport {
        #[arg(long)]
        project_dir: PathBuf,
        /// File to import (read by this process).
        #[arg(long)]
        from: PathBuf,
        /// In-project asset name, e.g. `hero.png`.
        #[arg(long)]
        name: String,
        /// MIME type, e.g. `image/png`.
        #[arg(long)]
        mime_type: String,
    },
    /// Create an empty Scene Asset body plus catalog entry (TASK-192).
    AssetCreate {
        #[arg(long)]
        project_dir: PathBuf,
        /// Logical path, e.g. `characters/hero`.
        #[arg(long)]
        logical_path: String,
        /// Role: actor|fragment|screen|level|ui|effect.
        #[arg(long)]
        role: String,
    },
    /// List Scene Assets stored in the project (TASK-192).
    AssetList {
        #[arg(long)]
        project_dir: PathBuf,
    },
    /// Reopen a Scene Asset body (TASK-192).
    AssetOpen {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
    },
    /// Add an entity to a Scene Asset (TASK-192). `--components` is a
    /// JSON array of `{type_id, values}` objects.
    AssetAddEntity {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        local_id: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        local_path: Option<String>,
        #[arg(long)]
        components: Option<String>,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Create an empty TileLayer on a Scene Asset (TASK-564).
    AssetCreateTileLayer {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        layer_id: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        tileset_id: String,
        #[arg(long)]
        grid_width: Option<u32>,
        #[arg(long)]
        grid_height: Option<u32>,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Paint one tile on a Scene Asset TileLayer (TASK-192).
    AssetPaintTile {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        layer_id: String,
        #[arg(long)]
        x: i32,
        #[arg(long)]
        y: i32,
        #[arg(long)]
        tileset_id: String,
        #[arg(long)]
        local_index: u32,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Erase one tile from a Scene Asset TileLayer (TASK-192).
    AssetEraseTile {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        layer_id: String,
        #[arg(long)]
        x: i32,
        #[arg(long)]
        y: i32,
        #[arg(long)]
        expected_revision: Option<String>,
    },
}

impl SceneAssetCommand {
    pub(super) fn name(&self) -> &'static str {
        match self {
            SceneAssetCommand::InstancePlace { .. } => "instance-place",
            SceneAssetCommand::InstanceRemove { .. } => "instance-remove",
            SceneAssetCommand::AssetImport { .. } => "asset-import",
            SceneAssetCommand::AssetCreate { .. } => "asset-create",
            SceneAssetCommand::AssetList { .. } => "asset-list",
            SceneAssetCommand::AssetOpen { .. } => "asset-open",
            SceneAssetCommand::AssetAddEntity { .. } => "asset-add-entity",
            SceneAssetCommand::AssetCreateTileLayer { .. } => "asset-create-tile-layer",
            SceneAssetCommand::AssetPaintTile { .. } => "asset-paint-tile",
            SceneAssetCommand::AssetEraseTile { .. } => "asset-erase-tile",
        }
    }
}

/// Instance placement and scene-asset file commands (TASK-192).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
pub(super) fn run_scene_asset_command(command: SceneAssetCommand) -> Result<Outcome, CliError> {
    match command {
        SceneAssetCommand::InstancePlace {
            project_dir,
            path,
            asset_ref,
            translation,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let translation = match &translation {
                Some(text) => Some(parse_json_arg(text, "translation")?),
                None => None,
            };
            let (info, instance) = service.place_instance(
                &path,
                &asset_ref,
                translation,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "instance-place",
                json!({ "instance": serde_json::to_value(&instance).expect("instance serializes") }),
            )))
        }
        SceneAssetCommand::InstanceRemove {
            project_dir,
            path,
            instance_id,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, instance) =
                service.remove_instance(&path, &instance_id, expected_revision.as_deref())?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "instance-remove",
                json!({ "instance": serde_json::to_value(&instance).expect("instance serializes") }),
            )))
        }
        SceneAssetCommand::AssetImport {
            project_dir,
            from,
            name,
            mime_type,
        } => {
            let bytes = std::fs::read(&from).map_err(|e| {
                invalid_input(format!("cannot read --from {}: {e}", from.display()))
            })?;
            let service = authoring_service(&project_dir)?;
            let info = service.import_asset_file(&name, &mime_type, &bytes)?;
            let mut out = serde_json::to_value(&info).expect("asset file info serializes");
            out["ok"] = json!(true);
            out["command"] = json!("asset-import");
            Ok(Outcome::Json(out))
        }
        SceneAssetCommand::AssetCreate {
            project_dir,
            logical_path,
            role,
        } => {
            let service = authoring_service(&project_dir)?;
            let info = service.create_scene_asset(&logical_path, &role)?;
            let mut out = serde_json::to_value(&info).expect("scene asset info serializes");
            out["ok"] = json!(true);
            out["command"] = json!("asset-create");
            Ok(Outcome::Json(out))
        }
        SceneAssetCommand::AssetList { project_dir } => {
            let service = authoring_service(&project_dir)?;
            let assets = service.list_scene_assets()?;
            let listed: Vec<Value> = assets
                .iter()
                .map(|a| serde_json::to_value(a).expect("catalog row serializes"))
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "asset-list",
                "count": listed.len(),
                "assets": listed,
            })))
        }
        SceneAssetCommand::AssetOpen {
            project_dir,
            logical_path,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, doc) = service.open_scene_asset(&logical_path)?;
            let mut out = serde_json::to_value(&info).expect("scene asset info serializes");
            out["ok"] = json!(true);
            out["command"] = json!("asset-open");
            out["asset"] = serde_json::to_value(&doc).expect("asset doc serializes");
            Ok(Outcome::Json(out))
        }
        SceneAssetCommand::AssetAddEntity {
            project_dir,
            logical_path,
            local_id,
            name,
            local_path,
            components,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let components = parse_components(components)?;
            let (info, entity) = service.add_scene_asset_entity(
                &logical_path,
                &local_id,
                &name,
                local_path.as_deref(),
                components,
                expected_revision.as_deref(),
            )?;
            let mut out = serde_json::to_value(&info).expect("scene asset info serializes");
            out["ok"] = json!(true);
            out["command"] = json!("asset-add-entity");
            out["entity"] = serde_json::to_value(&entity).expect("asset entity serializes");
            Ok(Outcome::Json(out))
        }
        SceneAssetCommand::AssetCreateTileLayer {
            project_dir,
            logical_path,
            layer_id,
            name,
            tileset_id,
            grid_width,
            grid_height,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let info = service.create_tile_layer(
                &logical_path,
                &layer_id,
                &name,
                &tileset_id,
                grid_width,
                grid_height,
                expected_revision.as_deref(),
            )?;
            let mut out = serde_json::to_value(&info).expect("scene asset info serializes");
            out["ok"] = json!(true);
            out["command"] = json!("asset-create-tile-layer");
            out["layer_id"] = json!(layer_id);
            Ok(Outcome::Json(out))
        }
        SceneAssetCommand::AssetPaintTile {
            project_dir,
            logical_path,
            layer_id,
            x,
            y,
            tileset_id,
            local_index,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let info = service.paint_tile(
                &logical_path,
                &layer_id,
                x,
                y,
                &tileset_id,
                local_index,
                expected_revision.as_deref(),
            )?;
            let mut out = serde_json::to_value(&info).expect("scene asset info serializes");
            out["ok"] = json!(true);
            out["command"] = json!("asset-paint-tile");
            Ok(Outcome::Json(out))
        }
        SceneAssetCommand::AssetEraseTile {
            project_dir,
            logical_path,
            layer_id,
            x,
            y,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let info =
                service.erase_tile(&logical_path, &layer_id, x, y, expected_revision.as_deref())?;
            let mut out = serde_json::to_value(&info).expect("scene asset info serializes");
            out["ok"] = json!(true);
            out["command"] = json!("asset-erase-tile");
            Ok(Outcome::Json(out))
        }
    }
}
