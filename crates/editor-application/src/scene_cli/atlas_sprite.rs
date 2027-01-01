//! Atlas packing and sprite sheet commands (TASK-220). Parsing (the `AtlasSpriteCommand` subcommand
//! enum), its command-name mapping and its handler live
//! here together (TASK-703); the shared envelope/error/
//! exit-code contract stays in `super` (mod.rs).

use clap::Subcommand;
use serde_json::json;
use std::path::PathBuf;

use super::{CliError, Outcome, invalid_input};

#[derive(Debug, Subcommand)]
pub(super) enum AtlasSpriteCommand {
    /// Batch-pack a directory of PNGs into atlas sheets (TASK-220,
    /// C14): writes `plan.json` + `atlas_<index>.png` files to the
    /// output directory and reports the outcome envelope. All image
    /// files are read from the input directory only.
    AtlasPack {
        /// Directory holding the source `.png` files (non-recursive).
        #[arg(long)]
        input_dir: PathBuf,
        /// Output directory for `plan.json` and sheet PNGs.
        #[arg(long)]
        output_dir: PathBuf,
        /// Packing algorithm: `maxrects` (default) or `grid`.
        #[arg(long)]
        algorithm: Option<String>,
        /// Rotation policy: `only_if_needed` (default), `try_both`
        /// or `never`.
        #[arg(long)]
        rotation: Option<String>,
        /// Bin capacity width in px (default 2048).
        #[arg(long)]
        max_width: Option<u32>,
        /// Bin capacity height in px (default 2048).
        #[arg(long)]
        max_height: Option<u32>,
        /// Padding ring around every frame in px (default 2).
        #[arg(long)]
        padding: Option<u32>,
        /// Edge-replication extrusion width in px (default 0,
        /// must be <= padding).
        #[arg(long)]
        extrude: Option<u32>,
        /// Round sheet sizes up to a power of two.
        #[arg(long)]
        power_of_two: bool,
        /// Disable alpha trimming (pack full frames).
        #[arg(long)]
        no_trim: bool,
    },
    /// Batch-pack an associated texture set (TASK-221, C15): one
    /// directory of PNGs per map, packed once (shared distribution)
    /// and composed per map under `<output-dir>/<map>/`.
    AtlasPackSet {
        /// Root holding one subdirectory per map slug
        /// (`color/`, `normal/`, `emissive/`, `custom_<name>/`).
        /// Ignored when `--map` entries are given.
        #[arg(long)]
        set_dir: Option<PathBuf>,
        /// Map directory override, repeatable: `color=<path>`.
        #[arg(long = "map")]
        maps: Vec<String>,
        /// Output directory for `plan.json` and per-map sheets.
        #[arg(long)]
        output_dir: PathBuf,
        /// Texture set name (default: set-dir name or `texture-set`).
        #[arg(long)]
        name: Option<String>,
        /// Packing algorithm: `maxrects` (default), `grid` or
        /// `bitmap` (mask-aware occupancy).
        #[arg(long)]
        algorithm: Option<String>,
        /// Rotation policy: `only_if_needed` (default), `try_both`
        /// or `never`.
        #[arg(long)]
        rotation: Option<String>,
        /// Bin capacity width in px (default 2048).
        #[arg(long)]
        max_width: Option<u32>,
        /// Bin capacity height in px (default 2048).
        #[arg(long)]
        max_height: Option<u32>,
        /// Padding ring around every frame in px (default 2).
        #[arg(long)]
        padding: Option<u32>,
        /// Edge-replication extrusion width in px (rect modes;
        /// must be 0 for `bitmap`).
        #[arg(long)]
        extrude: Option<u32>,
        /// Round sheet sizes up to a power of two.
        #[arg(long)]
        power_of_two: bool,
        /// Disable alpha trimming (trim authority = color map).
        #[arg(long)]
        no_trim: bool,
        /// Resolution variant, repeatable: `name:scale`
        /// (e.g. `1x:1`, `0.5x:0.5`).
        #[arg(long = "variant")]
        variants: Vec<String>,
        /// Memory cap: max untrimmed px per expanded frame.
        #[arg(long)]
        max_px_per_sheet: Option<u64>,
        /// Memory cap: max estimated decoded bytes of the set.
        #[arg(long)]
        max_bytes_per_set: Option<u64>,
    },
    /// Split one PNG into cell PNGs (TASK-221, C15): grid cells or
    /// fixed tiles, row-major stable ids.
    AtlasSplit {
        /// Source PNG to split.
        #[arg(long)]
        input_file: PathBuf,
        /// Output directory for `<base>_<row>_<col>.png` cells.
        #[arg(long)]
        output_dir: PathBuf,
        /// Grid columns (with `--rows`).
        #[arg(long)]
        cols: Option<u32>,
        /// Grid rows (with `--cols`).
        #[arg(long)]
        rows: Option<u32>,
        /// Tile width in px (with `--tile-height`).
        #[arg(long)]
        tile_width: Option<u32>,
        /// Tile height in px (with `--tile-width`).
        #[arg(long)]
        tile_height: Option<u32>,
        /// Cell id base (default: input file stem).
        #[arg(long)]
        base: Option<String>,
    },
    /// Generate aligned normal/emissive maps from a colour
    /// directory and pack the texture set (TASK-224, C18): heights
    /// are derived from colour pixels, normals converted, and the
    /// SAME shared C15 distribution packs color/normal/emissive.
    IlluminatorPackSet {
        /// Directory holding the colour `.png` files.
        #[arg(long)]
        color_dir: PathBuf,
        /// Directory holding matching emissive `.png` files
        /// (default: generate black emissive maps).
        #[arg(long)]
        emissive_dir: Option<PathBuf>,
        /// Output directory for `plan.json` and per-map sheets.
        #[arg(long)]
        output_dir: PathBuf,
        /// Texture set name (default: `illuminated-set`).
        #[arg(long)]
        name: Option<String>,
        /// Packing algorithm: `maxrects` (default) or `grid`.
        #[arg(long)]
        algorithm: Option<String>,
        /// Rotation policy: `only_if_needed` (default), `try_both`
        /// or `never`.
        #[arg(long)]
        rotation: Option<String>,
        /// Bin capacity width in px (default 2048).
        #[arg(long)]
        max_width: Option<u32>,
        /// Bin capacity height in px (default 2048).
        #[arg(long)]
        max_height: Option<u32>,
        /// Padding ring around every frame in px (default 2).
        #[arg(long)]
        padding: Option<u32>,
        /// Edge-replication extrusion width in px (default 0).
        #[arg(long)]
        extrude: Option<u32>,
        /// Round sheet sizes up to a power of two.
        #[arg(long)]
        power_of_two: bool,
        /// Disable alpha trimming (trim authority = color map).
        #[arg(long)]
        no_trim: bool,
        /// Normal-map gradient strength (default 2).
        #[arg(long)]
        normal_strength: Option<f32>,
        /// Gradient operator: `sobel` (default) or `central`.
        #[arg(long)]
        gradient: Option<String>,
        /// Normal convention: `opengl` (default) or `directx`.
        #[arg(long)]
        convention: Option<String>,
        /// Height seeding: `luminance`, `alpha` or
        /// `luminance_times_alpha` (default).
        #[arg(long)]
        height_source: Option<String>,
        /// Tile mode: wrap-aware gradients along the seams.
        #[arg(long)]
        tile: bool,
        /// Resolution variant, repeatable: `name:scale`.
        #[arg(long = "variant")]
        variants: Vec<String>,
        /// Memory cap: max untrimmed px per expanded frame.
        #[arg(long)]
        max_px_per_sheet: Option<u64>,
        /// Memory cap: max estimated decoded bytes of the set.
        #[arg(long)]
        max_bytes_per_set: Option<u64>,
    },
    /// Export a sprite sidecar JSON to a sheet PNG + sidecar pair
    /// (TASK-222, C16): the PNG is the flattened sheet, the sidecar
    /// carries every layer/metadata unchanged.
    SpriteExport {
        /// Source sidecar JSON (the sprite document).
        #[arg(long)]
        from: PathBuf,
        /// Output sheet PNG path.
        #[arg(long)]
        png_out: PathBuf,
        /// Output sidecar path (default: `<png stem>.sprite.json`
        /// beside the PNG).
        #[arg(long)]
        sidecar_out: Option<PathBuf>,
    },
    /// Import a sprite (TASK-222, C16): with `--sidecar`, imports
    /// the lossless PNG+sidecar pair (cross-checked pixel-exactly);
    /// without it, imports a bare sheet PNG via `--cols`/`--rows`
    /// with declared defaults. Writes the document sidecar JSON to
    /// `--out`.
    SpriteImport {
        /// Source sheet PNG.
        #[arg(long)]
        png: PathBuf,
        /// Source sidecar JSON (pair import when given).
        #[arg(long)]
        sidecar: Option<PathBuf>,
        /// Grid columns (sheet-only import; with `--rows`).
        #[arg(long)]
        cols: Option<u32>,
        /// Grid rows (sheet-only import; with `--cols`).
        #[arg(long)]
        rows: Option<u32>,
        /// Default fps for sheet-only import (default 12).
        #[arg(long)]
        fps: Option<u32>,
        /// Output sidecar JSON path.
        #[arg(long)]
        out: PathBuf,
    },
    /// Apply one atomic batch transform to a sprite sidecar in
    /// place (TASK-222, C16): `flip-h`, `flip-v`, `rotate-cw90`,
    /// `rotate-ccw90` or `rotate-180` over `--all` frames, an
    /// inclusive `--frames 0-2` / comma list, or a `--tag` range
    /// (exactly one selector required).
    SpriteBatch {
        /// Sprite sidecar JSON (read, transformed, rewritten).
        #[arg(long)]
        sprite: PathBuf,
        /// Transform slug.
        #[arg(long)]
        op: String,
        /// Frame selector: inclusive range `a-b` or list `a,b,c`.
        #[arg(long)]
        frames: Option<String>,
        /// Tag name selector (the tag's inclusive frame range).
        #[arg(long)]
        tag: Option<String>,
        /// Apply to every frame.
        #[arg(long)]
        all: bool,
    },
    /// Send one Sprite frame to the atlas source batch preserving its
    /// provenance (TASK-765): select by sprite sidecar reference +
    /// `--expected-revision`, write the exact flattened frame crop
    /// PNG and upsert its `sources.json` entry inside the project.
    /// Retrying does not duplicate the source; a removed origin,
    /// stale revision or output outside the project is rejected
    /// before any write, preserving the last valid result.
    SpriteToAtlas {
        /// Project directory; `--output-dir` must stay inside it.
        #[arg(long)]
        project_dir: PathBuf,
        /// Sprite sidecar JSON (the origin reference).
        #[arg(long)]
        sprite: PathBuf,
        /// Frame index to export (0-based).
        #[arg(long)]
        frame: usize,
        /// Expected content revision of the sprite sidecar (stale
        /// revision rejects with `revision_conflict`).
        #[arg(long)]
        expected_revision: Option<String>,
        /// Output directory inside the project for the crop PNG and
        /// `sources.json` provenance manifest.
        #[arg(long)]
        output_dir: PathBuf,
    },
    /// Compose frames with one atomic batch and export the second
    /// frame flattened (TASK-798): loads the sprite sidecar inside
    /// the project, guards it with `--expected-revision`, applies
    /// the `--op` batch transform (one of `--frames`/`--tag`/`--all`)
    /// through the pure sprite core, writes the flattened
    /// `--export-frame` PNG and the rewritten sidecar, then re-reads
    /// the sidecar and verifies pixels/durations/revision before
    /// reporting success. Rejections write nothing.
    SpriteComposeExport {
        /// Project directory; `--sprite` and `--png-out` must stay
        /// inside it.
        #[arg(long)]
        project_dir: PathBuf,
        /// Sprite sidecar JSON inside the project (rewritten in
        /// place with the composed frames).
        #[arg(long)]
        sprite: PathBuf,
        /// Batch transform slug: `flip-h`, `flip-v`, `rotate-cw90`,
        /// `rotate-ccw90` or `rotate-180`.
        #[arg(long)]
        op: String,
        /// Frame selector: inclusive range `a-b` or list `a,b,c`.
        #[arg(long)]
        frames: Option<String>,
        /// Tag name selector (the tag's inclusive frame range).
        #[arg(long)]
        tag: Option<String>,
        /// Apply to every frame.
        #[arg(long)]
        all: bool,
        /// Frame index to export flattened (0-based).
        #[arg(long)]
        export_frame: usize,
        /// Expected content revision of the sprite sidecar (stale
        /// revision rejects with `revision_conflict`).
        #[arg(long)]
        expected_revision: Option<String>,
        /// Output flattened frame PNG path inside the project.
        #[arg(long)]
        png_out: PathBuf,
    },
    /// Apply explicit sprite ops from a JSON file and regenerate
    /// the flattened frame PNG (TASK-820): loads the sprite
    /// sidecar inside the project, guards it with
    /// `--expected-revision`, applies every op in `--ops-file`
    /// (a JSON array of typed sprite ops: paint/erase strokes,
    /// layer visibility/opacity, …) in order, writes the
    /// flattened `--export-frame` PNG and the rewritten sidecar
    /// atomically, then re-reads the sidecar and verifies
    /// pixels/durations/revision before reporting success. A
    /// missing or broken source is rejected naming its path and
    /// leaves the last valid PNG untouched; the outcome reports
    /// `derived_only` so a bare-sheet derivative is never
    /// presented as an authored multilayer source.
    SpriteRegenerate {
        /// Project directory; `--sprite` and `--png-out` must stay
        /// inside it.
        #[arg(long)]
        project_dir: PathBuf,
        /// Sprite sidecar JSON inside the project (rewritten in
        /// place with the applied ops).
        #[arg(long)]
        sprite: PathBuf,
        /// JSON file holding the ops array to apply in order.
        #[arg(long)]
        ops_file: PathBuf,
        /// Frame index to export flattened (0-based).
        #[arg(long)]
        export_frame: usize,
        /// Expected content revision of the sprite sidecar (stale
        /// revision rejects with `revision_conflict`).
        #[arg(long)]
        expected_revision: Option<String>,
        /// Output flattened frame PNG path inside the project.
        #[arg(long)]
        png_out: PathBuf,
    },
    /// Guarded atlas repack preserving clip references (TASK-821,
    /// E2-02): loads the scene JSON inside `--project-dir`, reads
    /// a candidate `{sources, options}` request file, and reports
    /// the per-piece impact (trim, padding, page, uses, affected
    /// clips) WITHOUT writing. With `--apply` plus
    /// `--expected-clip-revision` (the token a preview printed),
    /// it publishes the new sources, plan pages and clip frame
    /// rects remapped by piece identity as one unit, rewriting
    /// the scene file atomically; a clip edited since the preview
    /// rejects with `revision_conflict`, and an over-capacity
    /// piece or invalid trim writes nothing at all.
    AtlasRepack {
        /// Project directory; `--scene` must stay inside it.
        #[arg(long)]
        project_dir: PathBuf,
        /// Scene JSON file inside the project carrying the
        /// persisted `atlas_studio` state and `animation_clips`.
        #[arg(long)]
        scene: PathBuf,
        /// JSON file holding the repack candidate
        /// (`{"sources": [...], "options": {...}}`).
        #[arg(long)]
        request_file: PathBuf,
        /// Publish the repack (default: preview only, no write).
        #[arg(long)]
        apply: bool,
        /// Clip-list revision from the preview this apply
        /// confirms; required with `--apply`.
        #[arg(long)]
        expected_clip_revision: Option<String>,
    },
}

impl AtlasSpriteCommand {
    pub(super) fn name(&self) -> &'static str {
        match self {
            AtlasSpriteCommand::AtlasPack { .. } => "atlas-pack",
            AtlasSpriteCommand::AtlasPackSet { .. } => "atlas-pack-set",
            AtlasSpriteCommand::AtlasSplit { .. } => "atlas-split",
            AtlasSpriteCommand::IlluminatorPackSet { .. } => "illuminator-pack-set",
            AtlasSpriteCommand::SpriteExport { .. } => "sprite-export",
            AtlasSpriteCommand::SpriteImport { .. } => "sprite-import",
            AtlasSpriteCommand::SpriteBatch { .. } => "sprite-batch",
            AtlasSpriteCommand::SpriteToAtlas { .. } => "sprite-to-atlas",
            AtlasSpriteCommand::SpriteComposeExport { .. } => "sprite-compose-export",
            AtlasSpriteCommand::SpriteRegenerate { .. } => "sprite-regenerate",
            AtlasSpriteCommand::AtlasRepack { .. } => "atlas-repack",
        }
    }
}

/// Atlas packing and sprite sheet commands (TASK-220).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
pub(super) fn run_atlas_sprite_command(command: AtlasSpriteCommand) -> Result<Outcome, CliError> {
    match command {
        AtlasSpriteCommand::AtlasPack {
            input_dir,
            output_dir,
            algorithm,
            rotation,
            max_width,
            max_height,
            padding,
            extrude,
            power_of_two,
            no_trim,
        } => {
            let algorithm = crate::atlas_cli::parse_pack_algorithm(algorithm.as_deref(), true)
                .map_err(invalid_input)?;
            let rotation = crate::atlas_cli::parse_rotation_policy(rotation.as_deref())
                .map_err(invalid_input)?;
            let options = crate::atlas_cli::pack_options(
                algorithm,
                rotation,
                power_of_two,
                max_width,
                max_height,
                padding,
                extrude,
            );
            let outcome =
                crate::atlas_cli::pack_directory(&input_dir, &output_dir, &options, !no_trim)
                    .map_err(|e| invalid_input(e.to_string()))?;
            let plan = &outcome.plan;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "atlas-pack",
                "plan_path": outcome.plan_path.display().to_string(),
                "fingerprint": plan.fingerprint,
                "frames": plan.frames.len(),
                "occupancy": plan.occupancy(),
                "sheets": plan.sheets.iter().map(|s| json!({
                    "index": s.index,
                    "width": s.width,
                    "height": s.height,
                    "file": outcome.sheet_paths.get(s.index as usize)
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                })).collect::<Vec<_>>(),
            })))
        }
        AtlasSpriteCommand::AtlasPackSet {
            set_dir,
            maps,
            output_dir,
            name,
            algorithm,
            rotation,
            max_width,
            max_height,
            padding,
            extrude,
            power_of_two,
            no_trim,
            variants,
            max_px_per_sheet,
            max_bytes_per_set,
        } => {
            use editor_model::texture_set::TextureSetLimits;
            let algorithm = crate::atlas_cli::parse_pack_algorithm(algorithm.as_deref(), true)
                .map_err(invalid_input)?;
            let rotation = crate::atlas_cli::parse_rotation_policy(rotation.as_deref())
                .map_err(invalid_input)?;
            let map_dirs = crate::atlas_cli::resolve_map_dirs(&maps, set_dir.as_deref())
                .map_err(invalid_input)?;
            let variant_specs =
                crate::atlas_cli::parse_variant_specs(&variants).map_err(invalid_input)?;
            let options = crate::atlas_cli::pack_options(
                algorithm,
                rotation,
                power_of_two,
                max_width,
                max_height,
                padding,
                extrude,
            );
            let limits = TextureSetLimits {
                max_px_per_sheet,
                max_bytes_per_set,
            };
            let set_name = crate::atlas_cli::texture_set_name(name, set_dir.as_deref());
            let outcome = crate::atlas_cli::pack_texture_set_directory(
                &map_dirs,
                &output_dir,
                &set_name,
                &options,
                &limits,
                &variant_specs,
                !no_trim,
            )
            .map_err(|e| invalid_input(e.to_string()))?;
            let sheet_files = crate::atlas_cli::sheet_files_map(&outcome.sheet_paths);
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "atlas-pack-set",
                "plan_path": outcome.plan_path.display().to_string(),
                "kind": outcome.plan.slug(),
                "frames": outcome.plan.frame_count(),
                "maps": map_dirs.iter().map(|(k, _)| k.slug()).collect::<Vec<_>>(),
                "variants": variant_specs.iter().map(|v| json!({
                    "name": v.name,
                    "scale": v.scale,
                })).collect::<Vec<_>>(),
                "sheets": outcome.plan.sheets().iter().map(|s| json!({
                    "index": s.index,
                    "width": s.width,
                    "height": s.height,
                })).collect::<Vec<_>>(),
                "sheet_files": sheet_files,
            })))
        }
        AtlasSpriteCommand::AtlasSplit {
            input_file,
            output_dir,
            cols,
            rows,
            tile_width,
            tile_height,
            base,
        } => {
            let spec = crate::atlas_cli::split_spec_from_args(cols, rows, tile_width, tile_height)
                .map_err(invalid_input)?;
            let outcomes = crate::atlas_cli::split_image_file(
                &input_file,
                &output_dir,
                &spec,
                base.as_deref(),
            )
            .map_err(|e| invalid_input(e.to_string()))?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "atlas-split",
                "cells": outcomes.iter().map(|o| json!({
                    "id": o.cell.id.to_string(),
                    "row": o.cell.row,
                    "col": o.cell.col,
                    "path": o.path.display().to_string(),
                })).collect::<Vec<_>>(),
                "count": outcomes.len(),
            })))
        }
        AtlasSpriteCommand::IlluminatorPackSet {
            color_dir,
            emissive_dir,
            output_dir,
            name,
            algorithm,
            rotation,
            max_width,
            max_height,
            padding,
            extrude,
            power_of_two,
            no_trim,
            normal_strength,
            gradient,
            convention,
            height_source,
            tile,
            variants,
            max_px_per_sheet,
            max_bytes_per_set,
        } => {
            use editor_model::sprite_illuminator::NormalParams;
            use editor_model::texture_set::{MapKind, TextureSetLimits};
            let algorithm = crate::atlas_cli::parse_pack_algorithm(algorithm.as_deref(), false)
                .map_err(invalid_input)?;
            let rotation = crate::atlas_cli::parse_rotation_policy(rotation.as_deref())
                .map_err(invalid_input)?;
            let method = crate::atlas_cli::parse_gradient_method(gradient.as_deref())
                .map_err(invalid_input)?;
            let conv = crate::atlas_cli::parse_normal_convention(convention.as_deref())
                .map_err(invalid_input)?;
            let source = crate::atlas_cli::parse_height_source(height_source.as_deref())
                .map_err(invalid_input)?;
            let variant_specs =
                crate::atlas_cli::parse_variant_specs(&variants).map_err(invalid_input)?;
            let options = crate::atlas_cli::pack_options(
                algorithm,
                rotation,
                power_of_two,
                max_width,
                max_height,
                padding,
                extrude,
            );
            let limits = TextureSetLimits {
                max_px_per_sheet,
                max_bytes_per_set,
            };
            let batch = crate::atlas_cli::IlluminatorBatchOptions {
                normal: NormalParams {
                    strength: normal_strength.unwrap_or(2.0),
                    method,
                    convention: conv,
                },
                height_source: source,
                tile,
            };
            let outcome = crate::atlas_cli::pack_illuminated_set_directory(
                &color_dir,
                emissive_dir.as_deref(),
                &output_dir,
                &name.unwrap_or_else(|| "illuminated-set".to_string()),
                &options,
                &limits,
                &variant_specs,
                !no_trim,
                &batch,
            )
            .map_err(|e| invalid_input(e.to_string()))?;
            let sheet_files = crate::atlas_cli::sheet_files_map(&outcome.sheet_paths);
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "illuminator-pack-set",
                "plan_path": outcome.plan_path.display().to_string(),
                "frames": outcome.plan.plan.frames.len(),
                "maps": [MapKind::Color.slug(), MapKind::Normal.slug(), MapKind::Emissive.slug()],
                "map_spaces": {
                    "color": "srgb",
                    "normal": "linear-data",
                    "emissive": "linear-data",
                },
                "sheets": outcome.plan.plan.sheets.iter().map(|s| json!({
                    "index": s.index,
                    "width": s.width,
                    "height": s.height,
                })).collect::<Vec<_>>(),
                "sheet_files": sheet_files,
            })))
        }
        AtlasSpriteCommand::SpriteExport {
            from,
            png_out,
            sidecar_out,
        } => {
            let doc = crate::sprite_cli::load_sprite_sidecar(&from)
                .map_err(|e| invalid_input(e.to_string()))?;
            let sidecar_path =
                sidecar_out.unwrap_or_else(|| crate::sprite_cli::default_sidecar_path(&png_out));
            let outcome = crate::sprite_cli::export_sprite(&doc, &png_out, &sidecar_path)
                .map_err(|e| invalid_input(e.to_string()))?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "sprite-export",
                "png_path": outcome.png_path.display().to_string(),
                "sidecar_path": outcome.sidecar_path.display().to_string(),
                "sheet_width": outcome.sheet_width,
                "sheet_height": outcome.sheet_height,
                "cols": outcome.cols,
                "rows": outcome.rows,
                "frames": doc.frames.len(),
            })))
        }
        AtlasSpriteCommand::SpriteImport {
            png,
            sidecar,
            cols,
            rows,
            fps,
            out,
        } => {
            let doc = match (&sidecar, cols, rows) {
                (Some(sidecar_path), _, _) => {
                    crate::sprite_cli::import_sprite_pair(&png, sidecar_path)
                        .map_err(|e| invalid_input(e.to_string()))?
                }
                (None, Some(cols), Some(rows)) => crate::sprite_cli::import_sprite_sheet_file(
                    &png,
                    cols,
                    rows,
                    fps.unwrap_or(editor_model::sprite::DEFAULT_SPRITE_FPS),
                )
                .map_err(|e| invalid_input(e.to_string()))?,
                (None, _, _) => {
                    return Err(invalid_input(
                        "either --sidecar (pair import) or --cols/--rows (sheet import) is required"
                            .to_string(),
                    ));
                }
            };
            crate::sprite_cli::save_sprite_sidecar(&doc, &out)
                .map_err(|e| invalid_input(e.to_string()))?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "sprite-import",
                "out_path": out.display().to_string(),
                "width": doc.width,
                "height": doc.height,
                "frames": doc.frames.len(),
            })))
        }
        AtlasSpriteCommand::SpriteBatch {
            sprite,
            op,
            frames,
            tag,
            all,
        } => {
            use editor_model::sprite::batch_transform_op;
            let transform = crate::sprite_cli::parse_batch_transform(&op).map_err(invalid_input)?;
            crate::sprite_cli::validate_batch_selector(frames.is_some(), tag.is_some(), all)
                .map_err(invalid_input)?;
            let mut doc = crate::sprite_cli::load_sprite_sidecar(&sprite)
                .map_err(|e| invalid_input(e.to_string()))?;
            let indices = crate::sprite_cli::resolve_batch_indices(
                &doc,
                frames.as_deref(),
                tag.as_deref(),
                all,
            )
            .map_err(invalid_input)?;
            let batch = batch_transform_op(&indices, transform);
            crate::sprite_cli::apply_batch_op(&mut doc, &batch)
                .map_err(|e| invalid_input(e.to_string()))?;
            crate::sprite_cli::save_sprite_sidecar(&doc, &sprite)
                .map_err(|e| invalid_input(e.to_string()))?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "sprite-batch",
                "op": op,
                "frames": indices.len(),
                "sprite_path": sprite.display().to_string(),
            })))
        }
        AtlasSpriteCommand::SpriteToAtlas {
            project_dir,
            sprite,
            frame,
            expected_revision,
            output_dir,
        } => {
            let outcome = crate::atlas_cli::export_sprite_frame_to_atlas(
                &project_dir,
                &sprite,
                frame,
                expected_revision.as_deref(),
                &output_dir,
            )
            .map_err(sprite_to_atlas_error)?;
            let source_id = outcome.source.id.as_str().to_string();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "sprite-to-atlas",
                "source_id": source_id,
                "reference": outcome.reference,
                "frame": outcome.frame,
                "revision": outcome.revision,
                "width": outcome.width,
                "height": outcome.height,
                "content_hash": outcome.content_hash,
                "status": outcome.status,
                "crop_path": outcome.crop_path.display().to_string(),
                "manifest_path": outcome.manifest_path.display().to_string(),
                "sources": outcome.source_count,
            })))
        }
        AtlasSpriteCommand::SpriteComposeExport {
            project_dir,
            sprite,
            op,
            frames,
            tag,
            all,
            export_frame,
            expected_revision,
            png_out,
        } => {
            let transform = crate::sprite_cli::parse_batch_transform(&op).map_err(invalid_input)?;
            let request = crate::sprite_cli::SpriteComposeExportRequest {
                project_dir: &project_dir,
                sprite: &sprite,
                transform,
                frames: frames.as_deref(),
                tag: tag.as_deref(),
                all,
                export_frame,
                expected_revision: expected_revision.as_deref(),
                png_out: &png_out,
            };
            let outcome = crate::sprite_cli::compose_export_sprite_frame(&request)
                .map_err(sprite_compose_export_error)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "sprite-compose-export",
                "reference": outcome.reference,
                "revision_before": outcome.revision_before,
                "revision_after": outcome.revision_after,
                "frames_transformed": outcome.frames_transformed,
                "export_frame": outcome.export_frame,
                "width": outcome.width,
                "height": outcome.height,
                "durations_ms": outcome.durations_ms,
                "pixels_hash": outcome.pixels_hash,
                "sidecar_path": outcome.sidecar_path.display().to_string(),
                "png_path": outcome.png_path.display().to_string(),
            })))
        }
        AtlasSpriteCommand::SpriteRegenerate {
            project_dir,
            sprite,
            ops_file,
            export_frame,
            expected_revision,
            png_out,
        } => {
            let ops_text = std::fs::read_to_string(&ops_file).map_err(|e| {
                invalid_input(format!("cannot read ops file {}: {e}", ops_file.display()))
            })?;
            let ops: Vec<editor_model::sprite::SpriteOp> = serde_json::from_str(&ops_text)
                .map_err(|e| {
                    invalid_input(format!("invalid ops file {}: {e}", ops_file.display()))
                })?;
            let request = crate::sprite_cli::SpriteRegenerateRequest {
                project_dir: &project_dir,
                sprite: &sprite,
                ops: &ops,
                export_frame,
                expected_revision: expected_revision.as_deref(),
                png_out: &png_out,
            };
            let outcome = crate::sprite_cli::regenerate_sprite_frame(&request)
                .map_err(sprite_compose_export_error)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "sprite-regenerate",
                "reference": outcome.reference,
                "revision_before": outcome.revision_before,
                "revision_after": outcome.revision_after,
                "ops_applied": outcome.ops_applied,
                "export_frame": outcome.export_frame,
                "width": outcome.width,
                "height": outcome.height,
                "durations_ms": outcome.durations_ms,
                "layers_per_frame": outcome.layers_per_frame,
                "derived_only": outcome.derived_only,
                "pixels_hash": outcome.pixels_hash,
                "sidecar_path": outcome.sidecar_path.display().to_string(),
                "png_path": outcome.png_path.display().to_string(),
            })))
        }
        AtlasSpriteCommand::AtlasRepack {
            project_dir,
            scene,
            request_file,
            apply,
            expected_clip_revision,
        } => run_atlas_repack(
            &project_dir,
            &scene,
            &request_file,
            apply,
            expected_clip_revision.as_deref(),
        ),
    }
}

/// `atlas-repack` body (TASK-821): preview is pure (the scene
/// file is read, never written); apply confirms against the
/// preview's clip token and only then rewrites the scene file
/// (temp sibling + rename, content verified before publishing).
/// Every rejection leaves the scene file byte-identical.
#[allow(clippy::result_large_err)] // shared CliError: same dispatch signature as every scene_cli command
fn run_atlas_repack(
    project_dir: &std::path::Path,
    scene: &std::path::Path,
    request_file: &std::path::Path,
    apply: bool,
    expected_clip_revision: Option<&str>,
) -> Result<Outcome, CliError> {
    use crate::atlas_repack::{
        RepackPreview, atlas_state_revision, clips_revision, confirm_atlas_repack,
        preview_atlas_repack,
    };
    use crate::scene_service::SemanticError;
    use editor_model::document::SceneDocument;

    let project = project_dir.canonicalize().map_err(|e| {
        invalid_input(format!(
            "project dir {} is not accessible: {e}",
            project_dir.display()
        ))
    })?;
    let scene_path = scene.canonicalize().map_err(|e| {
        invalid_input(format!(
            "scene file {} is not accessible: {e}",
            scene.display()
        ))
    })?;
    if !scene_path.starts_with(&project) {
        return Err(invalid_input(format!(
            "scene file {} must stay inside project dir {}",
            scene.display(),
            project_dir.display()
        )));
    }
    let scene_text = std::fs::read_to_string(&scene_path)
        .map_err(|e| invalid_input(format!("cannot read scene file {}: {e}", scene.display())))?;
    let mut doc: SceneDocument = serde_json::from_str(&scene_text).map_err(|e| {
        invalid_input(format!(
            "scene file {} is not a scene document: {e}",
            scene.display()
        ))
    })?;
    let request_text = std::fs::read_to_string(request_file).map_err(|e| {
        invalid_input(format!(
            "cannot read repack request file {}: {e}",
            request_file.display()
        ))
    })?;
    let request: crate::atlas_repack::RepackRequest =
        serde_json::from_str(&request_text).map_err(|e| {
            invalid_input(format!(
                "repack request file {} is invalid: {e}",
                request_file.display()
            ))
        })?;
    let preview = preview_atlas_repack(&doc, request).map_err(atlas_repack_error)?;
    let mut envelope = |mode: &str, preview: &RepackPreview| {
        json!({
            "ok": true,
            "command": "atlas-repack",
            "mode": mode,
            "scene_path": scene_path.display().to_string(),
            "clip_revision": preview.clip_revision,
            "base_fingerprint": preview.base_fingerprint,
            "old_fingerprint": preview.old_fingerprint,
            "new_fingerprint": preview.new_fingerprint,
            "old_stored_plan": preview.old_stored_plan,
            "old_occupancy": preview.old_occupancy,
            "new_occupancy": preview.new_occupancy,
            "padding": preview.padding,
            "pieces": serde_json::to_value(&preview.pieces).unwrap_or_default(),
            "affected_clips": serde_json::to_value(&preview.affected_clips).unwrap_or_default(),
            "unmapped_frames": serde_json::to_value(&preview.unmapped_frames).unwrap_or_default(),
            "uses": serde_json::to_value(&preview.uses).unwrap_or_default(),
            "correspondences": preview.correspondences,
            "old_sheets": serde_json::to_value(&preview.old_sheets).unwrap_or_default(),
            "new_sheets": serde_json::to_value(&preview.new_sheets).unwrap_or_default(),
            "plan": serde_json::to_value(&preview.plan).unwrap_or_default(),
            "hashes_before": {
                "atlas": atlas_state_revision(&preview.base_state),
                "clips": clips_revision(&preview.base_clips),
            },
        })
    };
    if !apply {
        return Ok(Outcome::Json(envelope("preview", &preview)));
    }
    let Some(token) = expected_clip_revision else {
        return Err(invalid_input(
            "--expected-clip-revision is required to apply; run the preview first and confirm with its clip_revision token"
                .to_string(),
        ));
    };
    if token != preview.clip_revision {
        return Err(CliError::Semantic(SemanticError::RevisionConflict {
            path: format!("{}#animation_clips", scene.display()),
            expected: token.to_string(),
            actual: Some(preview.clip_revision.clone()),
        }));
    }
    let outcome = confirm_atlas_repack(&mut doc, preview).map_err(atlas_repack_error)?;
    // Serialize, re-parse and hash-verify BEFORE publishing: the
    // bytes that reach the scene file are proven to carry exactly
    // the confirmed atlas state and clip references.
    let bytes = serde_json::to_string_pretty(&doc)
        .map_err(|e| invalid_input(format!("scene does not serialize: {e}")))?;
    let reparsed: SceneDocument = serde_json::from_str(&bytes)
        .map_err(|e| invalid_input(format!("serialized scene does not re-read: {e}")))?;
    let hashes_after = json!({
        "atlas": atlas_state_revision(&outcome.transaction.after.atlas_studio),
        "clips": clips_revision(&outcome.transaction.after.clips),
    });
    if atlas_state_revision(&reparsed.atlas_studio())
        != hashes_after["atlas"].as_str().unwrap_or_default()
        || clips_revision(&reparsed.animation_clips())
            != hashes_after["clips"].as_str().unwrap_or_default()
    {
        return Err(invalid_input(
            "post-write verification failed: re-read scene hashes differ from the confirmed repack; scene file untouched"
                .to_string(),
        ));
    }
    let tmp_path = scene_path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&tmp_path, &bytes)
        .map_err(|e| invalid_input(format!("cannot write {}: {e}", tmp_path.display())))?;
    std::fs::rename(&tmp_path, &scene_path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_path);
        invalid_input(format!("cannot publish {}: {e}", scene.display()))
    })?;
    let mut out = envelope("apply", &outcome.preview);
    out["hashes_after"] = hashes_after;
    out["transaction"] = serde_json::to_value(&outcome.transaction).unwrap_or_default();
    Ok(Outcome::Json(out))
}

/// Map guarded-repack rejections (TASK-821) onto the shared CLI
/// vocabulary: clip/atlas CAS conflicts -> `revision_conflict`
/// (exit 4), missing atlas state -> `not_found` (exit 3),
/// everything else -> `invalid_input` (exit 5). Nothing was
/// written on any rejection.
fn atlas_repack_error(error: crate::atlas_repack::RepackError) -> CliError {
    use crate::atlas_repack::RepackError as R;
    use crate::scene_service::SemanticError;
    match error {
        R::ClipConflict {
            expected,
            actual,
            divergent_clips,
        } => CliError::Semantic(SemanticError::RevisionConflict {
            path: format!("animation_clips divergent: {divergent_clips:?}"),
            expected,
            actual: Some(actual),
        }),
        R::AtlasChanged {
            expected, actual, ..
        } => CliError::Semantic(SemanticError::RevisionConflict {
            path: "atlas_studio".to_string(),
            expected,
            actual: Some(actual),
        }),
        R::NoAtlasStudio => CliError::Semantic(SemanticError::NotFound(
            "scene has no atlas_studio state to repack".to_string(),
        )),
        other => invalid_input(other.to_string()),
    }
}

/// Map compose-export rejections (TASK-798) onto the same shared
/// CLI vocabulary as sprite-to-atlas: stale expected revision ->
/// `revision_conflict` (exit 4), removed origin -> `not_found`
/// (exit 3), everything else -> `invalid_input` (exit 5). Nothing
/// was written on any rejection.
fn sprite_compose_export_error(error: crate::sprite_cli::SpriteComposeExportError) -> CliError {
    use crate::scene_service::SemanticError;
    use crate::sprite_cli::SpriteComposeExportError as E;
    match error {
        E::RevisionConflict {
            reference,
            expected,
            actual,
        } => CliError::Semantic(SemanticError::RevisionConflict {
            path: reference,
            expected,
            actual: Some(actual),
        }),
        E::OriginMissing { path, message } => CliError::Semantic(SemanticError::NotFound(format!(
            "{}: {message}",
            path.display()
        ))),
        other => invalid_input(other.to_string()),
    }
}

/// Map native sprite-to-atlas rejections onto the shared CLI error
/// vocabulary: stale expected revision -> `revision_conflict` (exit
/// 4), removed origin sidecar -> `not_found` (exit 3), everything
/// else -> `invalid_input` (exit 5). Nothing was written on any error.
fn sprite_to_atlas_error(error: crate::atlas_cli::AtlasCliError) -> CliError {
    use crate::atlas_cli::AtlasCliError as A;
    use crate::scene_service::SemanticError;
    use editor_model::atlas::AtlasError;
    match error {
        A::Pack(AtlasError::RevisionConflict {
            reference,
            expected,
            actual,
        }) => CliError::Semantic(SemanticError::RevisionConflict {
            path: reference,
            expected,
            actual: Some(actual),
        }),
        A::OriginMissing { path, message } => CliError::Semantic(SemanticError::NotFound(format!(
            "{}: {message}",
            path.display()
        ))),
        other => invalid_input(other.to_string()),
    }
}
