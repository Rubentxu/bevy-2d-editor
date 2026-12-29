//! TASK-181: focal tests for context lenses over scene documents.
//!
//! A large synthetic-but-realistic scene is generated in memory
//! (540 decorative sprite entities with authoring payload, 60
//! gameplay actors, hierarchy, animation clips and one placed
//! instance). The focal assertions are AC1: a filtered gameplay
//! query returns exactly the matching subset (no leakage), the
//! serialized lens response is far smaller than the full snapshot,
//! and every returned reference resolves against the source
//! document. The remaining lenses and the inventory coherence are
//! covered over the same fixture, plus a dirty document for the
//! debug diagnostics.

use std::collections::BTreeMap;

use editor_model::animation_clip::{AnimationClip, AnimationMarker, AtlasRect};
use editor_model::ids::{LocalId, SceneAssetLocalId, StableId};
use editor_model::scene_asset::AssetReference;
use editor_model::scene_instance::{ComponentOverride, ComponentOverrideStatus, SceneInstance};
use editor_model::schema::ComponentTypeId;
use editor_model::{ComponentInstance, Entity, SceneDocument};
use editor_protocol::lenses::{LENS_DESCRIPTORS, LensKind, LensQuery, query_lens, resolve_item};
use editor_protocol::{CAPABILITIES, CapabilityStatus};
use serde_json::{Value, json};

fn comp(type_id: &str, values: Value) -> ComponentInstance {
    ComponentInstance {
        type_id: editor_model::schema::ComponentTypeId::new(type_id),
        values,
    }
}

fn entity(
    id: &str,
    name: &str,
    parent: Option<&str>,
    components: Vec<ComponentInstance>,
) -> Entity {
    Entity {
        id: StableId::new(id),
        local_id: LocalId::new(id),
        name: name.to_string(),
        parent: parent.map(StableId::new),
        components,
        extension_data: BTreeMap::new(),
    }
}

fn transform(x: f32, y: f32) -> ComponentInstance {
    comp(
        "editor.Transform2D",
        json!({ "translation": { "x": x, "y": y }, "rotation": 0.0 }),
    )
}

/// 540 decorative tiles + 60 gameplay actors + hierarchy root +
/// 2 animation clips + 1 placed instance. Actor 0 is the hero and
/// parents under the root together with actor 1.
fn large_scene() -> SceneDocument {
    let mut entities = Vec::new();
    for i in 0..540usize {
        let mut tile = entity(
            &format!("ent_deco_{i}"),
            &format!("DecoTile{i}"),
            None,
            vec![
                comp(
                    "editor.Sprite2D",
                    json!({
                        "asset": format!("assets/tiles/tile_{}.png", i % 24),
                        "color": { "r": 0.5, "g": 0.5, "b": 0.5, "a": 1.0 },
                        "anchor": "Center",
                        "flavor_text": "x".repeat(48),
                    }),
                ),
                transform((i % 36) as f32 * 32.0, (i / 36) as f32 * 32.0),
            ],
        );
        tile.extension_data
            .insert("authoring_note".to_string(), json!("x".repeat(64)));
        entities.push(tile);
    }
    entities.push(entity(
        "ent_root_world",
        "WorldRoot",
        None,
        vec![transform(0.0, 0.0)],
    ));
    for i in 0..60usize {
        let id = format!("ent_actor_{i}");
        let name = if i == 0 {
            "Hero".to_string()
        } else {
            format!("Actor{i}")
        };
        let parent = if i < 2 { Some("ent_root_world") } else { None };
        let mut components = vec![
            comp(
                "game.Health",
                json!({ "current": 10 + i, "max": 100, "regen_per_sec": 0.5 }),
            ),
            transform(i as f32 * 16.0, 32.0),
        ];
        if i == 0 {
            components.push(comp("game.Player", json!({ "speed": 240.0 })));
        }
        if i % 6 == 0 {
            components.push(comp(
                "game.EnemyPatrol",
                json!({ "range": 120.0, "direction": 1.0 }),
            ));
        }
        if i < 5 {
            components.push(comp(
                "editor.Sprite2D",
                json!({
                    "asset": "assets/actors/actor.png",
                    "clip": if i % 2 == 0 { "idle" } else { "walk" },
                    "material_preset": "Flash",
                }),
            ));
        }
        entities.push(entity(&id, &name, parent, components));
    }

    let mut doc = SceneDocument {
        version: "0.1".to_string(),
        scene_id: "scene-large".to_string(),
        name: "Large Lens Scene".to_string(),
        entities,
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    };
    doc.set_animation_clips(vec![
        AnimationClip {
            name: "idle".to_string(),
            atlas: "assets/actors/actor.png".to_string(),
            frames: (0..4)
                .map(|i| AtlasRect {
                    x: i * 32,
                    y: 0,
                    w: 32,
                    h: 32,
                })
                .collect(),
            frame_duration_ms: 120,
            loop_: true,
            markers: vec![AnimationMarker {
                name: "step".to_string(),
                elapsed_ms: 240,
            }],
        },
        AnimationClip {
            name: "walk".to_string(),
            atlas: String::new(),
            frames: (0..6)
                .map(|i| AtlasRect {
                    x: i * 32,
                    y: 32,
                    w: 32,
                    h: 32,
                })
                .collect(),
            frame_duration_ms: 90,
            loop_: true,
            markers: Vec::new(),
        },
    ]);
    doc.instances.insert(
        StableId::new("inst_level_01"),
        SceneInstance {
            instance_id: StableId::new("inst_level_01"),
            asset_ref: AssetReference::new("levels/level_01"),
            asset_version_seen: 3,
            id_map: BTreeMap::new(),
            instance_components: vec![transform(512.0, 0.0)],
            component_overrides: Vec::new(),
            orphaned_component_overrides: Vec::new(),
        },
    );
    doc
}

#[test]
fn gameplay_focal_query_subset_size_and_refs() {
    let doc = large_scene();
    let result = query_lens(
        &doc,
        LensKind::Gameplay,
        &LensQuery {
            component_type: Some("game.Health".to_string()),
            limit: 100,
            ..LensQuery::default()
        },
    );

    // (a) Exact subset: the 60 actors, no decorative leakage.
    assert_eq!(result.total, 60);
    assert_eq!(result.items.len(), 60);
    let returned: Vec<&str> = result
        .items
        .iter()
        .map(|item| item.entity_id.as_deref().unwrap())
        .collect();
    let expected: Vec<String> = (0..60).map(|i| format!("ent_actor_{i}")).collect();
    assert_eq!(
        returned,
        expected.iter().map(String::as_str).collect::<Vec<_>>()
    );
    for item in &result.items {
        assert!(
            item.component_type_ids
                .contains(&editor_model::schema::ComponentTypeId::new("game.Health")),
            "gameplay item must carry game.Health: {item:?}"
        );
        assert!(
            item.component_type_ids
                .iter()
                .all(|t| t.starts_with("game.") || t == "editor.Transform2D"),
            "gameplay projection leaked a foreign component: {item:?}"
        );
        assert!(
            !item.entity_name.as_deref().unwrap().starts_with("DecoTile"),
            "decorative entity leaked into gameplay lens: {item:?}"
        );
    }

    // (b) Size: lens response vs full snapshot, measured and reported.
    let snapshot_bytes = serde_json::to_vec(&doc).unwrap().len();
    let lens_bytes = serde_json::to_vec(&result).unwrap().len();
    let reduction_pct = 100.0 * (1.0 - lens_bytes as f64 / snapshot_bytes as f64);
    eprintln!(
        "TASK-181 gameplay lens: snapshot={snapshot_bytes} bytes, \
         lens={lens_bytes} bytes, reduction={reduction_pct:.1}% \
         (items=60, entities={})",
        doc.entities.len()
    );
    assert!(
        lens_bytes * 100 < snapshot_bytes * 30,
        "lens response must be at least 70% smaller than the snapshot: \
         lens={lens_bytes} snapshot={snapshot_bytes}"
    );

    // (c) Every reference resolves against the source document.
    assert!(
        result.items.iter().all(|item| resolve_item(&doc, item)),
        "every gameplay ref_path must resolve against the source document"
    );
}

#[test]
fn gameplay_pagination_and_filters() {
    let doc = large_scene();

    let page = query_lens(
        &doc,
        LensKind::Gameplay,
        &LensQuery {
            limit: 10,
            ..LensQuery::default()
        },
    );
    assert_eq!(page.total, 60);
    assert_eq!(page.items.len(), 10);
    assert_eq!(page.next_offset, Some(10));

    let tail = query_lens(
        &doc,
        LensKind::Gameplay,
        &LensQuery {
            offset: 50,
            limit: 100,
            ..LensQuery::default()
        },
    );
    assert_eq!(tail.items.len(), 10);
    assert_eq!(tail.next_offset, None);

    // Case-insensitive name filter isolates the hero.
    let hero = query_lens(
        &doc,
        LensKind::Gameplay,
        &LensQuery {
            name_contains: Some("HERO".to_string()),
            ..LensQuery::default()
        },
    );
    assert_eq!(hero.total, 1);
    assert_eq!(hero.items[0].entity_name.as_deref(), Some("Hero"));

    // Unknown component type matches nothing.
    let none = query_lens(
        &doc,
        LensKind::Gameplay,
        &LensQuery {
            component_type: Some("game.Nope".to_string()),
            ..LensQuery::default()
        },
    );
    assert_eq!(none.total, 0);
    assert!(none.items.is_empty());
}

#[test]
fn animation_level_visual_testing_delivery_projections() {
    let doc = large_scene();

    // Animation: 2 clips + 5 sprite bindings; component filter
    // drops the clip definitions.
    let animation = query_lens(&doc, LensKind::Animation, &LensQuery::default());
    assert_eq!(animation.total, 7);
    let clip_items: Vec<_> = animation
        .items
        .iter()
        .filter(|item| item.kind == "clip")
        .collect();
    assert_eq!(clip_items.len(), 2);
    assert_eq!(clip_items[0].detail["frame_count"], 4);
    assert_eq!(clip_items[0].detail["markers"][0], "step");
    let bindings_only = query_lens(
        &doc,
        LensKind::Animation,
        &LensQuery {
            component_type: Some("editor.Sprite2D".to_string()),
            limit: 100,
            ..LensQuery::default()
        },
    );
    assert_eq!(bindings_only.total, 5);
    assert!(animation.items.iter().all(|item| resolve_item(&doc, item)));

    // Level: hierarchy root + 2 parented actors + 1 instance.
    let level = query_lens(&doc, LensKind::Level, &LensQuery::default());
    assert_eq!(level.total, 4);
    let depths: Vec<Value> = level
        .items
        .iter()
        .filter(|item| item.kind == "entity")
        .map(|item| item.detail["depth"].clone())
        .collect();
    assert!(depths.contains(&json!(0)) && depths.contains(&json!(1)));
    let instance = level
        .items
        .iter()
        .find(|item| item.kind == "instance")
        .expect("placed instance projected");
    assert_eq!(instance.detail["asset_ref"], "levels/level_01");
    assert!(
        level
            .notes
            .iter()
            .any(|n| n.contains("NOT_RUN: spawns/zones"))
    );
    assert!(level.items.iter().all(|item| resolve_item(&doc, item)));

    // Visual: every sprite entity (540 tiles + 5 actors).
    let visual = query_lens(
        &doc,
        LensKind::Visual,
        &LensQuery {
            limit: 100,
            ..LensQuery::default()
        },
    );
    assert_eq!(visual.total, 545);
    assert_eq!(visual.items.len(), 100);
    assert_eq!(visual.next_offset, Some(100));
    assert!(visual.notes.iter().any(|n| n.contains("NOT_RUN: camera")));
    let hero_visual = query_lens(
        &doc,
        LensKind::Visual,
        &LensQuery {
            name_contains: Some("Hero".to_string()),
            ..LensQuery::default()
        },
    );
    assert_eq!(hero_visual.total, 1);
    assert_eq!(hero_visual.items[0].detail["material_preset"], "Flash");

    // Testing: all named entities with component state.
    let testing = query_lens(
        &doc,
        LensKind::Testing,
        &LensQuery {
            name_contains: Some("Hero".to_string()),
            ..LensQuery::default()
        },
    );
    assert_eq!(testing.total, 1);
    assert!(
        testing.items[0]
            .component_type_ids
            .contains(&editor_model::schema::ComponentTypeId::new("game.Player"))
    );

    // Delivery: exactly the available inventory entries, paginated
    // through the same bound.
    let available = CAPABILITIES
        .iter()
        .filter(|entry| entry.status == CapabilityStatus::Available)
        .count();
    let delivery = query_lens(
        &doc,
        LensKind::Delivery,
        &LensQuery {
            limit: 100,
            ..LensQuery::default()
        },
    );
    assert_eq!(delivery.total, available);
    assert!(
        delivery.items.iter().all(|item| resolve_item(&doc, item)),
        "delivery refs must resolve against the inventory"
    );
    let lens_caps = query_lens(
        &doc,
        LensKind::Delivery,
        &LensQuery {
            name_contains: Some("editor-lens".to_string()),
            ..LensQuery::default()
        },
    );
    assert_eq!(lens_caps.total, 2);
}

#[test]
fn debug_lens_reports_document_diagnostics() {
    // Clean large scene: no diagnostics, but the harness-event
    // limit is still declared.
    let clean = large_scene();
    let clean_debug = query_lens(&clean, LensKind::Debug, &LensQuery::default());
    assert_eq!(clean_debug.total, 0);
    assert!(
        clean_debug.notes.iter().any(|n| n.contains(
            "runtime causal events from the TASK-178 harness log are queried over the persistent SDK runtime session (runtime.events"
        ))
    );

    // Dirty document: orphan parent, duplicate name, dangling clip,
    // orphaned instance override.
    let mut doc = SceneDocument {
        version: "0.1".to_string(),
        scene_id: "dirty".to_string(),
        name: "Dirty".to_string(),
        entities: vec![
            entity(
                "ent_a",
                "Twin",
                Some("ent_missing"),
                vec![comp(
                    "editor.Sprite2D",
                    json!({ "asset": "a.png", "clip": "ghost" }),
                )],
            ),
            entity("ent_b", "Twin", None, vec![transform(0.0, 0.0)]),
        ],
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    };
    doc.instances.insert(
        StableId::new("inst_dirty"),
        SceneInstance {
            instance_id: StableId::new("inst_dirty"),
            asset_ref: AssetReference::new("levels/level_01"),
            asset_version_seen: 1,
            id_map: BTreeMap::new(),
            instance_components: Vec::new(),
            component_overrides: Vec::new(),
            orphaned_component_overrides: vec![ComponentOverride {
                target_local_id: SceneAssetLocalId::new("gone"),
                component_type_id: ComponentTypeId::new("editor.Transform2D"),
                field_path: vec!["translation".to_string()],
                value: json!(1),
                status: ComponentOverrideStatus::Orphaned,
            }],
        },
    );

    let debug = query_lens(
        &doc,
        LensKind::Debug,
        &LensQuery {
            limit: 100,
            ..LensQuery::default()
        },
    );
    let kinds: Vec<&str> = debug
        .items
        .iter()
        .map(|item| item.detail["diagnostic"].as_str().unwrap())
        .collect();
    for expected in [
        "orphan_parent",
        "duplicate_name",
        "dangling_clip",
        "orphaned_instance_overrides",
    ] {
        assert!(
            kinds.contains(&expected),
            "missing diagnostic {expected}: {kinds:?}"
        );
    }
    assert_eq!(debug.total, 5); // duplicate_name fires once per twin
    assert!(debug.items.iter().all(|item| resolve_item(&doc, item)));
}

#[test]
fn lens_descriptors_coherent_with_inventory() {
    assert_eq!(LENS_DESCRIPTORS.len(), LensKind::ALL.len());
    for (index, kind) in LensKind::ALL.iter().enumerate() {
        assert_eq!(LENS_DESCRIPTORS[index].lens, *kind);
    }
    for id in ["editor-lens.list", "editor-lens.query"] {
        let entry = CAPABILITIES
            .iter()
            .find(|entry| entry.id == id)
            .unwrap_or_else(|| panic!("inventory must register {id}"));
        assert_eq!(entry.api, "editor-lens");
        assert_eq!(entry.status, CapabilityStatus::Available);
        assert_eq!(entry.adapter, "editor-application");
    }
}
