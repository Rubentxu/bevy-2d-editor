//! AutoLayer — auto-tiling generation engine for tile-based level design.

use crate::ids::LayerId;
use crate::tile_layer::TileLayer;
use crate::tileset::{TileCoord, TileGrid, TileRef, TilesetId};
use rand::Rng;
use rand::SeedableRng;
use rand::rngs::StdRng;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use thiserror::Error;

/// One cell in a 3x3 auto-tiling pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PatternCell {
    /// This cell must contain a tile.
    Filled,
    /// This cell must be empty.
    Empty,
    /// This cell can be either filled or empty.
    Any,
}

/// A 3×3 neighborhood pattern for auto-tiling.
pub type Pattern3x3 = [[PatternCell; 3]; 3];

/// One auto-tiling rule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutoRule {
    /// The 3×3 pattern to match.
    pub pattern: Pattern3x3,
    /// Tiles to emit when the pattern matches.
    pub output: Vec<TileRef>,
    /// Optional probability (0.0–1.0) of firing. Defaults to 1.0 (always).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chance: Option<f32>,
}

/// Opaque stable identifier for an AutoLayer inside a LevelSceneAsset.
pub type AutoLayerId = LayerId;

/// An AutoLayer generates tiles automatically by pattern-matching against a source TileLayer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutoLayer {
    /// Unique identifier for this auto-layer.
    pub id: AutoLayerId,
    /// Human-readable name.
    pub name: String,
    /// Z-ordering index.
    pub order: i32,
    /// ID of the source tile layer to pattern-match against.
    pub source_layer_id: LayerId,
    /// Tileset providing the output tile graphics.
    pub tileset_id: TilesetId,
    /// Auto-tiling rules evaluated in order.
    pub rules: Vec<AutoRule>,
    /// Cached output tile grid, regenerated when the source layer changes.
    #[serde(default)]
    pub cached: TileGrid,
    /// Source layer generation at which `cached` was last computed.
    #[serde(default)]
    pub source_generation: u64,
}

/// Check whether an AutoLayer's cached grid is stale.
pub fn is_auto_layer_stale(auto_layer: &AutoLayer, source: &TileLayer) -> bool {
    auto_layer.source_generation != source.generation
}

/// Regenerate the `cached` tile grid from the source TileLayer.
pub fn regenerate(layer: &mut AutoLayer, source: &TileLayer, rng: &mut impl Rng) {
    let (new_cached, _winners) = compute_result(&layer.rules, source, rng);
    layer.cached = new_cached;
    layer.source_generation = source.generation;
}

/// Deterministic RNG seed shared by [`preview`], [`apply_preview`] and the
/// `AssetCommand::RegenerateAutoLayer` apply path (TASK-769, AC2).
///
/// Chance-bearing rules draw from this stream in sorted cell order (see
/// [`compute_result`]), so a preview computed here, a direct Rust
/// regeneration and the GUI (which reaches the same Rust core through the
/// WASM preview export) produce identical cells for identical input and
/// rules. Repeating any of them rebuilds the grid from scratch — nothing
/// accumulates.
pub const PREVIEW_RNG_SEED: u64 = 42;

/// One cell whose previewed result differs from the current cached grid
/// (TASK-769, AC1): added, changed or removed by regeneration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewAffectedCell {
    /// Cell coordinate.
    pub coord: TileCoord,
    /// Tile currently in `AutoLayer.cached` (`None` = absent today).
    pub before: Option<TileRef>,
    /// Tile regeneration would write (`None` = the cell would be removed).
    pub after: Option<TileRef>,
    /// Index of the first firing rule that produced `after`, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_index: Option<usize>,
}

/// Read-only preview of regenerating an [`AutoLayer`] (TASK-769).
///
/// Computing a preview never mutates the layer or the source: `result` is
/// exactly the grid [`regenerate`] would write, `affected` is the sorted
/// diff against the current cache, and `source_generation` is the revision
/// token [`apply_preview`] checks before writing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutoLayerPreview {
    /// Source layer generation the preview was computed against.
    pub source_generation: u64,
    /// Full would-be cached grid.
    pub result: TileGrid,
    /// Cells where `result` differs from the current cache, sorted by (y, x).
    pub affected: Vec<PreviewAffectedCell>,
}

/// Why a preview cannot be applied (TASK-769, AC3).
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum AutoLayerPreviewError {
    /// The source layer changed after the preview was computed.
    #[error(
        "preview conflict: source generation changed (expected {expected}, found {actual}); re-preview before applying"
    )]
    RevisionConflict {
        /// Generation the preview was computed against.
        expected: u64,
        /// Generation found at apply time.
        actual: u64,
    },
    /// The rules changed after the preview was computed, so recomputation
    /// no longer matches the previewed result.
    #[error("stale preview: rules changed since this preview was computed; re-preview before applying")]
    StalePreview,
}

/// Compute the would-be cached grid plus the winning rule per emitted cell.
///
/// Source cells are visited in sorted (y, x) order — never `HashMap`
/// iteration order — so chance draws and therefore results are identical
/// on every run for the same RNG stream (TASK-769, AC2). Only filled
/// source cells are evaluated as centres (the established engine
/// semantics); out-of-bounds neighbours read as empty, which is the
/// declared border behaviour. The source layer is only read.
fn compute_result(
    rules: &[AutoRule],
    source: &TileLayer,
    rng: &mut impl Rng,
) -> (TileGrid, HashMap<TileCoord, usize>) {
    let mut new_cached: TileGrid = TileGrid::default();
    let mut winners: HashMap<TileCoord, usize> = HashMap::new();

    let mut source_cells: Vec<TileCoord> = source.grid.keys().cloned().collect();
    source_cells.sort_by_key(|c| (c.y, c.x));

    for coord in source_cells {
        let neighborhood = build_neighborhood(source, &coord);

        for (rule_index, rule) in rules.iter().enumerate() {
            if matches_pattern(&neighborhood, &rule.pattern) {
                let fire = match rule.chance {
                    Some(p) => rng.random_range(0.0..1.0) < p,
                    None => true,
                };

                if fire {
                    for tile_ref in &rule.output {
                        new_cached.insert(coord.clone(), tile_ref.clone());
                    }
                    if !rule.output.is_empty() {
                        winners.insert(coord.clone(), rule_index);
                    }
                    break;
                }
            }
        }
    }

    (new_cached, winners)
}

fn preview_with_rng(
    layer: &AutoLayer,
    source: &TileLayer,
    rng: &mut impl Rng,
) -> AutoLayerPreview {
    let (result, winners) = compute_result(&layer.rules, source, rng);

    let mut affected: Vec<PreviewAffectedCell> = Vec::new();
    let mut coords: Vec<TileCoord> = layer
        .cached
        .keys()
        .chain(result.keys())
        .cloned()
        .collect();
    coords.sort_by_key(|c| (c.y, c.x));
    coords.dedup();
    for coord in coords {
        let before = layer.cached.get(&coord).cloned();
        let after = result.get(&coord).cloned();
        if before != after {
            affected.push(PreviewAffectedCell {
                rule_index: winners.get(&coord).copied(),
                coord,
                before,
                after,
            });
        }
    }

    AutoLayerPreview {
        source_generation: source.generation,
        result,
        affected,
    }
}

/// Preview regenerating `layer` from `source` without mutating either
/// (TASK-769, AC1/AC2). Uses [`PREVIEW_RNG_SEED`], the same stream the
/// `AssetCommand::RegenerateAutoLayer` apply path uses, so the previewed
/// cells and the applied cells are identical.
pub fn preview(layer: &AutoLayer, source: &TileLayer) -> AutoLayerPreview {
    let mut rng = StdRng::seed_from_u64(PREVIEW_RNG_SEED);
    preview_with_rng(layer, source, &mut rng)
}

/// Apply a [`preview`] after checking it is still current (TASK-769, AC3).
///
/// Fails with [`AutoLayerPreviewError::RevisionConflict`] when the source
/// generation moved since the preview, and with
/// [`AutoLayerPreviewError::StalePreview`] when the rules moved (recomputed
/// result differs from the previewed one); on either failure the layer is
/// left untouched. On success the cached grid becomes the previewed result
/// and `source_generation` advances to the source generation — the same
/// values [`regenerate`] with a [`PREVIEW_RNG_SEED`] stream produces. The
/// source (manual) layer is never modified.
pub fn apply_preview(
    layer: &mut AutoLayer,
    source: &TileLayer,
    preview: &AutoLayerPreview,
) -> Result<(), AutoLayerPreviewError> {
    if source.generation != preview.source_generation {
        return Err(AutoLayerPreviewError::RevisionConflict {
            expected: preview.source_generation,
            actual: source.generation,
        });
    }
    let mut rng = StdRng::seed_from_u64(PREVIEW_RNG_SEED);
    let recomputed = preview_with_rng(layer, source, &mut rng);
    if recomputed.result != preview.result {
        return Err(AutoLayerPreviewError::StalePreview);
    }
    layer.cached = recomputed.result;
    layer.source_generation = source.generation;
    Ok(())
}

fn build_neighborhood(source: &TileLayer, center: &TileCoord) -> [[Option<TileRef>; 3]; 3] {
    let mut neighborhood: [[Option<TileRef>; 3]; 3] =
        [[None, None, None], [None, None, None], [None, None, None]];

    for dy in 0..3 {
        for dx in 0..3 {
            if dx == 1 && dy == 1 {
                neighborhood[dy][dx] = None;
                continue;
            }

            let offset_x = dx as i32 - 1;
            let offset_y = dy as i32 - 1;
            let neighbor_coord = TileCoord::new(center.x + offset_x, center.y + offset_y);
            neighborhood[dy][dx] = source.get_tile(&neighbor_coord).cloned();
        }
    }

    neighborhood
}

fn matches_pattern(neighborhood: &[[Option<TileRef>; 3]; 3], pattern: &Pattern3x3) -> bool {
    for dy in 0..3 {
        for dx in 0..3 {
            if dx == 1 && dy == 1 {
                continue;
            }

            let cell = &neighborhood[dy][dx];
            let pat = &pattern[dy][dx];

            match pat {
                PatternCell::Any => {}
                PatternCell::Filled => {
                    if cell.is_none() {
                        return false;
                    }
                }
                PatternCell::Empty => {
                    if cell.is_some() {
                        return false;
                    }
                }
            }
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tileset::TilesetId;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    #[test]
    fn test_auto_layer_serde_roundtrip_with_empty_cache() {
        let tileset_id = TilesetId::new("ts_grass".to_string());
        let source_layer_id = LayerId::new("lyr_source".to_string());

        let layer = AutoLayer {
            id: AutoLayerId::new("al_01".to_string()),
            name: "Auto Grass".to_string(),
            order: 1,
            source_layer_id,
            tileset_id: tileset_id.clone(),
            rules: vec![AutoRule {
                pattern: [
                    [PatternCell::Any; 3],
                    [PatternCell::Any, PatternCell::Any, PatternCell::Any],
                    [PatternCell::Any; 3],
                ],
                output: vec![
                    TileRef {
                        tileset_id: "ts_grass".to_string(),
                        local_index: 0,
                    },
                    TileRef {
                        tileset_id: "ts_grass".to_string(),
                        local_index: 1,
                    },
                ],
                chance: Some(1.0),
            }],
            cached: TileGrid::default(),
            source_generation: 3,
        };

        let json = serde_json::to_string(&layer).unwrap();
        let roundtrip: AutoLayer = serde_json::from_str(&json).unwrap();

        assert_eq!(roundtrip.id.as_str(), "al_01");
        assert_eq!(roundtrip.rules.len(), 1);
        assert!(roundtrip.cached.is_empty());
    }

    #[test]
    fn test_regenerate_first_match_wins() {
        let tileset_id = TilesetId::new("ts_test".to_string());
        let source_layer_id = LayerId::new("lyr_src".to_string());

        let mut source = TileLayer::new(
            crate::tile_layer::TileLayerId::new("src".to_string()),
            "Source".to_string(),
            tileset_id.clone(),
        );
        source.generation = 1;
        source.paint_tile(
            TileCoord::new(0, 0),
            TileRef {
                tileset_id: "ts_test".to_string(),
                local_index: 0,
            },
        );

        let mut layer = AutoLayer {
            id: AutoLayerId::new("al_test".to_string()),
            name: "Test".to_string(),
            order: 0,
            source_layer_id,
            tileset_id: tileset_id.clone(),
            rules: vec![
                AutoRule {
                    pattern: [
                        [PatternCell::Empty; 3],
                        [PatternCell::Empty, PatternCell::Any, PatternCell::Empty],
                        [PatternCell::Empty; 3],
                    ],
                    output: vec![TileRef {
                        tileset_id: "ts_test".to_string(),
                        local_index: 99,
                    }],
                    chance: None,
                },
                AutoRule {
                    pattern: [
                        [PatternCell::Any; 3],
                        [PatternCell::Any, PatternCell::Any, PatternCell::Any],
                        [PatternCell::Any; 3],
                    ],
                    output: vec![TileRef {
                        tileset_id: "ts_test".to_string(),
                        local_index: 100,
                    }],
                    chance: None,
                },
            ],
            cached: TileGrid::default(),
            source_generation: 0,
        };

        let mut rng = StdRng::seed_from_u64(42);
        regenerate(&mut layer, &source, &mut rng);

        let emitted = layer.cached.get(&TileCoord::new(0, 0));
        assert_eq!(
            emitted,
            Some(&TileRef {
                tileset_id: "ts_test".to_string(),
                local_index: 99
            })
        );
    }

    #[test]
    fn test_auto_layer_stale_when_generation_mismatch() {
        let tileset_id = TilesetId::new("ts_test".to_string());
        let source_layer_id = LayerId::new("lyr_src".to_string());

        let source = TileLayer::new(
            crate::tile_layer::TileLayerId::new("src".to_string()),
            "Source".to_string(),
            tileset_id.clone(),
        );

        let layer = AutoLayer {
            id: AutoLayerId::new("al_stale".to_string()),
            name: "Test".to_string(),
            order: 0,
            source_layer_id,
            tileset_id,
            rules: vec![],
            cached: TileGrid::default(),
            source_generation: 5,
        };

        assert!(is_auto_layer_stale(&layer, &source));
    }

    // ── TASK-769 preview ───────────────────────────────────────────────────

    fn tile(local_index: u32) -> TileRef {
        TileRef {
            tileset_id: "ts_test".to_string(),
            local_index,
        }
    }

    /// T-shaped source on a 5x3 intention grid: (0,0) (1,0) (2,0) (1,1).
    /// Painting bumps generation once per cell (generation = 4).
    fn t_shape_source() -> TileLayer {
        let tileset_id = TilesetId::new("ts_test".to_string());
        let mut source = TileLayer::new(
            crate::tile_layer::TileLayerId::new("src".to_string()),
            "Source".to_string(),
            tileset_id,
        );
        for (x, y) in [(0, 0), (1, 0), (2, 0), (1, 1)] {
            source.paint_tile(TileCoord::new(x, y), tile(0));
        }
        source.grid_width = 5;
        source.grid_height = 3;
        source
    }

    /// "Top neighbours empty" rule emitting tile 7: fires on the three top
    /// cells of the T (their top neighbours are out of bounds = empty) and
    /// not on (1,1), whose top neighbours are filled.
    fn top_empty_layer(cached: TileGrid) -> AutoLayer {
        AutoLayer {
            id: AutoLayerId::new("al_preview".to_string()),
            name: "Preview".to_string(),
            order: 0,
            source_layer_id: LayerId::new("lyr_src".to_string()),
            tileset_id: TilesetId::new("ts_test".to_string()),
            rules: vec![AutoRule {
                pattern: [
                    [PatternCell::Empty, PatternCell::Empty, PatternCell::Empty],
                    [PatternCell::Any, PatternCell::Any, PatternCell::Any],
                    [PatternCell::Any, PatternCell::Any, PatternCell::Any],
                ],
                output: vec![tile(7)],
                chance: None,
            }],
            cached,
            source_generation: 0,
        }
    }

    #[test]
    fn preview_matches_regenerate_and_marks_only_affected() {
        let source = t_shape_source();
        let source_before = source.clone();
        let mut layer = top_empty_layer(TileGrid::default());

        let p = preview(&layer, &source);

        // AC1: only the three affected cells are marked, with attribution.
        assert_eq!(p.source_generation, 4);
        assert_eq!(p.result.len(), 3);
        assert_eq!(p.affected.len(), 3);
        for cell in &p.affected {
            assert_eq!(cell.before, None);
            assert_eq!(cell.after, Some(tile(7)));
            assert_eq!(cell.rule_index, Some(0));
        }
        let affected_coords: Vec<(i32, i32)> = p
            .affected
            .iter()
            .map(|c| (c.coord.x, c.coord.y))
            .collect();
        assert_eq!(affected_coords, vec![(0, 0), (1, 0), (2, 0)]);
        assert!(!p.result.contains_key(&TileCoord::new(1, 1)));

        // AC2: preview is read-only and identical to a Rust regeneration.
        assert_eq!(source, source_before);
        assert!(layer.cached.is_empty());
        let mut rng = StdRng::seed_from_u64(PREVIEW_RNG_SEED);
        regenerate(&mut layer, &source, &mut rng);
        assert_eq!(layer.cached, p.result);
        assert_eq!(layer.source_generation, 4);
        assert_eq!(source, source_before);
    }

    #[test]
    fn preview_and_regenerate_are_idempotent_no_accumulation() {
        let source = t_shape_source();
        let mut layer = top_empty_layer(TileGrid::default());

        let p1 = preview(&layer, &source);
        let p2 = preview(&layer, &source);
        assert_eq!(p1, p2);

        let mut rng = StdRng::seed_from_u64(PREVIEW_RNG_SEED);
        regenerate(&mut layer, &source, &mut rng);
        let first = layer.cached.clone();
        let mut rng = StdRng::seed_from_u64(PREVIEW_RNG_SEED);
        regenerate(&mut layer, &source, &mut rng);
        assert_eq!(layer.cached, first);
        assert_eq!(layer.cached.len(), 3);

        // Once applied, the same preview reports zero affected cells.
        let p3 = preview(&layer, &source);
        assert!(p3.affected.is_empty());
        assert_eq!(p3.result, first);
    }

    #[test]
    fn preview_diff_covers_changed_and_removed_cells() {
        let source = t_shape_source();
        // Stale cache: (1,0) holds an old tile and (4,2) is no longer
        // produced by any rule (removal), (1,1) stays absent throughout.
        let mut cached = TileGrid::default();
        cached.insert(TileCoord::new(1, 0), tile(99));
        cached.insert(TileCoord::new(4, 2), tile(88));
        let layer = top_empty_layer(cached);

        let p = preview(&layer, &source);

        let by_coord: HashMap<(i32, i32), &PreviewAffectedCell> = p
            .affected
            .iter()
            .map(|c| ((c.coord.x, c.coord.y), c))
            .collect();
        assert_eq!(by_coord.len(), 4);
        assert_eq!(by_coord[&(1, 0)].before, Some(tile(99)));
        assert_eq!(by_coord[&(1, 0)].after, Some(tile(7)));
        assert_eq!(by_coord[&(1, 0)].rule_index, Some(0));
        assert_eq!(by_coord[&(4, 2)].before, Some(tile(88)));
        assert_eq!(by_coord[&(4, 2)].after, None);
        assert_eq!(by_coord[&(4, 2)].rule_index, None);
        assert!(!by_coord.contains_key(&(1, 1)));
    }

    #[test]
    fn preview_borders_treat_out_of_bounds_as_empty() {
        let source = t_shape_source();
        let mut layer = top_empty_layer(TileGrid::default());
        // Rule 2 requires a filled top neighbour: satisfiable only at
        // (1,1) in this shape, never on the top row (border = empty).
        layer.rules.push(AutoRule {
            pattern: [
                [PatternCell::Any, PatternCell::Filled, PatternCell::Any],
                [PatternCell::Any, PatternCell::Any, PatternCell::Any],
                [PatternCell::Any, PatternCell::Any, PatternCell::Any],
            ],
            output: vec![tile(8)],
            chance: None,
        });

        let p = preview(&layer, &source);

        assert_eq!(p.result.get(&TileCoord::new(0, 0)), Some(&tile(7)));
        assert_eq!(p.result.get(&TileCoord::new(1, 1)), Some(&tile(8)));
        // Every emitted cell is a filled source cell: nothing leaks
        // outside the intention grid or beyond the border.
        for coord in p.result.keys() {
            assert!(source.get_tile(coord).is_some(), "leaked {coord:?}");
        }
        let (_, winners) = compute_result(
            &layer.rules,
            &source,
            &mut StdRng::seed_from_u64(PREVIEW_RNG_SEED),
        );
        assert_eq!(winners.get(&TileCoord::new(1, 1)), Some(&1));
    }

    #[test]
    fn preview_chance_parity_with_seeded_regenerate() {
        let source = t_shape_source();
        let mut layer = top_empty_layer(TileGrid::default());
        layer.rules[0].chance = Some(0.5);

        let p1 = preview(&layer, &source);
        let p2 = preview(&layer, &source);
        assert_eq!(p1, p2, "chance preview must be reproducible");

        let mut rng = StdRng::seed_from_u64(PREVIEW_RNG_SEED);
        regenerate(&mut layer, &source, &mut rng);
        assert_eq!(layer.cached, p1.result);
    }

    #[test]
    fn apply_preview_success_and_revision_conflict() {
        let mut source = t_shape_source();
        let mut layer = top_empty_layer(TileGrid::default());
        let p = preview(&layer, &source);

        // Happy path: cached becomes the previewed result.
        apply_preview(&mut layer, &source, &p).unwrap();
        assert_eq!(layer.cached, p.result);
        assert_eq!(layer.source_generation, p.source_generation);

        // AC3: a new preview superseded by a source edit conflicts and
        // leaves the layer untouched.
        let p2 = preview(&layer, &source);
        let cached_before = layer.cached.clone();
        source.paint_tile(TileCoord::new(4, 2), tile(0));
        let err = apply_preview(&mut layer, &source, &p2).unwrap_err();
        assert_eq!(
            err,
            AutoLayerPreviewError::RevisionConflict {
                expected: p2.source_generation,
                actual: source.generation,
            }
        );
        assert_eq!(layer.cached, cached_before);
    }

    #[test]
    fn apply_preview_rejects_rule_drift_without_mutating() {
        let source = t_shape_source();
        let mut layer = top_empty_layer(TileGrid::default());
        let p = preview(&layer, &source);

        layer.rules[0].output = vec![tile(9)];
        let err = apply_preview(&mut layer, &source, &p).unwrap_err();
        assert_eq!(err, AutoLayerPreviewError::StalePreview);
        assert!(layer.cached.is_empty());
        assert_eq!(layer.source_generation, 0);
    }
}
