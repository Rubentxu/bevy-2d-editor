//! TASK-37 golden corpus: editor ↔ BSN round-trip semantics.
//!
//! Covers AC1 (SceneAsset with entities/components incl. unknown
//! types, overrides, relationships — compared semantically), AC2
//! (every lossy/asymmetric conversion proven by a case; field map in
//! `bsn_ir` module docs) and AC3 (unknown components/fields are
//! preserved by opaque passthrough, never silently dropped).
//!
//! Semantic comparison is parsed equality on the meaningful fields
//! (entities keyed by `local_id`, normalized component values with
//! numbers compared numerically, `Child` edges, `extension_data`) —
//! never byte equality of `.bsn` text or JSON.

use std::collections::{BTreeMap, BTreeSet};

use editor_bevy::bsn_export::{bsn_text_from_ir, export_to_bsn_text};
use editor_bevy::bsn_import::{BsnImportError, parse_bsn_text, scene_asset_from_bsn_ir};
use editor_bevy::bsn_ir::{
    BsnIr, BsnIrNode, BsnIrRelationship, BsnPatch, BsnPatchOp, NodeKind, bsn_ir_from_scene_asset,
};
use editor_bevy::scene_asset::{
    ExposedProperty, LevelLayer, RelationshipKind, SceneAssetDocument, SceneAssetEntity,
    SceneAssetMetadata, SceneAssetRelationship, SceneAssetRole, SceneInstanceLayer,
};
use editor_model::ComponentInstance;
use editor_model::ids::{LayerId, SceneAssetLocalId};
use editor_model::scene_asset::SceneInstanceLayerKind;
use editor_model::scene_instance::{ComponentOverride, ComponentOverrideStatus, SceneInstance};
use serde_json::{Value, json};

fn lid(id: &str) -> SceneAssetLocalId {
    SceneAssetLocalId::new(id)
}

fn comp(type_id: &str, values: Value) -> ComponentInstance {
    ComponentInstance {
        type_id: editor_bevy::schema::ComponentTypeId::new(type_id),
        values,
    }
}

fn ent(id: &str, components: Vec<ComponentInstance>) -> SceneAssetEntity {
    SceneAssetEntity {
        local_id: lid(id),
        local_path: format!("root/{id}"),
        name: id.to_string(),
        components,
        extension_data: BTreeMap::new(),
    }
}

fn ent_ext(
    id: &str,
    components: Vec<ComponentInstance>,
    extension_data: BTreeMap<String, Value>,
) -> SceneAssetEntity {
    SceneAssetEntity {
        extension_data,
        ..ent(id, components)
    }
}

fn child(from: &str, to: &str) -> SceneAssetRelationship {
    SceneAssetRelationship {
        from_local_id: lid(from),
        to_local_id: lid(to),
        kind: RelationshipKind::Child,
        field_path: None,
    }
}

fn base_doc(
    entities: Vec<SceneAssetEntity>,
    relationships: Vec<SceneAssetRelationship>,
) -> SceneAssetDocument {
    SceneAssetDocument {
        asset_id: "asset-37".to_string(),
        logical_path: "actors/hero".to_string(),
        role: SceneAssetRole::Actor,
        version: 7,
        entities,
        relationships,
        exposed_properties: vec![],
        metadata: SceneAssetMetadata::default(),
        layers: vec![],
        extension_data: BTreeMap::new(),
    }
}

/// Full text round-trip: editor → `.bsn` text → editor document.
fn roundtrip_text(doc: &SceneAssetDocument) -> (String, SceneAssetDocument) {
    let text = export_to_bsn_text(doc).expect("BSN export must succeed");
    let ir = parse_bsn_text(&text).expect("exported .bsn text must re-parse");
    (text, scene_asset_from_bsn_ir(ir))
}

// ─── Semantic comparison helper ─────────────────────────────────────

/// Canonicalize a JSON value for semantic comparison: numbers via
/// `f64` (so `10` and `10.0` compare equal), containers recursed.
fn normalize(v: &Value) -> Value {
    match v {
        Value::Number(n) => match n.as_f64() {
            Some(f) => json!(f),
            None => v.clone(),
        },
        Value::Array(items) => Value::Array(items.iter().map(normalize).collect()),
        Value::Object(obj) => Value::Object(
            obj.iter()
                .map(|(k, val)| (k.clone(), normalize(val)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn normalize_map(map: &BTreeMap<String, Value>) -> BTreeMap<String, Value> {
    map.iter().map(|(k, v)| (k.clone(), normalize(v))).collect()
}

#[derive(Debug, PartialEq)]
struct EntitySem {
    components: BTreeMap<String, Value>,
    extension_data: BTreeMap<String, Value>,
}

/// The meaningful, comparable projection of a document: entities by
/// `local_id` (components + extension data), `Child` edges, and
/// document-level `extension_data`. Identity fields that BSN drops
/// by design (see lossy cases) are excluded here and asserted
/// separately.
fn semantic(
    doc: &SceneAssetDocument,
) -> (
    BTreeMap<String, EntitySem>,
    BTreeSet<(String, String)>,
    BTreeMap<String, Value>,
) {
    let entities = doc
        .entities
        .iter()
        .map(|e| {
            (
                e.local_id.0.clone(),
                EntitySem {
                    components: normalize_map(
                        &e.components
                            .iter()
                            .map(|c| (c.type_id.as_str().to_string(), c.values.clone()))
                            .collect(),
                    ),
                    extension_data: normalize_map(&e.extension_data),
                },
            )
        })
        .collect();
    let edges = doc
        .relationships
        .iter()
        .filter(|r| matches!(r.kind, RelationshipKind::Child))
        .map(|r| (r.from_local_id.0.clone(), r.to_local_id.0.clone()))
        .collect();
    (entities, edges, normalize_map(&doc.extension_data))
}

fn assert_semantically_equal(expected: &SceneAssetDocument, actual: &SceneAssetDocument) {
    assert_eq!(
        semantic(expected),
        semantic(actual),
        "BSN round-trip changed semantics\nexpected: {:#?}\nactual:   {:#?}",
        semantic(expected).0.keys().collect::<Vec<_>>(),
        semantic(actual).0.keys().collect::<Vec<_>>()
    );
}

fn entity<'a>(doc: &'a SceneAssetDocument, id: &str) -> &'a SceneAssetEntity {
    doc.entities
        .iter()
        .find(|e| e.local_id.0 == id)
        .unwrap_or_else(|| {
            panic!(
                "entity {id} missing from {:?}",
                doc.entities
                    .iter()
                    .map(|e| &e.local_id.0)
                    .collect::<Vec<_>>()
            )
        })
}

fn component<'a>(e: &'a SceneAssetEntity, type_id: &str) -> Option<&'a ComponentInstance> {
    e.components.iter().find(|c| c.type_id == type_id)
}

// ─── AC1 main case: full scene, unknown components, deep hierarchy ──

#[test]
fn corpus_full_scene_roundtrip_preserves_semantics() {
    let mut doc = base_doc(
        vec![
            ent_ext(
                "root",
                vec![
                    comp("editor.Name", json!({"name": "Hero"})),
                    comp(
                        "editor.Transform2D",
                        json!({"translation": {"x": 10.0, "y": 20.0}, "rotation": 0.5, "scale": {"x": 2.0, "y": 2.0}}),
                    ),
                    comp(
                        "editor.Sprite2D",
                        json!({"asset": "hero.png", "color": {"r": 1.0, "g": 0.5, "b": 0.0, "a": 1.0}, "anchor": "TopLeft"}),
                    ),
                    comp(
                        "game.Health",
                        json!({"hp": 100, "regen": {"rate": 2}, "tags": ["a", "b"], "note": null, "alive": true}),
                    ),
                    comp(
                        "mystery.Bar",
                        json!({"baz": "x", "nested": {"deep": [1, null, true, "s"]}, "count": -3, "ratio": 0.25}),
                    ),
                ],
                BTreeMap::from([(
                    "future_ent".to_string(),
                    json!({"since": 2, "flags": ["beta"]}),
                )]),
            ),
            ent_ext(
                "sword",
                vec![
                    comp("editor.Name", json!({"name": "Sword"})),
                    comp(
                        "editor.Transform2D",
                        json!({"translation": {"x": 1.0, "y": 2.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}),
                    ),
                ],
                BTreeMap::from([("future_ent".to_string(), json!(true))]),
            ),
            ent(
                "gem",
                vec![
                    comp("editor.Name", json!({"name": "Gem"})),
                    comp("mystery.GemLight", json!({"intensity": 3})),
                ],
            ),
        ],
        vec![child("root", "sword"), child("sword", "gem")],
    );
    doc.extension_data = BTreeMap::from([
        ("future_doc".to_string(), json!({"a": 1})),
        ("note".to_string(), json!("keep")),
    ]);

    // IR level: logical_path rides as asset_refs; depth-3 tree nested.
    let ir = bsn_ir_from_scene_asset(&doc);
    assert_eq!(ir.asset_refs, vec!["actors/hero".to_string()]);
    assert_eq!(ir.scene_root.identifier, "root");
    assert_eq!(ir.scene_root.children[0].identifier, "sword");
    assert_eq!(ir.scene_root.children[0].children[0].identifier, "gem");
    assert!(ir.scene_root.components.contains_key("mystery.Bar"));

    let (_text, back) = roundtrip_text(&doc);
    assert_semantically_equal(&doc, &back);

    // Reconstructed (not preserved) fields, per conversion map.
    assert_eq!(entity(&back, "root").name, "Hero");
    assert_eq!(entity(&back, "sword").local_path, "root/sword");
    assert_eq!(entity(&back, "gem").local_path, "root/sword/gem");
}

#[test]
fn corpus_unknown_component_non_object_values_passthrough() {
    let doc = base_doc(
        vec![
            ent(
                "root",
                vec![
                    comp("mystery.Str", json!("hello")),
                    comp("mystery.Num", json!(42)),
                    comp("mystery.Float", json!(2.5)),
                    comp("mystery.Arr", json!([1, "two", false, null])),
                    comp("mystery.Empty", json!({})),
                    comp("mystery.Flag", json!(true)),
                ],
            ),
            ent("child", vec![comp("editor.Name", json!({"name": "Kid"}))]),
        ],
        vec![child("root", "child")],
    );
    let (_text, back) = roundtrip_text(&doc);
    assert_semantically_equal(&doc, &back);
}

// ─── AC3: unknown fields preserved in editor formats ────────────────

#[test]
fn corpus_unknown_editor_fields_preserved_in_json_and_bsn() {
    let raw = r#"{
        "asset_id": "hero",
        "logical_path": "actors/hero",
        "role": "actor",
        "version": 1,
        "entities": [
            {
                "local_id": "root",
                "local_path": "root",
                "name": "Hero",
                "components": [
                    {"type_id": "mystery.Bar", "values": {"baz": "x"}}
                ],
                "future_ent": 42
            }
        ],
        "relationships": [],
        "metadata": {},
        "future_top_level": {"a": 1}
    }"#;
    let doc: SceneAssetDocument =
        serde_json::from_str(raw).expect("editor JSON with future fields must parse");
    assert_eq!(
        doc.extension_data.get("future_top_level"),
        Some(&json!({"a": 1}))
    );
    assert_eq!(
        entity(&doc, "root").extension_data.get("future_ent"),
        Some(&json!(42))
    );

    // Editor JSON re-export does not discard them.
    let reserialized = serde_json::to_string(&doc).unwrap();
    assert!(reserialized.contains("future_top_level"), "{reserialized}");
    assert!(reserialized.contains("future_ent"), "{reserialized}");

    // BSN text round-trip does not discard them either.
    let (_text, back) = roundtrip_text(&doc);
    assert_eq!(back.extension_data, doc.extension_data);
    assert_eq!(
        entity(&back, "root").extension_data,
        entity(&doc, "root").extension_data
    );
    assert_eq!(
        component(entity(&back, "root"), "mystery.Bar")
            .unwrap()
            .values,
        json!({"baz": "x"})
    );
}

// ─── AC2 lossy cases (each proves one documented limitation) ────────

#[test]
fn corpus_lossy_document_identity_and_overrides_dropped() {
    let mut doc = base_doc(
        vec![ent(
            "root",
            vec![comp("editor.Name", json!({"name": "Hero"}))],
        )],
        vec![],
    );
    doc.metadata = SceneAssetMetadata {
        tags: Some("hero".to_string()),
        created_at: Some("2026-01-01T00:00:00Z".to_string()),
        updated_at: None,
        notes: Some("n".to_string()),
    };
    doc.exposed_properties = vec![ExposedProperty {
        name: "hp".to_string(),
        target_local_id: lid("root"),
        field_path: vec!["game.Health".to_string(), "hp".to_string()],
        default_value: json!(100),
    }];
    doc.layers = vec![LevelLayer::SceneInstance(SceneInstanceLayer {
        id: LayerId::new("lyr_1"),
        name: "Enemies".to_string(),
        kind: SceneInstanceLayerKind::Actors,
        order: 0,
        instances: vec![SceneInstance {
            instance_components: vec![],
            instance_id: editor_model::StableId::new("inst-1"),
            asset_ref: editor_bevy::scene_asset::AssetReference("actors/enemy".into()),
            asset_version_seen: 3,
            id_map: BTreeMap::new(),
            component_overrides: vec![ComponentOverride {
                target_local_id: lid("root"),
                component_type_id: editor_model::schema::ComponentTypeId::new("game.Health"),
                field_path: vec!["hp".to_string()],
                value: json!(55),
                status: ComponentOverrideStatus::Active,
            }],
            orphaned_component_overrides: vec![],
        }],
    })];

    // IR level keeps only logical_path (as asset_refs).
    assert_eq!(
        bsn_ir_from_scene_asset(&doc).asset_refs,
        vec!["actors/hero".to_string()]
    );

    let (_text, back) = roundtrip_text(&doc);
    assert_eq!(back.asset_id, "");
    assert_eq!(back.logical_path, "");
    assert_eq!(back.role, SceneAssetRole::Fragment);
    assert_eq!(back.version, 1);
    assert_eq!(back.metadata, SceneAssetMetadata::default());
    assert!(back.exposed_properties.is_empty());
    assert!(
        back.layers.is_empty(),
        "layers/instances/overrides are not projected to BSN"
    );
}

#[test]
fn corpus_lossy_custom_relationships_orphans_and_field_path_dropped() {
    let mut holder_edge = child("root", "holder");
    holder_edge.kind = RelationshipKind::Custom("holder".to_string());
    holder_edge.field_path = Some(vec!["hand".to_string()]);
    let mut child_edge = child("root", "child");
    child_edge.field_path = Some(vec!["pocket".to_string()]);

    let doc = base_doc(
        vec![
            ent("root", vec![comp("editor.Name", json!({"name": "Root"}))]),
            ent("child", vec![comp("editor.Name", json!({"name": "Kid"}))]),
            ent("holder", vec![comp("editor.Name", json!({"name": "Box"}))]),
            ent(
                "orphan",
                vec![comp("editor.Name", json!({"name": "Alone"}))],
            ),
        ],
        vec![child_edge, holder_edge],
    );
    let (_text, back) = roundtrip_text(&doc);
    let ids: BTreeSet<&str> = back
        .entities
        .iter()
        .map(|e| e.local_id.0.as_str())
        .collect();
    assert_eq!(ids, BTreeSet::from(["root", "child"]));
    assert_eq!(back.relationships.len(), 1);
    assert_eq!(back.relationships[0].from_local_id.0, "root");
    assert_eq!(back.relationships[0].to_local_id.0, "child");
    assert_eq!(back.relationships[0].kind, RelationshipKind::Child);
    assert_eq!(back.relationships[0].field_path, None);
}

#[test]
fn corpus_lossy_editor_only_components_and_extra_fields_dropped() {
    let doc = base_doc(
        vec![ent(
            "root",
            vec![
                comp("editor.Name", json!({"name": "Hero", "extra": 9})),
                comp("editor.Visible", json!({"visible": false})),
                comp("editor.Locked", json!({"locked": true})),
                comp(
                    "editor.Transform2D",
                    json!({"translation": {"x": 1.0, "y": 2.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}, "skew": 3}),
                ),
                comp(
                    "editor.Sprite2D",
                    json!({"asset": "h.png", "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}, "anchor": "Center", "flip_x": true}),
                ),
            ],
        )],
        vec![],
    );
    let (_text, back) = roundtrip_text(&doc);
    let root = entity(&back, "root");
    assert_eq!(
        component(root, "editor.Name").unwrap().values,
        json!({"name": "Hero"})
    );
    assert!(component(root, "editor.Visible").is_none());
    assert!(component(root, "editor.Locked").is_none());
    let transform = component(root, "editor.Transform2D").unwrap();
    assert_eq!(
        normalize(&transform.values),
        normalize(
            &json!({"translation": {"x": 1.0, "y": 2.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}})
        )
    );
    let sprite = component(root, "editor.Sprite2D").unwrap();
    assert_eq!(
        normalize(&sprite.values),
        normalize(
            &json!({"asset": "h.png", "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}, "anchor": "Center"})
        )
    );
}

#[test]
fn corpus_anchor_center_default_unknown_offset_and_known_offsets() {
    let sprite = |anchor: &str| {
        comp(
            "editor.Sprite2D",
            json!({"asset": "h.png", "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}, "anchor": anchor}),
        )
    };
    let doc = base_doc(
        vec![
            ent("root", vec![sprite("Center")]),
            ent("child", vec![sprite("SomewhereElse")]),
            ent("grandchild", vec![sprite("BottomRight")]),
        ],
        vec![child("root", "child"), child("child", "grandchild")],
    );
    let (_text, back) = roundtrip_text(&doc);
    let anchor_of = |id: &str| {
        component(entity(&back, id), "editor.Sprite2D")
            .unwrap()
            .values
            .get("anchor")
            .and_then(Value::as_str)
            .unwrap()
            .to_string()
    };
    assert_eq!(anchor_of("root"), "Center");
    assert_eq!(
        anchor_of("child"),
        "Center",
        "unknown anchor string degrades to Center (documented loss)"
    );
    assert_eq!(anchor_of("grandchild"), "BottomRight");
}

#[test]
fn corpus_duplicate_component_type_last_wins_in_ir() {
    let doc = base_doc(
        vec![ent(
            "root",
            vec![
                comp("editor.Name", json!({"name": "first"})),
                comp("editor.Name", json!({"name": "second"})),
            ],
        )],
        vec![],
    );
    let ir = bsn_ir_from_scene_asset(&doc);
    assert_eq!(
        ir.scene_root.components.get("editor.Name"),
        Some(&json!({"name": "second"})),
        "duplicate type_id on one entity collapses in the IR map (documented loss)"
    );
    let (_text, back) = roundtrip_text(&doc);
    assert_eq!(entity(&back, "root").components.len(), 1);
}

#[test]
fn corpus_ir_text_limits_kind_preserved_refs_and_patches_dropped() {
    let ir = BsnIr {
        scene_root: BsnIrNode {
            identifier: "root".to_string(),
            components: BTreeMap::from([(editor_bevy::schema::ComponentTypeId::new("editor.Name"), json!({"name": "E"}))]),
            children: vec![BsnIrNode {
                identifier: "child".to_string(),
                components: BTreeMap::from([(editor_bevy::schema::ComponentTypeId::new("mystery.X"), json!({"a": 1}))]),
                children: vec![],
                relationships: vec![],
                kind: NodeKind::Plain,
                extension_data: BTreeMap::from([("ent_future".to_string(), json!(2))]),
            }],
            relationships: vec![BsnIrRelationship {
                kind: "child".to_string(),
                target_identifier: "child".to_string(),
            }],
            kind: NodeKind::SceneComponent(editor_bevy::schema::ComponentTypeId::new("game.Enemy")),
            extension_data: BTreeMap::new(),
        },
        asset_refs: vec!["x/y".to_string()],
        patches: vec![BsnPatch {
            target_identifier: "child".to_string(),
            op: BsnPatchOp::Replace,
            value: json!({"a": 9}),
        }],
        extension_data: BTreeMap::from([("doc_future".to_string(), json!(1))]),
    };

    // IR JSON serde round-trip is exact (editor-format carrier).
    let json_text = serde_json::to_string(&ir).unwrap();
    let parsed_ir: BsnIr = serde_json::from_str(&json_text).unwrap();
    assert_eq!(parsed_ir, ir);

    // Text round-trip: kind + components + extension survive;
    // asset_refs/patches have no text representation and drop.
    let text = bsn_text_from_ir(&ir);
    let back_ir = parse_bsn_text(&text).expect("hand-built IR text must re-parse");
    assert_eq!(
        back_ir.scene_root.kind,
        NodeKind::SceneComponent(editor_bevy::schema::ComponentTypeId::new("game.Enemy"))
    );
    assert_eq!(back_ir.scene_root.children[0].identifier, "child");
    assert_eq!(back_ir.extension_data, ir.extension_data);
    assert_eq!(
        back_ir.scene_root.children[0].extension_data,
        ir.scene_root.children[0].extension_data
    );
    assert!(
        back_ir.asset_refs.is_empty(),
        "asset_refs are not representable in .bsn text"
    );
    assert!(
        back_ir.patches.is_empty(),
        "patches are not representable in .bsn text"
    );
}

// ─── Parser robustness for externally authored .bsn ─────────────────

#[test]
fn corpus_external_bsn_text_imports_with_comments_and_bevy_calls() {
    let text = r#"// authored elsewhere
bsn!{
#hero
@game.Enemy
    Name("Hero")
    Transform { translation: Vec2::new(3, 4), rotation: 0.25, scale: Vec2::new(1, 1) }
    Sprite { image: "h.png", color: Color::srgba(1, 0, 1, 1) }
    Anchor(Vec2::new(0.5, -0.5))
    Children [
    bsn!{
    #sword
        Name("Sword")
    }
    ]
}
"#;
    let ir = parse_bsn_text(text).expect("external .bsn with comments/calls must parse");
    assert_eq!(
        ir.scene_root.kind,
        NodeKind::SceneComponent(editor_bevy::schema::ComponentTypeId::new("game.Enemy"))
    );

    let doc = scene_asset_from_bsn_ir(ir);
    assert_eq!(doc.entities.len(), 2);
    let hero = entity(&doc, "hero");
    assert_eq!(hero.name, "Hero");
    assert_eq!(
        normalize(&component(hero, "editor.Transform2D").unwrap().values),
        normalize(
            &json!({"translation": {"x": 3.0, "y": 4.0}, "rotation": 0.25, "scale": {"x": 1.0, "y": 1.0}})
        )
    );
    let sprite = component(hero, "editor.Sprite2D").unwrap();
    assert_eq!(sprite.values.get("asset"), Some(&json!("h.png")));
    assert_eq!(sprite.values.get("anchor"), Some(&json!("BottomRight")));
    assert!(
        component(hero, "Anchor").is_none(),
        "Anchor folds into Sprite2D.anchor"
    );
    assert_eq!(doc.relationships.len(), 1);
    assert_eq!(doc.relationships[0].to_local_id.0, "sword");
}

#[test]
fn corpus_bare_identifier_value_is_rejected_not_dropped() {
    let text = "bsn!{\n#root\n    mystery.X { mode: Fast }\n}";
    let err = parse_bsn_text(text)
        .expect_err("bare ident values are unsupported, never silently dropped");
    assert!(
        matches!(err, BsnImportError::UnsupportedSyntax { .. }),
        "got {err:?}"
    );
}

// ─── String escaping ────────────────────────────────────────────────

#[test]
fn corpus_string_escapes_roundtrip() {
    let doc = base_doc(
        vec![ent(
            "root",
            vec![
                comp("editor.Name", json!({"name": "He\"llo\nWorld"})),
                comp(
                    "mystery.Text",
                    json!({"quote": "say \"hi\"", "path": "a\\b", "lines": "one\ntwo\r\nthree\ttab", "unicode": "héllo→"}),
                ),
            ],
        )],
        vec![],
    );
    let (_text, back) = roundtrip_text(&doc);
    assert_semantically_equal(&doc, &back);
}
