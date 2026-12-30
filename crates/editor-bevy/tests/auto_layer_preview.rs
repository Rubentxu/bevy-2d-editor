//! TASK-769 — terrain-rule preview through the command surface.
//!
//! Covers AC2 (Rust preview == command-applied result, idempotent, manual
//! source layer untouched) and AC3 (revision conflict when the source
//! moves after previewing; undo restores the previous rule and its result,
//! including after a serialize/reopen round-trip). The pure-domain preview
//! cases live in `editor-model` `auto_layer` unit tests; the browser
//! toggle/highlight/cancel journey lives in
//! `frontend/tests/task769-auto-layer-preview.spec.ts`.

use editor_bevy::AssetCommand;
use editor_bevy::asset_command::apply as asset_apply;
use editor_bevy::auto_layer::{
    AutoLayer, AutoLayerId, AutoLayerPreviewError, AutoRule, PatternCell, apply_preview, preview,
};
use editor_bevy::scene_asset::{LayerId, LevelLayer};
use editor_bevy::tile_layer::{TileLayer, TileLayerId};
use editor_bevy::tileset::{TileCoord, TileGrid, TileRef, TilesetId};
use editor_bevy::{SceneAssetDocument, SceneAssetRole};

const TS: &str = "ts_test";

fn tile(local_index: u32) -> TileRef {
    TileRef {
        tileset_id: TS.to_string(),
        local_index,
    }
}

fn any_pattern() -> [[PatternCell; 3]; 3] {
    [[PatternCell::Any; 3]; 3]
}

/// Level doc: T-shaped manual source (generation 4 after four paints) plus
/// an AutoLayer whose single any-pattern rule emits `output_tile`.
fn level_doc(output_tile: u32) -> SceneAssetDocument {
    let tileset_id = TilesetId::new(TS.to_string());
    let mut source = TileLayer::new(
        TileLayerId::new("src".to_string()),
        "Source".to_string(),
        tileset_id.clone(),
    );
    for (x, y) in [(0, 0), (1, 0), (2, 0), (1, 1)] {
        source.paint_tile(TileCoord::new(x, y), tile(0));
    }
    source.grid_width = 5;
    source.grid_height = 3;

    let auto_layer = AutoLayer {
        id: AutoLayerId::new("auto".to_string()),
        name: "Auto".to_string(),
        order: 1,
        source_layer_id: LayerId::new("src".to_string()),
        tileset_id,
        rules: vec![AutoRule {
            pattern: any_pattern(),
            output: vec![tile(output_tile)],
            chance: None,
        }],
        cached: TileGrid::default(),
        source_generation: 0,
    };

    SceneAssetDocument {
        asset_id: "test_asset".to_string(),
        logical_path: "test/level".to_string(),
        role: SceneAssetRole::Level,
        version: 1,
        entities: vec![],
        relationships: vec![],
        exposed_properties: vec![],
        metadata: Default::default(),
        layers: vec![LevelLayer::Tile(source), LevelLayer::Auto(auto_layer)],
        extension_data: Default::default(),
    }
}

fn auto_layer(doc: &SceneAssetDocument) -> &AutoLayer {
    match doc
        .layers
        .iter()
        .find(|l| matches!(l, LevelLayer::Auto(al) if al.id.as_str() == "auto"))
    {
        Some(LevelLayer::Auto(al)) => al,
        _ => panic!("auto layer not found"),
    }
}

fn source_layer(doc: &SceneAssetDocument) -> &TileLayer {
    match doc
        .layers
        .iter()
        .find(|l| matches!(l, LevelLayer::Tile(tl) if tl.id.as_str() == "src"))
    {
        Some(LevelLayer::Tile(tl)) => tl,
        _ => panic!("source layer not found"),
    }
}

fn apply_regenerate(doc: &mut SceneAssetDocument) -> AssetCommand {
    let cmd = regenerate_cmd(doc);
    asset_apply(doc, &cmd).unwrap()
}

fn regenerate_cmd(doc: &SceneAssetDocument) -> AssetCommand {
    let al = auto_layer(doc);
    AssetCommand::RegenerateAutoLayer {
        layer_id: LayerId::new("auto".to_string()),
        old_cached: al.cached.clone(),
        old_source_generation: al.source_generation,
    }
}

#[test]
fn command_regenerate_matches_preview_and_preserves_manual_layer() {
    let mut doc = level_doc(7);
    let source_before = source_layer(&doc).clone();

    // AC2: the domain preview and the command-applied result are identical.
    let p = preview(auto_layer(&doc), source_layer(&doc));
    assert_eq!(p.affected.len(), 4);
    assert_eq!(p.source_generation, source_before.generation);

    apply_regenerate(&mut doc);
    assert_eq!(auto_layer(&doc).cached, p.result);
    assert_eq!(auto_layer(&doc).source_generation, p.source_generation);

    // Repeating neither accumulates objects nor touches the manual layer.
    apply_regenerate(&mut doc);
    assert_eq!(auto_layer(&doc).cached, p.result);
    assert_eq!(auto_layer(&doc).cached.len(), 4);
    assert_eq!(source_layer(&doc), &source_before);
}

#[test]
fn undo_restores_previous_rule_and_result_same_length() {
    let mut doc = level_doc(7);
    apply_regenerate(&mut doc);
    let c1 = auto_layer(&doc).cached.clone();
    assert_eq!(c1.len(), 4);
    assert!(c1.values().all(|t| t.local_index == 7));

    // Change the rule's output tile 7 -> 9 (same cells, same length).
    let new_rule = AutoRule {
        pattern: any_pattern(),
        output: vec![tile(9)],
        chance: None,
    };
    let inverse_update = asset_apply(
        &mut doc,
        &AssetCommand::UpdateAutoRule {
            layer_id: AutoLayerId::new("auto".to_string()),
            index: 0,
            old_rule: None,
            new_rule,
        },
    )
    .unwrap();

    let inverse_regen = apply_regenerate(&mut doc);
    let c2 = auto_layer(&doc).cached.clone();
    assert_eq!(c2.len(), c1.len());
    assert!(c2.values().all(|t| t.local_index == 9));

    // AC3: undoing the regeneration restores C1 exactly (tile 7, not a
    // fresh regeneration under the new rule), then undoing the rule
    // update restores the previous rule, whose result is C1 again.
    asset_apply(&mut doc, &inverse_regen).unwrap();
    assert_eq!(auto_layer(&doc).cached, c1);

    asset_apply(&mut doc, &inverse_update).unwrap();
    assert_eq!(auto_layer(&doc).rules[0].output, vec![tile(7)]);

    apply_regenerate(&mut doc);
    assert_eq!(auto_layer(&doc).cached, c1);
}

#[test]
fn undo_after_reopen_restores_rule_and_result() {
    let mut doc = level_doc(7);
    apply_regenerate(&mut doc);
    let c1 = auto_layer(&doc).cached.clone();

    let inverse_update = asset_apply(
        &mut doc,
        &AssetCommand::UpdateAutoRule {
            layer_id: AutoLayerId::new("auto".to_string()),
            index: 0,
            old_rule: None,
            new_rule: AutoRule {
                pattern: any_pattern(),
                output: vec![tile(9)],
                chance: None,
            },
        },
    )
    .unwrap();
    let inverse_regen = apply_regenerate(&mut doc);
    assert!(auto_layer(&doc)
        .cached
        .values()
        .all(|t| t.local_index == 9));

    // Reopen: serialize the document and deserialize it fresh. The new
    // rule and its result survive; undo then restores the previous rule
    // and its result on the reopened document.
    let json = serde_json::to_string(&doc).unwrap();
    let mut reopened: SceneAssetDocument = serde_json::from_str(&json).unwrap();
    assert_eq!(auto_layer(&reopened).rules[0].output, vec![tile(9)]);
    assert_eq!(auto_layer(&reopened).cached.len(), 4);

    asset_apply(&mut reopened, &inverse_regen).unwrap();
    assert_eq!(auto_layer(&reopened).cached, c1);

    asset_apply(&mut reopened, &inverse_update).unwrap();
    assert_eq!(auto_layer(&reopened).rules[0].output, vec![tile(7)]);

    apply_regenerate(&mut reopened);
    assert_eq!(auto_layer(&reopened).cached, c1);
}

#[test]
fn revision_conflict_when_source_moves_after_preview() {
    let mut doc = level_doc(7);
    let p = preview(auto_layer(&doc), source_layer(&doc));

    // Painting the manual layer through the command surface bumps its
    // generation, which must invalidate the earlier preview (AC3).
    asset_apply(
        &mut doc,
        &AssetCommand::PaintTile {
            layer_id: TileLayerId::new("src".to_string()),
            x: 4,
            y: 2,
            old_tile: None,
            tileset_id: TS.to_string(),
            local_index: 0,
        },
    )
    .unwrap();

    let mut al = auto_layer(&doc).clone();
    let err = apply_preview(&mut al, source_layer(&doc), &p).unwrap_err();
    assert_eq!(
        err,
        AutoLayerPreviewError::RevisionConflict {
            expected: p.source_generation,
            actual: source_layer(&doc).generation,
        }
    );
    assert!(al.cached.is_empty(), "conflict must not write any cells");
}
