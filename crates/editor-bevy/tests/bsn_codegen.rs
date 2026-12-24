//! Integration tests for `bsn_codegen` — covers spec scenarios S1–S8.

use editor_bevy::{
    bsn_codegen::{emit_bsn_source, emit_bsn_source_from_document},
    bsn_ir_from_scene_asset,
    scene_asset::{
        LocalId, RelationshipKind, SceneAssetDocument, SceneAssetEntity, SceneAssetRelationship,
        SceneAssetRole,
    },
};
use editor_model::ComponentInstance;
use serde_json::json;

// ─── Test helpers ─────────────────────────────────────────────────────────────

fn mk_local_id(id: &str) -> LocalId {
    LocalId::new(id)
}

fn make_scene_asset(
    entities: Vec<SceneAssetEntity>,
    relationships: Vec<SceneAssetRelationship>,
) -> SceneAssetDocument {
    SceneAssetDocument {
        layers: vec![],
        asset_id: "test_asset".to_string(),
        logical_path: "test/level".to_string(),
        role: SceneAssetRole::Level,
        version: 1,
        entities,
        relationships,
        exposed_properties: vec![],
        metadata: Default::default(),
        extension_data: Default::default(),
    }
}

fn scene_entity(
    local_id_val: &str,
    name: &str,
    components: Vec<ComponentInstance>,
) -> SceneAssetEntity {
    SceneAssetEntity {
        local_id: mk_local_id(local_id_val),
        local_path: format!("root/{}", name),
        name: name.to_string(),
        components,
        extension_data: Default::default(),
    }
}

fn name_comp(name: &str) -> ComponentInstance {
    ComponentInstance {
        type_id: editor_bevy::schema::ComponentTypeId::new("editor.Name"),
        values: json!({ "name": name }),
    }
}

fn transform_comp(tx: f32, ty: f32, rot: f32, sx: f32, sy: f32) -> ComponentInstance {
    ComponentInstance {
        type_id: editor_bevy::schema::ComponentTypeId::new("editor.Transform2D"),
        values: json!({
            "translation": { "x": tx, "y": ty },
            "rotation": rot,
            "scale": { "x": sx, "y": sy },
        }),
    }
}

fn sprite_comp(asset: &str, r: f32, g: f32, b: f32, a: f32, anchor: &str) -> ComponentInstance {
    ComponentInstance {
        type_id: editor_bevy::schema::ComponentTypeId::new("editor.Sprite2D"),
        values: json!({
            "asset": asset,
            "color": { "r": r, "g": g, "b": b, "a": a },
            "anchor": anchor,
        }),
    }
}

fn visible_comp() -> ComponentInstance {
    ComponentInstance {
        type_id: editor_bevy::schema::ComponentTypeId::new("editor.Visible"),
        values: json!({ "visible": true }),
    }
}

fn locked_comp() -> ComponentInstance {
    ComponentInstance {
        type_id: editor_bevy::schema::ComponentTypeId::new("editor.Locked"),
        values: json!({ "locked": false }),
    }
}

fn game_comp(type_id: &str, values: serde_json::Value) -> ComponentInstance {
    ComponentInstance {
        type_id: editor_bevy::schema::ComponentTypeId::new(type_id),
        values,
    }
}

// ─── Tests ─────────────────────────────────────────────────────────────────────

/// S1: single root with Name + Transform + Sprite → bsn_list!{ bsn!{...} } shape (Bevy 0.20 syntax)
#[test]
fn bsn_codegen_roundtrip_minimal_scene() {
    let doc = make_scene_asset(
        vec![scene_entity(
            "player_01",
            "Player",
            vec![
                name_comp("Player"),
                transform_comp(0.0, 0.0, 0.0, 1.0, 1.0),
                sprite_comp("assets/player.png", 1.0, 0.0, 0.0, 1.0, "Center"),
            ],
        )],
        vec![],
    );

    let result = emit_bsn_source_from_document(&doc, "level_01");
    let src = &result.source;

    assert!(
        src.contains("use bevy::prelude::*;"),
        "missing prelude import"
    );
    assert!(
        src.contains("pub fn spawn_level_01(mut commands: Commands)"),
        "missing spawn function"
    );
    assert!(
        src.contains("commands.spawn_scene_list(bsn_list!{"),
        "missing spawn_scene_list call"
    );
    // Bevy 0.20.1: list items are inline scene bodies, never nested
    // bsn!{} blocks inside bsn_list!{} (TASK-64).
    assert!(
        !src.contains("bsn!{"),
        "nested bsn!{{}} inside bsn_list!{{}} must not be emitted"
    );
    assert!(src.contains("#player_01"), "missing entity identifier");
    assert!(src.contains("Name(\"Player\")"), "missing Name component");
    assert!(
        src.contains(
            "Transform { translation: Vec3::new(0.0, 0.0, 0.0), rotation: Quat::from_rotation_z(0.0), scale: Vec3::new(1.0, 1.0, 1.0) }"
        ),
        "missing Transform"
    );
    assert!(src.contains("Sprite {"), "missing Sprite block");
    // Bevy 0.20.1 `Commands::spawn_scene_list` returns `()`; the
    // generated call must not chain `.unwrap()` (TASK-64).
    assert!(src.contains("    });"), "missing closing of spawn call");
    assert!(
        !src.contains(".unwrap()"),
        "Commands::spawn_scene_list returns (), no unwrap allowed"
    );
    assert!(
        result.source.ends_with('\n'),
        "source must end with newline"
    );
}

/// S2: parent + child with RelationshipKind::Child → Children [ ... ] block
#[test]
fn bsn_codegen_with_children() {
    let doc = make_scene_asset(
        vec![
            scene_entity(
                "parent_01",
                "Player",
                vec![name_comp("Player"), transform_comp(0.0, 0.0, 0.0, 1.0, 1.0)],
            ),
            scene_entity("child_01", "Sword", vec![name_comp("Sword")]),
        ],
        vec![SceneAssetRelationship {
            from_local_id: mk_local_id("parent_01"),
            to_local_id: mk_local_id("child_01"),
            kind: RelationshipKind::Child,
            field_path: None,
        }],
    );

    let ir = bsn_ir_from_scene_asset(&doc);
    let result = emit_bsn_source(&ir, "level_01");
    let src = &result.source;

    assert!(src.contains("Children ["), "missing Children block");
    assert!(src.contains("#child_01"), "missing child identifier");
    assert!(src.contains("Name(\"Sword\")"), "missing child Name");
    assert!(
        !src.contains("commands.entity("),
        "Commands::spawn leaked into bsn! output"
    );
    assert!(
        !src.contains("add_child("),
        "add_child leaked into bsn! output"
    );
}

/// S3 + S4: Sprite asset as string literal + Anchor as Anchor(Vec2) sibling
#[test]
fn bsn_codegen_sprite_with_anchor() {
    let doc = make_scene_asset(
        vec![scene_entity(
            "player_01",
            "Player",
            vec![
                name_comp("Player"),
                sprite_comp("assets/player.png", 1.0, 0.0, 0.0, 1.0, "TopLeft"),
            ],
        )],
        vec![],
    );

    let result = emit_bsn_source_from_document(&doc, "level_01");
    let src = &result.source;

    // Asset as bare string, not Handle::new() or .to_string()
    assert!(
        src.contains("image: \"assets/player.png\""),
        "asset should be bare string literal"
    );
    assert!(!src.contains("Handle::new"), "no Handle::new wrapper");
    assert!(!src.contains("Handle<Image>"), "no Handle type");
    assert!(
        !src.contains(".to_string()"),
        "no .to_string() on asset path"
    );

    // Anchor as sibling Anchor(Vec2) component
    assert!(
        src.contains("Anchor(Vec2::new(-0.5, 0.5))"),
        "TopLeft anchor not emitted correctly"
    );
    assert!(
        !src.contains("Anchor::TOP_LEFT"),
        "no Anchor named constant"
    );
}

/// S5: editor.Visible / editor.Locked silently skipped, Transform emitted
#[test]
fn bsn_codegen_skips_editor_components() {
    let doc = make_scene_asset(
        vec![scene_entity(
            "entity_01",
            "E",
            vec![
                name_comp("E"),
                visible_comp(),
                locked_comp(),
                transform_comp(0.0, 0.0, 0.0, 1.0, 1.0),
            ],
        )],
        vec![],
    );

    let result = emit_bsn_source_from_document(&doc, "level_01");
    let src = &result.source;

    assert!(!src.contains("Visible"), "Visible should not appear");
    assert!(!src.contains("Locked"), "Locked should not appear");
    assert!(
        src.contains(
            "Transform { translation: Vec3::new(0.0, 0.0, 0.0), rotation: Quat::from_rotation_z(0.0), scale: Vec3::new(1.0, 1.0, 1.0) }"
        ),
        "Transform should appear"
    );
    assert_eq!(
        result.warnings.len(),
        0,
        "no warnings for silently-skipped types"
    );
}

/// S7: empty scene → bsn_list!{} with // Empty scene comment, no bsn! opener
#[test]
fn bsn_codegen_empty_scene() {
    let doc = make_scene_asset(vec![], vec![]);

    let result = emit_bsn_source_from_document(&doc, "level_01");

    let expected = concat!(
        "// ═══════════════════════════════════════════════════════════════════════════\n",
        "// ⚠️  AUTO-GENERATED — edits will be lost on next export\n",
        "// Bevy 0.20.1 | Generated by Bevy 2D Editor | BSN output\n",
        "// ═══════════════════════════════════════════════════════════════════════════\n",
        "\n",
        "use bevy::prelude::*;\n",
        "\n",
        "pub fn spawn_level_01(mut commands: Commands) {\n",
        "    commands.spawn_scene_list(bsn_list!{\n",
        "        // Empty scene\n",
        "    });\n",
        "}\n",
    );

    assert_eq!(result.source, expected);
    assert!(
        !result.source.contains("bsn!{"),
        "no bsn! block for empty scene"
    );
    assert!(result.warnings.is_empty(), "no warnings for empty scene");
}

/// S6: unknown (non-editor.*, non-game.*) component → warning + skipped; Name survives
#[test]
fn bsn_codegen_warns_on_unknown_component() {
    let doc = make_scene_asset(
        vec![scene_entity(
            "entity_01",
            "X",
            vec![
                name_comp("X"),
                game_comp("mystery.Bar", json!({ "baz": "x" })),
            ],
        )],
        vec![],
    );

    let result = emit_bsn_source_from_document(&doc, "level_01");
    let src = &result.source;

    // Unknown type not in output
    assert!(
        !src.contains("mystery.Bar"),
        "unknown mystery.Bar should not appear"
    );
    // Known component still present
    assert!(src.contains("Name(\"X\")"), "Name should still appear");
    // Warnings for unknown types
    assert_eq!(
        result.warnings.len(),
        1,
        "expected 1 warning for unknown type"
    );
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.message.contains("mystery.Bar")),
        "warning must reference mystery.Bar"
    );
}

/// S6 (defensive): game.* components are emitted as struct literals with no warning
#[test]
fn bsn_codegen_game_component_emitted_as_struct() {
    let doc = make_scene_asset(
        vec![scene_entity(
            "player_01",
            "Player",
            vec![
                name_comp("Player"),
                game_comp("game.Health", json!({ "hp": 100 })),
            ],
        )],
        vec![],
    );

    let result = emit_bsn_source_from_document(&doc, "level_01");
    assert!(
        result.warnings.is_empty(),
        "game.* must not warn, got: {:?}",
        result.warnings
    );
    assert!(
        result.source.contains("Health"),
        "game.Health must be emitted as struct"
    );
    assert!(
        result.source.contains("hp: 100"),
        "game.Health field must be emitted"
    );
}

/// TASK-64: multi-word PascalCase `game.*` ids keep their inner
/// capitals so the generated struct name matches the Rust type the
/// consumer compiled (`PlayerController`, not `Playercontroller`).
#[test]
fn bsn_codegen_pascal_case_preserves_inner_capitals() {
    let doc = make_scene_asset(
        vec![scene_entity(
            "player_01",
            "Player",
            vec![game_comp(
                "game.PlayerController",
                json!({ "speed": 200.0, "jump_force": 400.0 }),
            )],
        )],
        vec![],
    );

    let result = emit_bsn_source_from_document(&doc, "level_01");
    assert!(
        result.source.contains("PlayerController {"),
        "struct name must preserve inner capitals, got:\n{}",
        result.source
    );
    assert!(
        !result.source.contains("Playercontroller"),
        "mangled Playercontroller must not appear"
    );
    assert!(result.warnings.is_empty(), "got: {:?}", result.warnings);
}

/// TASK-64: a color-only sprite (empty asset path) omits `image:` so
/// BSN keeps the dependency-free default handle; a non-empty path is
/// still emitted as a string literal asset dependency.
#[test]
fn bsn_codegen_color_only_sprite_omits_image() {
    let doc = make_scene_asset(
        vec![scene_entity(
            "player_01",
            "Player",
            vec![sprite_comp("", 0.2, 0.4, 0.9, 1.0, "Center")],
        )],
        vec![],
    );

    let result = emit_bsn_source_from_document(&doc, "level_01");
    assert!(
        result
            .source
            .contains("Sprite { color: Color::srgba(0.2, 0.4, 0.9, 1.0) }"),
        "color-only sprite must omit image, got:\n{}",
        result.source
    );
    assert!(
        !result.source.contains("image:"),
        "no image field for empty asset"
    );
}

/// TASK-64 AC3: unsupported node shapes produce explicit warnings
/// at emission time while the rest of the scene still emits.
#[test]
fn bsn_codegen_warns_on_unsupported_node_shapes() {
    use editor_bevy::bsn_ir::{BsnIrNode, BsnIrRelationship, NodeKind};
    use std::collections::BTreeMap;

    let mut ext = BTreeMap::new();
    ext.insert("custom".to_string(), json!(1));
    let mut comps = BTreeMap::new();
    comps.insert(editor_bevy::schema::ComponentTypeId::new("editor.Name"), json!({ "name": "Bad" }));
    let node = BsnIrNode {
        identifier: "bad-id".to_string(),
        components: comps,
        children: vec![],
        relationships: vec![BsnIrRelationship {
            kind: "custom".to_string(),
            target_identifier: "other".to_string(),
        }],
        kind: NodeKind::SceneComponent(editor_bevy::schema::ComponentTypeId::new("game.Enemy")),
        extension_data: ext,
    };
    let ir = editor_bevy::bsn_ir::BsnIr {
        scene_root: node,
        asset_refs: vec![],
        patches: vec![editor_bevy::bsn_ir::BsnPatch {
            target_identifier: "bad-id".to_string(),
            op: editor_bevy::bsn_ir::BsnPatchOp::Replace,
            value: json!(null),
        }],
        extension_data: {
            let mut m = BTreeMap::new();
            m.insert("doc_custom".to_string(), json!(true));
            m
        },
    };

    let result = emit_bsn_source(&ir, "level_01");
    let messages: Vec<&str> = result.warnings.iter().map(|w| w.message.as_str()).collect();

    assert!(
        messages.iter().any(|m| m.contains("SceneComponent")),
        "expected SceneComponent warning, got: {messages:?}"
    );
    assert!(
        messages.iter().any(|m| m.contains("extension_data")),
        "expected extension_data warning, got: {messages:?}"
    );
    assert!(
        messages.iter().any(|m| m.contains("patch")),
        "expected patch warning, got: {messages:?}"
    );
    assert!(
        messages.iter().any(|m| m.contains("Relationship 'custom'")),
        "expected relationship warning, got: {messages:?}"
    );
    assert!(
        messages
            .iter()
            .any(|m| m.contains("not a valid bsn! identifier")),
        "expected identifier warning, got: {messages:?}"
    );
    // The plain entity is still emitted (no whole-domain migration).
    assert!(result.source.contains("#bad-id"), "entity must still emit");
}
