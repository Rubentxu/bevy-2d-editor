//! TASK-115 — tile paint must activate asset dirty and be undoable.
//!
//! Root cause being pinned: `paint_tile` recorded the command in the
//! asset operation log and then committed the document through
//! `set_asset_document_wasm`, which replaced the focused asset with a
//! fresh empty log — wiping the just-recorded entry. The asset never
//! went dirty (authoring Save stayed disabled) and undo had nothing
//! to revert. These tests drive the real native cores
//! (`paint_tile_inner` / `erase_tile_inner`, the same bodies the WASM
//! wrappers delegate to) plus the real `undo_asset` / `redo_asset`
//! entry points and `get_asset_log_state`.

#[path = "support/mod.rs"]
mod support;

use editor_bevy::asset_state::{with_asset_body_cache_mut, with_asset_doc};
use editor_bevy::scene_asset::{LevelLayer, SceneAssetDocument, SceneAssetRole};
use editor_model::ids::LayerId;
use editor_model::tile_layer::TileLayer;
use editor_model::tileset::{TileCoord, TileRef, TilesetId};
use std::sync::{Arc, Mutex};

const ASSET_PATH: &str = "t115-level.asset.json";
const ASSET_ID: &str = "level-115";
const LAYER: &str = "tiles";

fn fresh_session() {
    let session: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
        Arc::new(Mutex::new(support::FakeSessionWithDefaults::default()));
    editor_model::ports::install_composition_root(editor_model::ports::CompositionRoot::new().with_editor_session(session));
}

fn tile_doc() -> SceneAssetDocument {
    SceneAssetDocument {
        layers: vec![LevelLayer::Tile(TileLayer::new(
            LayerId::new(LAYER.to_string()),
            "Ground".to_string(),
            TilesetId::new("ts1".to_string()),
        ))],
        asset_id: ASSET_ID.to_string(),
        logical_path: ASSET_PATH.to_string(),
        role: SceneAssetRole::Level,
        version: 1,
        entities: vec![],
        relationships: vec![],
        exposed_properties: vec![],
        metadata: Default::default(),
        extension_data: Default::default(),
    }
}

/// Mirror of `open_scene_asset`'s session transition (wasm32-only fn),
/// plus the body-cache warm-up `load_project` performs.
fn focus(d: SceneAssetDocument) {
    with_asset_body_cache_mut(|cache| {
        cache.insert(d.logical_path.clone(), d.clone());
    });
    let _ = editor_bevy::ports_bridge::with_asset_mut(|s| {
        s.focus_asset(editor_model::AssetFocus::Focused {
            doc: d,
            log: editor_model::AssetOperationLog::new(),
        });
    });
}

fn tile_at(x: i32, y: i32) -> Option<TileRef> {
    with_asset_doc(|doc_opt| {
        let doc = doc_opt.expect("asset must stay focused");
        let layer = doc.layers.iter().find_map(|l| match l {
            LevelLayer::Tile(tl) if tl.id.as_str() == LAYER => Some(tl),
            _ => None,
        });
        layer.and_then(|tl| tl.get_tile(&TileCoord::new(x, y)).cloned())
    })
}

fn log_state() -> serde_json::Value {
    serde_json::from_str(&editor_bevy::get_asset_log_state()).unwrap()
}

fn paint(x: i32, y: i32, local_index: u32) {
    editor_bevy::wasm_tile::paint_tile_inner(ASSET_PATH, LAYER, x, y, "ts1", local_index)
        .expect("paint_tile_inner");
}

#[test]
fn paint_marks_dirty_and_undo_redo_revert_and_reapply() {
    fresh_session();
    focus(tile_doc());
    assert_eq!(log_state()["dirty"], false, "freshly opened asset is clean");

    paint(1, 1, 4);
    assert_eq!(
        tile_at(1, 1),
        Some(TileRef {
            tileset_id: "ts1".to_string(),
            local_index: 4,
        })
    );
    let st = log_state();
    assert_eq!(
        st["dirty"], true,
        "paint must mark the asset dirty (authoring Save enables): {st}"
    );
    assert_eq!(st["can_undo"], true, "paint must be undoable: {st}");
    assert_eq!(st["size"], 1, "paint must record one log entry: {st}");

    editor_bevy::undo_asset().expect("undo_asset after paint");
    assert_eq!(tile_at(1, 1), None, "undo must revert the painted cell");
    assert_eq!(log_state()["can_redo"], true);

    editor_bevy::redo_asset().expect("redo_asset after undo");
    assert_eq!(
        tile_at(1, 1).map(|t| t.local_index),
        Some(4),
        "redo must reapply the painted cell"
    );

    // Paint-after-undo coherence: the focused document (not the body
    // cache) is the source of truth, so the undone cell must not
    // resurrect when the next paint loads its base document.
    editor_bevy::undo_asset().expect("undo again");
    paint(2, 2, 7);
    assert_eq!(tile_at(1, 1), None, "undone cell must stay erased");
    assert_eq!(tile_at(2, 2).map(|t| t.local_index), Some(7));
    assert_eq!(
        log_state()["can_redo"],
        false,
        "a new paint truncates the redo branch: {}",
        log_state()
    );
}

#[test]
fn create_tile_layer_uses_public_command_and_preserves_existing_layers() {
    fresh_session();
    let mut doc = tile_doc();
    // A pre-existing (imported) tile layer with a painted cell must survive
    // the create route untouched: the command appends one layer on the
    // focused document instead of replacing the document from a stale copy.
    if let LevelLayer::Tile(tl) = &mut doc.layers[0] {
        tl.paint_tile(
            TileCoord::new(4, 5),
            TileRef {
                tileset_id: "ts1".to_string(),
                local_index: 2,
            },
        );
    }
    focus(doc);

    // 0 dimensions select the model default (50x50), with next free order.
    let updated = editor_bevy::wasm_tile::create_tile_layer_inner(
        ASSET_PATH,
        "new_tiles",
        "New Ground",
        "ts1",
        0,
        0,
    )
    .expect("create_tile_layer_inner");
    let created = updated
        .layers
        .iter()
        .find_map(|l| match l {
            LevelLayer::Tile(tl) if tl.id.as_str() == "new_tiles" => Some(tl.clone()),
            _ => None,
        })
        .expect("created tile layer present in the document");
    assert_eq!(created.name, "New Ground");
    assert_eq!(created.tileset_id, TilesetId::new("ts1".to_string()));
    assert_eq!((created.grid_width, created.grid_height), (50, 50));
    assert_eq!(created.order, 1, "order is next free across layer kinds");
    assert_eq!(
        tile_at(4, 5).map(|t| t.local_index),
        Some(2),
        "pre-existing imported layer cell survives layer creation"
    );

    let st = log_state();
    assert_eq!(st["dirty"], true, "create must mark the asset dirty: {st}");
    assert_eq!(st["can_undo"], true, "create must be undoable: {st}");

    // Same reference: paint and erase on the created layer through the
    // existing cores, then undo/redo the create itself.
    editor_bevy::wasm_tile::paint_tile_inner(ASSET_PATH, "new_tiles", 2, 3, "ts1", 7)
        .expect("paint on created layer");
    editor_bevy::wasm_tile::erase_tile_inner(ASSET_PATH, "new_tiles", 2, 3)
        .expect("erase on created layer");
    editor_bevy::undo_asset().expect("undo erase");
    let painted_after_undo = with_asset_doc(|doc_opt| {
        let doc = doc_opt.expect("focused doc");
        doc.layers.iter().find_map(|l| match l {
            LevelLayer::Tile(tl) if tl.id.as_str() == "new_tiles" => {
                tl.get_tile(&TileCoord::new(2, 3)).map(|t| t.local_index)
            }
            _ => None,
        })
    });
    assert_eq!(painted_after_undo, Some(7), "undo restores the erased tile");

    // Undo the three remaining commands (paint, erase undo's redo branch
    // is truncated by undo) until the create itself is undone.
    editor_bevy::undo_asset().expect("undo paint");
    editor_bevy::undo_asset().expect("undo create");
    with_asset_doc(|doc_opt| {
        let doc = doc_opt.expect("focused doc");
        assert!(
            !doc.layers
                .iter()
                .any(|l| matches!(l, LevelLayer::Tile(tl) if tl.id.as_str() == "new_tiles")),
            "undo of create removes the created layer"
        );
    });
    assert_eq!(
        tile_at(4, 5).map(|t| t.local_index),
        Some(2),
        "undo of create keeps the pre-existing layer intact"
    );

    editor_bevy::redo_asset().expect("redo create");
    with_asset_doc(|doc_opt| {
        let doc = doc_opt.expect("focused doc");
        assert!(
            doc.layers
                .iter()
                .any(|l| matches!(l, LevelLayer::Tile(tl) if tl.id.as_str() == "new_tiles")),
            "redo restores the created layer"
        );
    });
}

#[test]
fn create_tile_layer_rejects_empty_and_duplicate_ids_without_mutating() {
    fresh_session();
    focus(tile_doc());
    let before = with_asset_doc(|doc_opt| doc_opt.expect("focused doc").clone());
    assert!(
        editor_bevy::wasm_tile::create_tile_layer_inner(ASSET_PATH, " ", "Empty", "ts1", 50, 50)
            .is_err(),
        "empty layer id is rejected"
    );
    assert!(
        editor_bevy::wasm_tile::create_tile_layer_inner(
            ASSET_PATH,
            "ok",
            "No Tileset",
            " ",
            50,
            50
        )
        .is_err(),
        "empty tileset id is rejected"
    );
    assert!(
        editor_bevy::wasm_tile::create_tile_layer_inner(ASSET_PATH, LAYER, "Dup", "ts1", 50, 50)
            .is_err(),
        "duplicate layer id is rejected"
    );
    let after = with_asset_doc(|doc_opt| doc_opt.expect("focused doc").clone());
    assert_eq!(
        before, after,
        "rejected creates leave the document unchanged"
    );
    assert_eq!(log_state()["dirty"], false, "rejected creates do not dirty");
}

#[test]
fn paint_overwrite_undo_restores_previous_and_erase_undo_restores_erased() {
    fresh_session();
    let mut doc = tile_doc();
    if let LevelLayer::Tile(tl) = &mut doc.layers[0] {
        tl.paint_tile(
            TileCoord::new(1, 1),
            TileRef {
                tileset_id: "ts1".to_string(),
                local_index: 4,
            },
        );
    }
    focus(doc);

    // Overwrite: undo must restore the previous tile, not erase it.
    paint(1, 1, 9);
    assert_eq!(tile_at(1, 1).map(|t| t.local_index), Some(9));
    editor_bevy::undo_asset().expect("undo overwrite");
    assert_eq!(
        tile_at(1, 1).map(|t| t.local_index),
        Some(4),
        "undo of an overwrite must restore the previous tile"
    );
    editor_bevy::redo_asset().expect("redo overwrite");
    assert_eq!(tile_at(1, 1).map(|t| t.local_index), Some(9));

    // Erase: undo must bring the erased tile back.
    editor_bevy::wasm_tile::erase_tile_inner(ASSET_PATH, LAYER, 1, 1).expect("erase_tile_inner");
    assert_eq!(tile_at(1, 1), None);
    assert_eq!(log_state()["dirty"], true, "erase must mark dirty");
    editor_bevy::undo_asset().expect("undo erase");
    assert_eq!(
        tile_at(1, 1).map(|t| t.local_index),
        Some(9),
        "undo of an erase must restore the erased tile"
    );
    editor_bevy::redo_asset().expect("redo erase");
    assert_eq!(tile_at(1, 1), None, "redo of an erase must erase again");
}
