//! Integration test (TASK-62): the character scene (Flash preset +
//! Dissolve preset + looping clip with markers + non-looping clip)
//! exported through `export_rust_source` must match, byte for byte,
//! the module committed in the harness at
//! `crates/examples-bevy-harness/src/scene_character_generated.rs`.
//! That module is compiled and executed by
//! `crates/examples-bevy-harness/tests/export_character.rs`, so the
//! artifact verified there is the exporter's literal output.
//!
//! If this test fails, regenerate the harness module:
//!   `cargo test -p editor-bevy --test code_export_character_sample -- --ignored`
//! (the `regenerate` test writes the new output), then inspect the diff.

use std::collections::BTreeMap;

use editor_bevy::document::{Entity, LocalId};
use editor_bevy::schema::__test_only::register_builtins;
use editor_bevy::schema::combined_registry;
use editor_bevy::{ComponentInstance, SceneDocument, StableId, export_rust_source};
use editor_model::animation_clip::{AnimationClip, AnimationMarker};
use serde_json::json;

const GENERATED_REF: &str =
    include_str!("../../../crates/examples-bevy-harness/src/scene_character_generated.rs");

fn sprite(values: serde_json::Value) -> ComponentInstance {
    ComponentInstance {
        type_id: editor_bevy::schema::ComponentTypeId::new("editor.Sprite2D"),
        values,
    }
}

fn transform(tx: f32, ty: f32) -> ComponentInstance {
    ComponentInstance {
        type_id: editor_bevy::schema::ComponentTypeId::new("editor.Transform2D"),
        values: json!({
            "translation": { "x": tx, "y": ty },
            "rotation": 0.0,
            "scale": { "x": 1.0, "y": 1.0 },
        }),
    }
}

fn named(id: &str, name: &str, components: Vec<ComponentInstance>) -> Entity {
    Entity {
        id: StableId::new(id),
        local_id: LocalId::new(id),
        name: name.to_string(),
        parent: None,
        components,
        extension_data: Default::default(),
    }
}

/// Shared character sample for TASK-62 (keep in sync with the
/// expectations in the harness `export_character` test).
fn character_doc() -> SceneDocument {
    let mut doc = SceneDocument {
        version: "0.1".to_string(),
        scene_id: "task62_character".to_string(),
        name: "Task62Character".to_string(),
        entities: vec![
            named(
                "hero",
                "Hero",
                vec![
                    transform(120.0, -40.0),
                    sprite(json!({
                        "asset": "hero_atlas.stubimg",
                        "color": { "r": 0.2, "g": 0.4, "b": 0.9, "a": 1.0 },
                        "anchor": "BottomCenter",
                        "material_preset": "Flash",
                        "material_intensity": 0.5,
                        "clip": "walk",
                        "clip_auto_play": true,
                    })),
                ],
            ),
            named(
                "ghost",
                "Ghost",
                vec![
                    transform(0.0, 0.0),
                    sprite(json!({
                        "asset": "hero_atlas.stubimg",
                        "color": { "r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0 },
                        "anchor": "Center",
                        "material_preset": "Dissolve",
                        "material_threshold": 0.5,
                        "material_edge_width": 0.1,
                    })),
                ],
            ),
            named(
                "statue",
                "Statue",
                vec![
                    transform(-50.0, 10.0),
                    sprite(json!({
                        "asset": "hero_atlas.stubimg",
                        "color": { "r": 0.9, "g": 0.8, "b": 0.7, "a": 1.0 },
                        "anchor": "Center",
                        "clip": "idle",
                        "clip_auto_play": true,
                    })),
                ],
            ),
        ],
        instances: BTreeMap::new(),
        extension_data: Default::default(),
    };

    let mut walk =
        AnimationClip::regular_grid("walk", "hero_atlas.stubimg", 32, 32, 2, 0, 4, 200, true);
    walk.markers = vec![
        AnimationMarker {
            name: "beat".to_string(),
            elapsed_ms: 200,
        },
        AnimationMarker {
            name: "step".to_string(),
            elapsed_ms: 600,
        },
    ];
    doc.upsert_animation_clip(walk);

    let mut idle = AnimationClip::regular_grid("idle", "", 32, 32, 2, 0, 2, 100, false);
    idle.markers = vec![AnimationMarker {
        name: "done".to_string(),
        elapsed_ms: 150,
    }];
    doc.upsert_animation_clip(idle);

    doc
}

fn schemas() -> Vec<editor_bevy::schema::ComponentSchema> {
    register_builtins();
    combined_registry()
}

/// The exporter runs in the browser (WASM has no rustfmt), so its raw
/// output is not rustfmt-canonical. Format through native rustfmt
/// before comparing (same device as the TASK-61 pinning test).
fn rustfmt(source: &str) -> String {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new("rustfmt")
        .args(["--edition", "2024"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("rustfmt must be available in the native test environment");
    child
        .stdin
        .as_mut()
        .expect("rustfmt stdin")
        .write_all(source.as_bytes())
        .expect("write to rustfmt");
    let out = child.wait_with_output().expect("run rustfmt");
    assert!(
        out.status.success(),
        "rustfmt failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("rustfmt output is utf8")
}

#[test]
fn character_export_matches_harness_module() {
    let doc = character_doc();
    let schemas = schemas();
    let result = export_rust_source(&doc, &schemas);

    assert!(
        result.warnings.is_empty(),
        "character sample is inside the supported subset; got warnings: {:?}",
        result.warnings
    );
    assert!(
        result.source.contains("Vec4::new(0.5, 0.0, 0.0, 0.0)"),
        "Flash intensity must be emitted as uniform lane x"
    );
    assert!(
        result.source.contains("Vec4::new(0.5, 0.1, 8.0, 0.0)"),
        "Dissolve threshold/edge/noise-scale must be emitted as uniform lanes"
    );
    assert!(
        result.source.contains("name: \"walk\"") && result.source.contains("looping: true"),
        "looping walk clip must be emitted"
    );
    assert!(
        result.source.contains("name: \"idle\"") && result.source.contains("looping: false"),
        "non-looping idle clip must be emitted"
    );
    assert!(
        result
            .source
            .contains("ClipMarker { name: \"step\", elapsed_ms: 600 }"),
        "named markers must be emitted"
    );

    let formatted = rustfmt(&result.source);
    assert_eq!(
        formatted.trim_end(),
        GENERATED_REF.trim_end(),
        "generated character scene drifted from the harness module.\n\
         If this is intentional, run the `regenerate` test to update it.\n\
         --- actual ---\n{}\n--- expected ---\n{}",
        formatted,
        GENERATED_REF
    );
}

// ─── Regenerator (ignored by default; run with --ignored) ────────────────────

#[test]
#[ignore = "regenerator — run with --ignored to overwrite the harness scene_character_generated.rs"]
fn regenerate() {
    let doc = character_doc();
    let schemas = schemas();
    let result = export_rust_source(&doc, &schemas);
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let out_path =
        format!("{manifest_dir}/../examples-bevy-harness/src/scene_character_generated.rs");
    std::fs::write(&out_path, rustfmt(&result.source)).expect("write scene_character_generated.rs");
    println!("regenerated {out_path}");
}
