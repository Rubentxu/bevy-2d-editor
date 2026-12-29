//! TASK-796 — guarded graphic-session level lane (`asset.open` lane
//! cores in `wasm_tile`): session identity + revision CAS guards,
//! typed errors, and the paint-in-B-with-A-opened-before flow over
//! the real native cores (`level_studio_*_inner`, the same bodies
//! the WASM wrappers delegate to).
//!
//! The lane executes on the focused `SceneAssetDocument` through
//! the shared `AssetCommand` domain; these tests pin that a
//! `session_changed` / `revision_conflict` / typed domain rejection
//! mutates nothing, and that painting the focused asset B leaves
//! the previously opened asset A untouched.

#[path = "support/mod.rs"]
mod support;

use editor_bevy::asset_state::{with_asset_body_cache, with_asset_doc};
use editor_bevy::scene_asset::{LevelLayer, SceneAssetDocument, SceneAssetRole};
use editor_bevy::wasm_tile::{
    get_level_studio_inner, level_studio_create_tile_layer_inner, level_studio_erase_tile_inner,
    level_studio_paint_tile_inner,
};
use editor_model::ids::LayerId;
use editor_model::tile_layer::TileLayer;
use editor_model::tileset::{TileCoord, TilesetId};
use std::sync::{Arc, Mutex};

const PATH_A: &str = "levels/a";
const PATH_B: &str = "levels/b";
const LAYER: &str = "tiles";

fn fresh_session() {
    let session: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
        Arc::new(Mutex::new(support::FakeSessionWithDefaults::default()));
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new().with_editor_session(session),
    );
}

fn level_doc(path: &str, asset_id: &str) -> SceneAssetDocument {
    SceneAssetDocument {
        layers: vec![LevelLayer::Tile(TileLayer::new(
            LayerId::new(LAYER.to_string()),
            "Ground".to_string(),
            TilesetId::new("ts1".to_string()),
        ))],
        asset_id: asset_id.to_string(),
        logical_path: path.to_string(),
        role: SceneAssetRole::Level,
        version: 1,
        entities: vec![],
        relationships: vec![],
        exposed_properties: vec![],
        metadata: Default::default(),
        extension_data: Default::default(),
    }
}

/// Mirror of `open_scene_asset`'s session transition (wasm32-only
/// fn), plus the body-cache warm-up `load_project` performs.
fn focus(d: SceneAssetDocument) {
    editor_bevy::asset_state::with_asset_body_cache_mut(|cache| {
        cache.insert(d.logical_path.clone(), d.clone());
    });
    let _ = editor_bevy::ports_bridge::with_asset_mut(|s| {
        s.focus_asset(editor_model::AssetFocus::Focused {
            doc: d,
            log: editor_model::AssetOperationLog::new(),
        });
    });
}

fn envelope(raw: &str) -> serde_json::Value {
    serde_json::from_str(raw).expect("level lane returns a JSON envelope")
}

fn focused_revision() -> String {
    let env = envelope(&get_level_studio_inner());
    assert_eq!(env["ok"], true, "get_level_studio ok: {env}");
    env["revision"]
        .as_str()
        .expect("focused revision present")
        .to_string()
}

fn tile_at(path: &str, x: i32, y: i32) -> Option<editor_model::tileset::TileRef> {
    with_asset_doc(|doc_opt| {
        let doc = doc_opt.expect("asset must stay focused");
        assert_eq!(doc.logical_path, path, "focused asset is {path}");
        let layer = doc.layers.iter().find_map(|l| match l {
            LevelLayer::Tile(tl) if tl.id.as_str() == LAYER => Some(tl),
            _ => None,
        });
        layer.and_then(|tl| tl.get_tile(&TileCoord::new(x, y)).cloned())
    })
}

fn cached_tile_count(path: &str) -> usize {
    with_asset_body_cache(|cache| {
        let doc = cache.get(path).expect("body cache holds the asset");
        doc.layers
            .iter()
            .map(|l| match l {
                LevelLayer::Tile(tl) => tl.tile_count(),
                _ => 0,
            })
            .sum()
    })
}

#[test]
fn paint_in_b_with_a_opened_before_leaves_a_untouched() {
    fresh_session();
    // A is opened first, then the graphic session focuses B (the
    // caller still speaks of B through its own logical path).
    focus(level_doc(PATH_A, "level-a"));
    let a_revision = focused_revision();
    focus(level_doc(PATH_B, "level-b"));
    let b_revision = focused_revision();
    assert_ne!(a_revision, b_revision, "distinct assets, distinct revisions");

    let painted = envelope(&level_studio_paint_tile_inner(
        PATH_B,
        LAYER,
        2,
        3,
        "ts1",
        7,
        Some(&b_revision),
        false,
    ));
    assert_eq!(painted["ok"], true, "paint B ok: {painted}");
    assert_eq!(painted["logical_path"], PATH_B);
    assert_eq!(painted["cell"]["local_index"], 7);
    assert_ne!(painted["revision"], b_revision, "revision moved");
    assert!(tile_at(PATH_B, 2, 3).is_some(), "cell painted in B");

    // A (opened before B) is untouched in the body cache and on
    // reopen its revision is the original one.
    assert_eq!(cached_tile_count(PATH_A), 0, "A gained no tile");
    focus(level_doc(PATH_A, "level-a"));
    assert_eq!(focused_revision(), a_revision, "A revision unchanged");
    assert_eq!(tile_at(PATH_A, 2, 3), None, "A cell still empty");
}

#[test]
fn session_changed_and_stale_revision_mutate_nothing() {
    fresh_session();
    focus(level_doc(PATH_A, "level-a"));
    let revision = focused_revision();

    // Another asset is focused than the caller names.
    let wrong_session = envelope(&level_studio_paint_tile_inner(
        PATH_B,
        LAYER,
        1,
        1,
        "ts1",
        3,
        None,
        false,
    ));
    assert_eq!(wrong_session["ok"], false, "session mismatch refused: {wrong_session}");
    assert_eq!(wrong_session["error"]["code"], "session_changed");
    assert_eq!(wrong_session["error"]["actual_logical_path"], PATH_A);
    assert_eq!(tile_at(PATH_A, 1, 1), None, "nothing painted");
    assert_eq!(focused_revision(), revision, "revision unchanged");

    // Stale expected_revision (CAS) refuses to overwrite.
    let stale = envelope(&level_studio_paint_tile_inner(
        PATH_A,
        LAYER,
        1,
        1,
        "ts1",
        3,
        Some("rev-stale"),
        false,
    ));
    assert_eq!(stale["ok"], false, "stale revision refused: {stale}");
    assert_eq!(stale["error"]["code"], "revision_conflict");
    assert_eq!(stale["error"]["expected_revision"], "rev-stale");
    assert_eq!(stale["error"]["actual_revision"], revision);
    assert_eq!(tile_at(PATH_A, 1, 1), None, "nothing painted");
    assert_eq!(focused_revision(), revision, "revision unchanged");
}

#[test]
fn no_focus_is_typed_session_changed() {
    fresh_session();
    let env = envelope(&get_level_studio_inner());
    assert_eq!(env["ok"], true);
    assert_eq!(env["asset"], serde_json::Value::Null);
    assert_eq!(env["revision"], serde_json::Value::Null);

    let refused = envelope(&level_studio_paint_tile_inner(
        PATH_A,
        LAYER,
        0,
        0,
        "ts1",
        1,
        None,
        false,
    ));
    assert_eq!(refused["ok"], false, "no focus refused: {refused}");
    assert_eq!(refused["error"]["code"], "session_changed");
    assert_eq!(refused["error"]["actual_logical_path"], serde_json::Value::Null);
}

#[test]
fn create_paint_erase_round_trip_and_typed_rejections() {
    fresh_session();
    focus(level_doc(PATH_A, "level-a"));

    // create_tile_layer: happy path echoes the new layer; duplicate
    // id is the shared already_exists rejection.
    let created = envelope(&level_studio_create_tile_layer_inner(
        PATH_A,
        "new_tiles",
        "New",
        "ts1",
        None,
        None,
        None,
        true,
    ));
    assert_eq!(created["ok"], true, "create layer ok: {created}");
    assert_eq!(created["layer"]["id"], "new_tiles");
    assert_eq!(created["layer"]["grid_width"], 50);
    assert_eq!(created["layer"]["grid_height"], 50);
    assert!(
        created["state"].is_object(),
        "include_snapshot returns the next document"
    );

    let duplicate = envelope(&level_studio_create_tile_layer_inner(
        PATH_A,
        "new_tiles",
        "New",
        "ts1",
        None,
        None,
        None,
        false,
    ));
    assert_eq!(duplicate["ok"], false, "duplicate refused: {duplicate}");
    assert_eq!(duplicate["error"]["code"], "already_exists");

    // paint on a missing layer is the shared not_found rejection.
    let missing = envelope(&level_studio_paint_tile_inner(
        PATH_A,
        "no_such_layer",
        0,
        0,
        "ts1",
        1,
        None,
        false,
    ));
    assert_eq!(missing["ok"], false, "missing layer refused: {missing}");
    assert_eq!(missing["error"]["code"], "not_found");

    // paint -> repainting the same cell bumps the layer generation
    // (the shared domain semantics the GUI/MCP paint also runs), so
    // the revision moves and the envelope stays ok; erase removes
    // the cell; erasing the now-empty cell mutates nothing.
    let first = envelope(&level_studio_paint_tile_inner(
        PATH_A,
        "new_tiles",
        4,
        5,
        "ts1",
        9,
        None,
        false,
    ));
    assert_eq!(first["ok"], true, "paint ok: {first}");
    assert_eq!(first["layer"]["generation"], 1);
    let revision_after_paint = focused_revision();

    let again = envelope(&level_studio_paint_tile_inner(
        PATH_A,
        "new_tiles",
        4,
        5,
        "ts1",
        9,
        None,
        false,
    ));
    assert_eq!(again["ok"], true, "repaint ok (generation bump): {again}");
    assert_eq!(again["layer"]["generation"], 2);
    assert_ne!(focused_revision(), revision_after_paint);

    let erased = envelope(&level_studio_erase_tile_inner(
        PATH_A,
        "new_tiles",
        4,
        5,
        None,
        false,
    ));
    assert_eq!(erased["ok"], true, "erase ok: {erased}");
    assert_eq!(erased["cell"]["erased"], true);

    let revision_after_erase = focused_revision();
    let erased_again = envelope(&level_studio_erase_tile_inner(
        PATH_A,
        "new_tiles",
        4,
        5,
        None,
        false,
    ));
    assert_eq!(erased_again["ok"], false, "erase of empty cell refused: {erased_again}");
    assert_eq!(
        focused_revision(),
        revision_after_erase,
        "failed erase mutates nothing"
    );
}
