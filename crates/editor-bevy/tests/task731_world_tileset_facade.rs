//! TASK-731 (R26 b32): characterization of the World/Tileset cores now
//! owned by `world_state` and `tileset` (moved from the `editor-bevy`
//! root). The world half is one sequential test because `WORLD_DOC` /
//! `WORLD_CATALOG` are thread-local singletons; the tileset cores are
//! pure and stateless.
//!
//! The typed cores are exercised here; the thin `#[wasm_bindgen]` root
//! wrappers only serialize them and translate errors back to the
//! historical JS encodings, so preserving the core error texts
//! preserves the JS contract. The scene-lifecycle cores that the root
//! now delegates to again are characterized by
//! `task712_scene_lifecycle.rs`.

use std::collections::BTreeMap;

use editor_bevy::tileset::{parse_tileset_asset, tileset_asset_json, validate_tileset_id};
use editor_bevy::world_state::{
    add_level_to_world, clear_world_catalog, clear_world_doc, connect_levels,
    open_level_from_world, place_level_in_world, remove_link, set_layout_policy, set_world_catalog,
    set_world_doc, summary_of, validate_world_topology, with_world_catalog_mut,
};
use editor_model::scene_asset::SceneAssetRole;
use editor_model::scene_asset_catalog::{SceneAssetCatalog, SceneAssetCatalogEntry};
use editor_model::world::{LayoutPolicy, WorldDocument, WorldId};

fn catalog_entry(asset_id: &str, logical_path: &str) -> SceneAssetCatalogEntry {
    SceneAssetCatalogEntry {
        asset_id: asset_id.to_string(),
        logical_path: logical_path.to_string(),
        role: SceneAssetRole::Level,
        current_version: 1,
        tags: Vec::new(),
        created_at: 1,
        updated_at: 1,
        preview_resource: None,
    }
}

fn empty_world_doc() -> WorldDocument {
    WorldDocument {
        id: WorldId::new("world-b32"),
        name: "B32 World".to_string(),
        version: 1,
        layout_policy: LayoutPolicy::Free,
        levels: Vec::new(),
        links: Vec::new(),
        updated_at: 7,
        extension_data: BTreeMap::new(),
    }
}

#[test]
fn world_cores_keep_contract() {
    clear_world_doc();
    clear_world_catalog();

    // No world open: the historical refusals survive verbatim.
    let err = open_level_from_world("lvl-a").unwrap_err();
    assert_eq!(err, "No world open");
    let err = validate_world_topology("world-b32").unwrap_err();
    assert_eq!(err, "World not loaded: world-b32");

    // Catalog: list_worlds reports the registered entries.
    set_world_catalog(SceneAssetCatalog::new());
    with_world_catalog_mut(|cat| {
        cat.register(catalog_entry("asset-a", "levels/a"))
            .and_then(|()| cat.register(catalog_entry("asset-b", "levels/b")))
    })
    .unwrap();
    let listed = editor_bevy::world_state::list_worlds();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].logical_path, "levels/a");

    // An empty, correctly-addressed world validates clean; a wrong id
    // is refused with the same historical text as the no-doc case.
    set_world_doc(empty_world_doc());
    let issues = validate_world_topology("world-b32").expect("active world validates");
    assert!(issues.is_empty(), "empty world has no topology issues");
    let err = validate_world_topology("other-world").unwrap_err();
    assert_eq!(err, "World not loaded: other-world");

    // summary_of stamps the caller-supplied version/time, not the doc's.
    let doc = empty_world_doc();
    let summary = summary_of(&doc, 3, 42);
    assert_eq!(summary.world_id, "world-b32");
    assert_eq!(summary.current_version, 3);
    assert_eq!(summary.updated_at, 42);

    // Create/connect: add two levels and link them bidirectionally.
    let summary = add_level_to_world("lvl-a", "levels/a", 10.0, 20.0).unwrap();
    assert_eq!(summary.levels.len(), 1);
    assert_eq!(summary.levels[0].asset_ref.as_str(), "levels/a");
    assert_eq!(summary.levels[0].position.x, 10.0);
    assert_eq!(summary.levels[0].position.y, 20.0);

    // Duplicate level ids are rejected without mutation.
    let err = add_level_to_world("lvl-a", "levels/a", 0.0, 0.0).unwrap_err();
    assert_eq!(err, "Duplicate level id: lvl-a");

    add_level_to_world("lvl-b", "levels/b", 100.0, 0.0).unwrap();
    let summary = connect_levels("lvl-a", "lvl-b", "east", "bidirectional").unwrap();
    assert_eq!(summary.links.len(), 1);
    assert_eq!(summary.links[0].id, "link-lvl-a-lvl-b");

    // Unknown direction/kind are rejected; `custom:` kinds pass through.
    let err = connect_levels("lvl-a", "lvl-b", "diagonal", "one_way").unwrap_err();
    assert_eq!(err, "Unknown direction: diagonal");
    let err = connect_levels("lvl-a", "lvl-b", "north", "sideways").unwrap_err();
    assert_eq!(err, "Unknown kind: sideways");
    let summary = connect_levels("lvl-a", "lvl-b", "north", "custom:portal").unwrap();
    assert_eq!(summary.links.len(), 2);

    // Place moves an existing level; unknown levels are rejected.
    let summary = place_level_in_world("lvl-b", 5.0, 6.0).unwrap();
    let placed = summary
        .levels
        .iter()
        .find(|l| l.level_id == "lvl-b")
        .unwrap();
    assert_eq!((placed.position.x, placed.position.y), (5.0, 6.0));
    let err = place_level_in_world("nope", 0.0, 0.0).unwrap_err();
    assert_eq!(err, "Level not found in world: nope");

    // Open resolves the level's asset reference.
    assert_eq!(open_level_from_world("lvl-a").unwrap(), "levels/a");
    let err = open_level_from_world("nope").unwrap_err();
    assert_eq!(err, "Level not found in world: nope");

    // Layout policy: internally-tagged JSON applies; garbage is refused.
    let summary = set_layout_policy(r#"{"kind":"grid","cell_size":32}"#).unwrap();
    assert_eq!(summary.layout_policy, LayoutPolicy::Grid { cell_size: 32 });
    let err = set_layout_policy("not json").unwrap_err();
    assert!(
        err.starts_with("Invalid policy JSON:"),
        "unexpected refusal: {err}"
    );

    // Remove drops by derived id: both lvl-a->lvl-b links share the
    // derived `link-lvl-a-lvl-b` id, so both go (historical behavior).
    // Removing an unknown id is a no-op success.
    let summary = remove_link("link-lvl-a-lvl-b").unwrap();
    assert_eq!(summary.links.len(), 0);
    let summary = remove_link("link-missing").unwrap();
    assert_eq!(summary.links.len(), 0);

    // The 100-level workspace cap is enforced (B03-B05 family of
    // rejections: duplicate, cap, unknown level/direction/kind).
    for i in 2..100 {
        add_level_to_world(&format!("lvl-{i}"), "levels/a", 0.0, 0.0).unwrap();
    }
    let err = add_level_to_world("lvl-overflow", "levels/a", 0.0, 0.0).unwrap_err();
    assert_eq!(err, "Workspace too large: 100 levels (max 100)");
}

#[test]
fn tileset_cores_keep_contract() {
    // Empty ids are refused before any path resolves.
    let err = validate_tileset_id("").unwrap_err();
    assert_eq!(err, "Tileset id cannot be empty");
    assert!(validate_tileset_id("t75-grass").is_ok());

    // The contractual `{metadata: {...}}` shape parses; the flat
    // shape without `metadata` is rejected (TASK-75 contract).
    let contractual = r#"{"metadata":{"id":"t75-grass","name":"t75-grass","image_ref":"assets/tilesets/grass.png","tile_width":16,"tile_height":16,"columns":16,"spacing":0,"created_at":"2026-01-01T00:00:00Z"}}"#;
    let parsed = parse_tileset_asset(contractual).expect("contractual shape parses");
    assert_eq!(parsed.metadata.id.as_str(), "t75-grass");
    assert_eq!(parsed.metadata.name, "t75-grass");

    // Serialization round-trips through the same parse core.
    let json = tileset_asset_json(&parsed).expect("asset serializes");
    let reparsed = parse_tileset_asset(&json).expect("serialized shape parses");
    assert_eq!(reparsed.metadata.id.as_str(), "t75-grass");
    assert_eq!(reparsed.metadata.tile_width, 16);

    let flat = r#"{"name":"t75-grass","image_ref":"assets/tilesets/grass.png","tile_width":16,"tile_height":16,"columns":16,"spacing":0}"#;
    let err = parse_tileset_asset(flat).unwrap_err();
    assert!(err.starts_with("Parse error:"), "unexpected refusal: {err}");
    let err = parse_tileset_asset("not json").unwrap_err();
    assert!(err.starts_with("Parse error:"), "unexpected refusal: {err}");
}
