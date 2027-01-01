//! TASK-814 (Studio B04): one authoring scene produces the same
//! origin identity and links in Play, the headless harness and
//! the exported player construction, and a hidden element stays
//! hidden on every route.
//!
//! The fixture carries origin ids, parent relationships (two
//! roots with homonym `Hand` children), a scene-instance layer,
//! placed-instance payload, a clip reference and `rig_studio`.
//! Conversion preserves all of it; the flat spawn executes
//! identity, hierarchy and visibility (asserted here), while
//! instance composition, tile rendering, rig deformation and clip
//! playback on flat routes remain classified omissions (see the
//! loader audit and `game_plan`), asserted as NOT carried rather
//! than faked.
//!
//! Honest layer note: every assertion here is structural
//! (components/links in the World). A successful spawn — like
//! Bevy's BSN `Ready` signal — never certifies rendered pixels;
//! render equivalence stays with the offscreen/presentation
//! suites.
//!
//! Run: `bld rust cargo test -p editor-bevy --test task814_projection_parity`

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;
use editor_bevy::preview_runtime::SceneStableId;
use editor_model::component::ComponentInstance;
use editor_model::scene_asset::SceneAssetDocument;
use examples_bevy_harness::loader::{
    OriginId, audit_editor_scene_json_losses, spawn_scene_asset, spawn_scene_asset_observed,
};
use examples_bevy_harness::{HeadlessRunner, scene_asset_from_editor_scene_json};
use serde_json::{Value, json};

fn parity_scene_json() -> Value {
    json!({
        "version": "0.1",
        "scene_id": "parity",
        "name": "Parity",
        "rig_studio": {"skeleton": {}},
        "animation_clips": [{"name": "run", "frames": [], "frame_duration_ms": 100}],
        "layers": [{
            "kind": "scene_instance",
            "id": "layer-actors",
            "name": "Actors",
            "layer_kind": "actors",
            "order": 1,
            "instances": [{
                "instance_id": "inst_layer1",
                "asset_ref": "actors/hero",
                "asset_version_seen": 1,
                "id_map": {"hero_root": "inst_layer1_hero_root"}
            }]
        }],
        "instances": {
            "inst_1": {
                "instance_id": "inst_1",
                "asset_ref": "actors/hero",
                "asset_version_seen": 1,
                "id_map": {"hero_root": "inst_1_hero_root"},
                "component_overrides": [{
                    "target_local_id": "hero_root",
                    "component_type_id": "editor.Transform2D",
                    "field_path": ["translation", "x"],
                    "value": 9.0,
                    "status": "active"
                }],
                "orphaned_component_overrides": []
            }
        },
        "entities": [
            {
                "id": "root_a", "local_id": "root_a", "name": "RootA",
                "components": [
                    {"type_id": "editor.Name", "values": {"name": "RootA"}},
                    {"type_id": "editor.Transform2D", "values": {
                        "translation": {"x": 10.0, "y": 0.0}, "rotation": 0.0,
                        "scale": {"x": 1.0, "y": 1.0}}},
                    {"type_id": "editor.Sprite2D", "values": {
                        "asset": "", "anchor": "Center",
                        "color": {"r": 1.0, "g": 0.0, "b": 0.0, "a": 1.0}}},
                    {"type_id": "editor.Visible", "values": {"visible": true}}
                ]
            },
            {
                "id": "hand_a", "local_id": "hand_a", "name": "Hand", "parent": "root_a",
                "components": [
                    {"type_id": "editor.Name", "values": {"name": "Hand"}},
                    {"type_id": "editor.Transform2D", "values": {
                        "translation": {"x": 12.0, "y": 2.0}, "rotation": 0.0,
                        "scale": {"x": 1.0, "y": 1.0}}},
                    {"type_id": "editor.Sprite2D", "values": {
                        "asset": "", "anchor": "Center",
                        "color": {"r": 0.0, "g": 1.0, "b": 0.0, "a": 1.0}}},
                    {"type_id": "editor.Visible", "values": {"visible": false}}
                ]
            },
            {
                "id": "root_b", "local_id": "root_b", "name": "RootB",
                "components": [
                    {"type_id": "editor.Name", "values": {"name": "RootB"}},
                    {"type_id": "editor.Transform2D", "values": {
                        "translation": {"x": -10.0, "y": 0.0}, "rotation": 0.0,
                        "scale": {"x": 1.0, "y": 1.0}}},
                    {"type_id": "editor.Sprite2D", "values": {
                        "asset": "", "anchor": "Center",
                        "color": {"r": 0.0, "b": 1.0, "g": 0.0, "a": 1.0}}},
                    {"type_id": "editor.Visible", "values": {"visible": true}}
                ]
            },
            {
                "id": "hand_b", "local_id": "hand_b", "name": "Hand", "parent": "root_b",
                "components": [
                    {"type_id": "editor.Name", "values": {"name": "Hand"}},
                    {"type_id": "editor.Transform2D", "values": {
                        "translation": {"x": -12.0, "y": 2.0}, "rotation": 0.0,
                        "scale": {"x": 1.0, "y": 1.0}}},
                    {"type_id": "editor.Sprite2D", "values": {
                        "asset": "", "anchor": "Center", "clip": "run",
                        "color": {"r": 1.0, "g": 1.0, "b": 0.0, "a": 1.0}}},
                    {"type_id": "editor.Visible", "values": {"visible": true}}
                ]
            }
        ]
    })
}

/// origin id -> (parent origin id, hidden, name)
type RouteSnapshot = BTreeMap<String, (Option<String>, bool, String)>;

fn collect_route(world: &World) -> RouteSnapshot {
    let mut snapshot = RouteSnapshot::new();
    for entity in world.iter_entities() {
        let id = entity.id();
        let Some(origin) = world.get::<OriginId>(id).map(|o| o.0.clone()) else {
            continue;
        };
        let parent = world
            .get::<ChildOf>(id)
            .and_then(|child_of| world.get::<OriginId>(child_of.0).map(|o| o.0.clone()));
        let hidden = world.get::<Visibility>(id) == Some(&Visibility::Hidden);
        let name = world
            .get::<Name>(id)
            .map(|n| n.as_str().to_string())
            .unwrap_or_default();
        snapshot.insert(origin, (parent, hidden, name));
    }
    snapshot
}

fn expected_route() -> RouteSnapshot {
    RouteSnapshot::from([
        ("root_a".to_string(), (None, false, "RootA".to_string())),
        (
            "hand_a".to_string(),
            (Some("root_a".to_string()), true, "Hand".to_string()),
        ),
        ("root_b".to_string(), (None, false, "RootB".to_string())),
        (
            "hand_b".to_string(),
            (Some("root_b".to_string()), false, "Hand".to_string()),
        ),
    ])
}

/// TASK-814 AC1/AC4: the same scene yields the same origin ids,
/// parent links and hidden state through harness spawn, the Play
/// window construction (loader + native sprite projection) and
/// the headless player construction (`HeadlessRunner`, the exact
/// construction `play-scene` runs). Homonym children stay under
/// their own roots; the hidden hand stays hidden everywhere.
#[test]
fn same_identity_links_and_hidden_state_on_all_three_routes() {
    let scene = parity_scene_json();
    let doc = scene_asset_from_editor_scene_json(&scene, "scenes/parity.scene.json");
    let expected = expected_route();

    // Conversion preserves structure and data (nothing emptied).
    assert_eq!(
        doc.relationships.len(),
        2,
        "both parents convert to Child links"
    );
    assert_eq!(doc.layers.len(), 1, "the scene-instance layer is preserved");
    assert!(doc.extension_data.contains_key("rig_studio"));
    assert!(
        doc.extension_data.contains_key("instances"),
        "placed instance preserved verbatim"
    );
    assert!(doc.extension_data.contains_key("animation_clips"));

    // Route 1 — harness loader over a bare World.
    let mut harness_world = World::new();
    let report = spawn_scene_asset(&mut harness_world, &doc);
    assert_eq!(report.entity_count, 4);
    assert_eq!(report.child_relationship_count, 2);
    assert_eq!(report.dangling_relationship_count, 0);
    assert_eq!(report.hidden_entity_count, 1);
    assert_eq!(
        collect_route(&harness_world),
        expected,
        "harness route: identity, links and hidden state"
    );

    // Route 2 — Play window: observed loader spawn + native
    // sprite projection (PlayMode::Playing resources come from
    // the projection itself; AssetPlugin provides Assets<Image>).
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(AssetPlugin::default());
    // `project_window_sprites` scopes `Assets<Image>` (the Play app
    // registers it through its full render setup; here the empty
    // store is enough — sprites are color-only fixtures).
    app.world_mut()
        .insert_resource(bevy::asset::Assets::<Image>::default());
    let mut observed: Vec<Entity> = Vec::new();
    let play_report = spawn_scene_asset_observed(app.world_mut(), &doc, |id| observed.push(id));
    assert_eq!(play_report.child_relationship_count, 2);
    editor_bevy::preview_runtime::project_window_sprites(app.world_mut(), &doc, &observed);
    assert_eq!(
        collect_route(app.world()),
        expected,
        "Play route: projection keeps identity, links and hidden state"
    );
    let stable_ids: BTreeSet<String> = app
        .world()
        .iter_entities()
        .filter_map(|e| {
            app.world()
                .get::<SceneStableId>(e.id())
                .map(|s| s.0.clone())
        })
        .collect();
    assert_eq!(
        stable_ids,
        BTreeSet::from([
            "root_a".to_string(),
            "hand_a".to_string(),
            "root_b".to_string(),
            "hand_b".to_string()
        ]),
        "Play carries the same origin identity as SceneStableId"
    );

    // Route 3 — player construction: HeadlessRunner over the
    // converted document (the `play-scene` product path).
    let assets = BTreeMap::from([(doc.logical_path.clone(), doc.clone())]);
    let runner = HeadlessRunner::new(&assets);
    assert_eq!(
        collect_route(runner.world()),
        expected,
        "player route: identity, links and hidden state"
    );

    // Pre-conversion audit (AC4): per-field losses are named
    // before conversion — instance composition and rig execution
    // are classified, the two real parent links are not losses.
    let losses = audit_editor_scene_json_losses(&scene);
    let fields: BTreeSet<&str> = losses.iter().map(|l| l.field.as_str()).collect();
    assert!(
        fields.contains("instances[inst_1]"),
        "instance loss named: {losses:?}"
    );
    assert!(fields.contains("rig_studio"), "rig loss named: {losses:?}");
    assert!(
        fields.contains("layers.scene_instance:Actors"),
        "layer loss named: {losses:?}"
    );
    assert!(
        !fields
            .iter()
            .any(|f| f.contains("hand_a") || f.contains("hand_b")),
        "converted parent links are carried, not losses: {losses:?}"
    );
}

/// TASK-814 AC4: a partial override (one field) keeps the
/// inherited values and the inherited layer. Composition through
/// the existing preview `effective_values` (consumed, not
/// modified) patches `translation.x` only; `translation.y` and
/// the asset's scene-instance layer survive untouched.
#[test]
fn partial_override_preserves_inherited_layer_and_fields() {
    use editor_model::scene_asset::LevelLayer;
    use editor_model::scene_instance::{ComponentOverride, ComponentOverrideStatus, SceneInstance};

    let asset: SceneAssetDocument = serde_json::from_str(
        r#"{
            "asset_id": "hero",
            "logical_path": "actors/hero",
            "role": "actor",
            "version": 2,
            "metadata": {},
            "entities": [{
                "local_id": "hero_root",
                "local_path": "hero_root",
                "name": "Hero",
                "components": [
                    {"type_id": "editor.Name", "values": {"name": "Hero"}},
                    {"type_id": "editor.Transform2D", "values": {
                        "translation": {"x": 1.0, "y": 2.0}, "rotation": 0.0,
                        "scale": {"x": 1.0, "y": 1.0}}}
                ],
                "extension_data": {}
            }],
            "relationships": [],
            "exposed_properties": [],
            "layers": [{
                "kind": "scene_instance",
                "id": "layer-actors",
                "name": "Actors",
                "layer_kind": "actors",
                "order": 0,
                "instances": [{
                    "instance_id": "inst_layer1",
                    "asset_ref": "actors/hero",
                    "asset_version_seen": 2,
                    "id_map": {"hero_root": "inst_layer1_hero_root"}
                }]
            }],
            "extension_data": {}
        }"#,
    )
    .unwrap();

    let instance = SceneInstance {
        instance_id: editor_model::ids::StableId::new("inst_1"),
        asset_ref: editor_model::scene_asset::AssetReference::new("actors/hero"),
        asset_version_seen: 2,
        id_map: BTreeMap::from([(
            editor_model::ids::SceneAssetLocalId::new("hero_root"),
            editor_model::ids::StableId::new("inst_1_hero_root"),
        )]),
        instance_components: vec![],
        component_overrides: vec![ComponentOverride {
            target_local_id: editor_model::ids::SceneAssetLocalId::new("hero_root"),
            component_type_id: editor_model::schema::ComponentTypeId::new("editor.Transform2D"),
            field_path: vec!["translation".to_string(), "x".to_string()],
            value: json!(9.0),
            status: ComponentOverrideStatus::Active,
        }],
        orphaned_component_overrides: vec![],
    };

    let mut mint_counter = 0u32;
    let mut mint = || {
        mint_counter += 1;
        editor_model::ids::StableId::new(format!("minted_{mint_counter}"))
    };
    let resolved =
        editor_bevy::scene_instance_overrides::effective_values(&asset, &instance, &mut mint)
            .expect("partial override resolves");

    assert!(resolved.unresolved.is_empty(), "no unresolved overrides");
    let hero = resolved
        .entities
        .get(&editor_model::ids::SceneAssetLocalId::new("hero_root"))
        .expect("hero entity resolves");
    let transform: &ComponentInstance = hero
        .components
        .iter()
        .find(|c| c.type_id.as_str() == "editor.Transform2D")
        .expect("transform component");
    assert_eq!(
        transform.values["translation"]["x"],
        json!(9.0),
        "overridden field applied"
    );
    assert_eq!(
        transform.values["translation"]["y"],
        json!(2.0),
        "partial adjustment keeps the inherited field"
    );

    // The inherited layer is untouched by composition: the asset
    // still declares its scene-instance layer with its instance.
    assert_eq!(asset.layers.len(), 1);
    match &asset.layers[0] {
        LevelLayer::SceneInstance(layer) => {
            assert_eq!(layer.name, "Actors");
            assert_eq!(
                layer.instances.len(),
                1,
                "inherited layer keeps its placed instance"
            );
        }
        other => panic!("expected scene-instance layer, got {other:?}"),
    }
}
