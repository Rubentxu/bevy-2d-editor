//! Integration test (TASK-61): the minimal scene (one entity with a
//! real image path, transform, color and a non-center anchor) exported
//! through `export_rust_source` must match, byte for byte, the module
//! committed in the harness at
//! `crates/examples-bevy-harness/src/scene_generated.rs`. That module
//! is compiled and executed by
//! `crates/examples-bevy-harness/tests/export_minimal.rs`, so the
//! artifact verified there is the exporter's literal output.
//!
//! If this test fails, regenerate the harness module:
//!   `cargo test -p editor-bevy --test code_export_minimal_sample -- --ignored`
//! (the `regenerate` test writes the new output), then inspect the diff.

use std::collections::BTreeMap;

use editor_bevy::document::{Entity, LocalId};
use editor_bevy::schema::__test_only::register_builtins;
use editor_bevy::schema::combined_registry;
use editor_bevy::{ComponentInstance, SceneDocument, StableId, export_rust_source};
use serde_json::json;

const GENERATED_REF: &str =
    include_str!("../../../crates/examples-bevy-harness/src/scene_generated.rs");

/// Minimal scene covered by TASK-61: image + transform + color + anchor.
fn minimal_doc() -> SceneDocument {
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "task61_minimal".to_string(),
        name: "Task61Minimal".to_string(),
        entities: vec![Entity {
            id: StableId::new("hero"),
            local_id: LocalId::new("hero"),
            name: "Hero".to_string(),
            parent: None,
            components: vec![
                ComponentInstance {
                    type_id: editor_bevy::schema::ComponentTypeId::new("editor.Name"),
                    values: json!({ "name": "Hero" }),
                },
                ComponentInstance {
                    type_id: editor_bevy::schema::ComponentTypeId::new("editor.Transform2D"),
                    values: json!({
                        "translation": { "x": 120.0, "y": -40.0 },
                        "rotation": 0.25,
                        "scale": { "x": 2.0, "y": 0.5 },
                    }),
                },
                ComponentInstance {
                    type_id: editor_bevy::schema::ComponentTypeId::new("editor.Sprite2D"),
                    values: json!({
                        "asset": "icon.stubimg",
                        "color": { "r": 0.2, "g": 0.4, "b": 0.9, "a": 1.0 },
                        "anchor": "BottomCenter",
                    }),
                },
            ],
            extension_data: Default::default(),
        }],
        instances: BTreeMap::new(),
        extension_data: Default::default(),
    }
}

fn schemas() -> Vec<editor_bevy::schema::ComponentSchema> {
    register_builtins();
    combined_registry()
}

/// The exporter runs in the browser (WASM has no rustfmt), so its raw
/// output is not rustfmt-canonical. The committed harness module IS
/// formatted (cargo fmt gate). Format the exporter output through the
/// native rustfmt before comparing so the pin stays byte-exact.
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
fn minimal_export_matches_harness_module() {
    let doc = minimal_doc();
    let schemas = schemas();
    let result = export_rust_source(&doc, &schemas);

    assert!(
        result.warnings.is_empty(),
        "minimal scene is inside the supported subset; got warnings: {:?}",
        result.warnings
    );
    assert!(
        result
            .source
            .contains("asset_server.load(\"icon.stubimg\")"),
        "generated scene.rs must load the sprite image for real"
    );
    assert!(
        result.source.contains("Anchor(Vec2::new(0.0, -0.5))"),
        "BottomCenter anchor must be emitted as a real Anchor component"
    );

    let formatted = rustfmt(&result.source);
    assert_eq!(
        formatted.trim_end(),
        GENERATED_REF.trim_end(),
        "generated minimal scene drifted from the harness module.\n\
         If this is intentional, run the `regenerate` test to update it.\n\
         --- actual ---\n{}\n--- expected ---\n{}",
        formatted,
        GENERATED_REF
    );
}

// ─── Regenerator (ignored by default; run with --ignored) ────────────────────

#[test]
#[ignore = "regenerator — run with --ignored to overwrite the harness scene_generated.rs"]
fn regenerate() {
    let doc = minimal_doc();
    let schemas = schemas();
    let result = export_rust_source(&doc, &schemas);
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let out_path = format!("{manifest_dir}/../examples-bevy-harness/src/scene_generated.rs");
    std::fs::write(&out_path, rustfmt(&result.source)).expect("write scene_generated.rs");
    println!("regenerated {out_path}");
}
