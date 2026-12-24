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
    let _ = editor_model::ports::with_session_mut(|s| {
        *s.active_asset_mut() = editor_model::AssetFocus::Focused {
            doc: d,
            log: editor_model::AssetOperationLog::new(),
        };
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
