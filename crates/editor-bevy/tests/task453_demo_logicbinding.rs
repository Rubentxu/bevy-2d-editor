//! TASK-453 — the official demo must not surface LogicBinding warnings.
//!
//! The validator (`get_validation_issues_wasm`) re-exports the active
//! document through `export_dynamic_scene` and maps every export warning
//! into Problems. `editor.LogicBinding` is a registered builtin schema,
//! but `map_components` did not know it, so opening
//! `examples/demo-plataformas` accumulated one
//! "Skipping unknown component 'editor.LogicBinding'" warning per bound
//! entity (QA evidence E-018: x3).

use editor_bevy::{export_dynamic_scene, SceneDocument};

const DEMO_SCENE: &str =
    concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/demo-plataformas/scenes/DemoPlataformas.scene.json");

fn load_demo() -> SceneDocument {
    let raw = std::fs::read_to_string(DEMO_SCENE)
        .unwrap_or_else(|e| panic!("demo fixture unreadable at {DEMO_SCENE}: {e}"));
    serde_json::from_str(&raw).expect("demo fixture parses as SceneDocument")
}

#[test]
fn demo_export_has_no_logicbinding_warnings() {
    let doc = load_demo();

    // Non-vacuous: the fixture really carries the 3 bindings from E-018.
    let bindings = doc
        .entities
        .iter()
        .flat_map(|e| &e.components)
        .filter(|c| c.type_id.as_str() == "editor.LogicBinding")
        .count();
    assert_eq!(bindings, 3, "demo fixture bindings changed; update TASK-453 census");

    let export = export_dynamic_scene(&doc).expect("export never fails on warnings");

    let logic_warnings: Vec<&str> = export
        .warnings
        .iter()
        .filter(|w| w.component_type_id.as_deref() == Some("editor.LogicBinding"))
        .map(|w| w.message.as_str())
        .collect();
    assert!(
        logic_warnings.is_empty(),
        "LogicBinding warnings leaked into Problems: {logic_warnings:?} (all: {:?})",
        export.warnings
    );

    let unknown: Vec<&str> = export
        .warnings
        .iter()
        .filter(|w| w.message.contains("unknown component"))
        .map(|w| w.message.as_str())
        .collect();
    assert!(unknown.is_empty(), "unknown-component warnings remain: {unknown:?}");
}

#[test]
fn minimal_doc_without_bindings_also_clean() {
    // AC2 "in any project": a minimal synthetic document with NO
    // LogicBinding at all (and no demo fixture involved) must also
    // export warning-free — the fix lives in the shared exporter the
    // validator polls, not in the demo data.
    let doc: SceneDocument = serde_json::from_str(
        r#"{
            "version": "1",
            "scene_id": "minimal",
            "name": "Minimal",
            "entities": [{
                "id": "ent_min",
                "local_id": "ent_min",
                "name": "Solo",
                "components": [{
                    "type_id": "editor.Name",
                    "values": { "name": "Solo" }
                }]
            }]
        }"#,
    )
    .expect("minimal doc parses");
    let export = export_dynamic_scene(&doc).expect("export never fails on warnings");
    assert!(
        export.warnings.is_empty(),
        "minimal doc must be warning-free: {:?}",
        export.warnings
    );
}
