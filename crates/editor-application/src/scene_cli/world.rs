//! Procedural world generation commands (TASK-804).
//!
//! One batch verb over the pure World Studio generator
//! (`editor_model::world_studio::generate`, TASK-225): given a
//! declared seed and parameters (plus an optional declared region),
//! the verb generates the world, optionally writes its canonical
//! JSON artifact (`GeneratedWorld::to_canonical_json`, the same
//! bytes the `world.generate` recipe publishes) to `--out`, and
//! reports the canonical world hash and the region's derived
//! IntGrid/Wang cells. Generation and every validation complete
//! before any write, and the artifact lands via a sibling temp
//! file + rename, so an invalid request never leaves a partial
//! write behind. The same dispatch backs the CLI binary, the SDK
//! persistent server, the MCP generic op and the Code Mode
//! data-plan lane (inventory id `world.generate`, effect
//! `external-write`); there is no WebMcp surface because `--out`
//! is a host file, so in a browser session the case is delivered
//! to the host instead of gaining filesystem access there.

use clap::Subcommand;
use editor_model::tileset::TileCoord;
use editor_model::world_studio::{WORLD_GENERATOR_VERSION, WorldGenParams, WorldRegion, generate};
use serde_json::json;
use std::path::{Path, PathBuf};

use super::{CliError, Outcome, invalid_input};

#[derive(Debug, Subcommand)]
pub(super) enum WorldCommand {
    /// Generate one procedural world from a declared seed and
    /// parameters (TASK-804): the deterministic World Studio
    /// generator (TASK-225) over `--seed`/`--width`/`--height`
    /// plus the declared overrides. With `--region-*` (all four
    /// together) the envelope carries that region's derived
    /// cells (IntGrid biome value + Wang tile index, row-major);
    /// with `--out` the canonical world JSON is written there
    /// after generation succeeds. The envelope reports the
    /// canonical `world_hash` either way.
    WorldGenerate {
        /// Mandatory generation seed.
        #[arg(long)]
        seed: u64,
        /// World width in cells (4..=512).
        #[arg(long)]
        width: u32,
        /// World height in cells (4..=512; area <= 262144).
        #[arg(long)]
        height: u32,
        /// Sea line as an elevation fraction, 0..=1 (default 0.66).
        #[arg(long)]
        sea_level_frac: Option<f32>,
        /// Cave fill probability inside solid ground, 0..=0.9 (default 0.45).
        #[arg(long)]
        cave_fill_prob: Option<f32>,
        /// Cellular-automaton cave steps, 0..=16 (default 4).
        #[arg(long)]
        cave_steps: Option<u32>,
        /// Maximum Poisson-scattered props, 0..=4096 (default 24).
        #[arg(long)]
        max_props: Option<u32>,
        /// Minimum prop distance in cells, 1..=64 (default 2.5).
        #[arg(long)]
        prop_min_dist: Option<f32>,
        /// Tileset id stamped on the derived tile layer (default `world_tileset`).
        #[arg(long)]
        tileset_id: Option<String>,
        /// Tile width in pixels, 1..=256 (default 16).
        #[arg(long)]
        tile_width_px: Option<u32>,
        /// Tile height in pixels, 1..=256 (default 16).
        #[arg(long)]
        tile_height_px: Option<u32>,
        /// Region left column (requires all four --region-* flags).
        #[arg(long)]
        region_x: Option<i32>,
        /// Region top row (requires all four --region-* flags).
        #[arg(long)]
        region_y: Option<i32>,
        /// Region width in cells (requires all four --region-* flags).
        #[arg(long)]
        region_width: Option<u32>,
        /// Region height in cells (requires all four --region-* flags).
        #[arg(long)]
        region_height: Option<u32>,
        /// Write the canonical world JSON artifact to this path.
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

impl WorldCommand {
    pub(super) fn name(&self) -> &'static str {
        match self {
            WorldCommand::WorldGenerate { .. } => "world-generate",
        }
    }
}

/// Write `text` to `out` via a sibling temp file + rename, so a
/// failed write never leaves a torn artifact behind.
#[allow(clippy::result_large_err)] // shared CliError: same dispatch signature as every scene_cli command
fn write_artifact(out: &Path, text: &str) -> Result<(), CliError> {
    let mut tmp_os = out.as_os_str().to_owned();
    tmp_os.push(format!(".tmp{}", std::process::id()));
    let tmp = PathBuf::from(tmp_os);
    std::fs::write(&tmp, text).map_err(|e| invalid_input(format!("--out write failed: {e}")))?;
    std::fs::rename(&tmp, out).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        invalid_input(format!("--out write failed: {e}"))
    })
}

#[allow(clippy::result_large_err)] // shared CliError: same dispatch signature as every scene_cli command
pub(super) fn run_world_command(command: WorldCommand) -> Result<Outcome, CliError> {
    match command {
        WorldCommand::WorldGenerate {
            seed,
            width,
            height,
            sea_level_frac,
            cave_fill_prob,
            cave_steps,
            max_props,
            prop_min_dist,
            tileset_id,
            tile_width_px,
            tile_height_px,
            region_x,
            region_y,
            region_width,
            region_height,
            out,
        } => {
            let mut params = WorldGenParams::new(seed, width, height);
            if let Some(v) = sea_level_frac {
                params.sea_level_frac = v;
            }
            if let Some(v) = cave_fill_prob {
                params.cave_fill_prob = v;
            }
            if let Some(v) = cave_steps {
                params.cave_steps = v;
            }
            if let Some(v) = max_props {
                params.max_props = v;
            }
            if let Some(v) = prop_min_dist {
                params.prop_min_dist = v;
            }
            if let Some(v) = tileset_id {
                params.tileset_id = v;
            }
            if let Some(v) = tile_width_px {
                params.tile_width_px = v;
            }
            if let Some(v) = tile_height_px {
                params.tile_height_px = v;
            }

            // Region selection is all-or-none and must lie inside
            // the declared grid; both checks run before any write.
            let region = if region_x.is_none()
                && region_y.is_none()
                && region_width.is_none()
                && region_height.is_none()
            {
                None
            } else if let (Some(x), Some(y), Some(w), Some(h)) =
                (region_x, region_y, region_width, region_height)
            {
                if w == 0 || h == 0 {
                    return Err(invalid_input(
                        "region must cover at least one cell".to_string(),
                    ));
                }
                if x < 0
                    || y < 0
                    || x as i64 + w as i64 > width as i64
                    || y as i64 + h as i64 > height as i64
                {
                    return Err(invalid_input(format!(
                        "region ({x}, {y}) {w}x{h} outside the {width}x{height} grid"
                    )));
                }
                Some(WorldRegion {
                    x,
                    y,
                    width: w,
                    height: h,
                })
            } else {
                return Err(invalid_input(
                    "--region-x, --region-y, --region-width and --region-height \
                     must be declared together"
                        .to_string(),
                ));
            };

            // Generation validates every declared parameter (seed
            // presence included) before producing a world; nothing
            // has been written yet, so rejections are write-free.
            let world = generate(&params).map_err(|e| invalid_input(e.to_string()))?;

            let region_cells = region.map(|region| {
                region
                    .cells()
                    .into_iter()
                    .map(|(x, y)| {
                        let tile = world.tile_layer.get_tile(&TileCoord::new(x, y));
                        json!({
                            "x": x,
                            "y": y,
                            "value": world.value_at(x, y),
                            "tile_local_index": tile.map(|t| t.local_index),
                            "tileset_id": tile.map(|t| t.tileset_id.clone()),
                        })
                    })
                    .collect::<Vec<_>>()
            });

            let out_path = if let Some(path) = out {
                write_artifact(&path, &world.to_canonical_json())?;
                Some(path.display().to_string())
            } else {
                None
            };

            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "world-generate",
                "seed": seed,
                "width": width,
                "height": height,
                "generator_version": WORLD_GENERATOR_VERSION,
                "world_hash": world.world_hash(),
                "tileset_id": world.manifest.tileset_id.clone(),
                "cell_count": world.int_grid.values.len(),
                "tile_count": world.tile_layer.grid.len(),
                "object_count": world.objects.len(),
                "portal_count": world.portals.len(),
                "region": region.map(|r| json!({
                    "x": r.x, "y": r.y, "width": r.width, "height": r.height,
                })),
                "region_cells": region_cells,
                "out_path": out_path,
            })))
        }
    }
}
