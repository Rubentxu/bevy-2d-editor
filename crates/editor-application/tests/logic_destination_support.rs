//! TASK-593 (BR-01 R22): know which logic-graph nodes will work in
//! each destination, derived from the real executor.
//!
//! AC1 — inventory of the four recipes per destination distinguishing
//! authorship (descriptor catalog), execution (seeded evaluators /
//! actuator bus) and evidence.
//! AC2 — a missing node is flagged by the plan with scene, actor,
//! node and destination before packaging; an unused graph does not
//! block another scene.
//! AC3 — an unknown node survives open/save (roundtrip) without
//! faking support: it stays diagnosed and is never silently run.
//!
//! Run: `CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-application --test logic_destination_support`

use editor_application::adapters::in_memory::InMemoryProjectStore;
use editor_application::doctor::game_plan::{
    GamePlanRequest, PlanDiagnosticKind, TemplateRequest, build_game_plan,
};
use editor_application::ports::project_store::ProjectStore;
use serde_json::{Value, json};

fn store_with(files: &[(&str, Vec<u8>)]) -> InMemoryProjectStore {
    let store = InMemoryProjectStore::new();
    for (path, bytes) in files {
        store.write(path, bytes, true).expect("seed write");
    }
    store
}

fn request_with_store_template() -> GamePlanRequest {
    GamePlanRequest {
        template: Some(TemplateRequest::StorePath("tpl/player".to_string())),
        ..Default::default()
    }
}

fn scene_json(scene_id: &str, entities: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "version": "0.1",
        "scene_id": scene_id,
        "name": scene_id,
        "entities": entities,
    }))
    .expect("scene json")
}

fn entity(id: &str, components: Value) -> Value {
    json!({"id": id, "local_id": id, "name": id, "components": components})
}

fn component(type_id: &str, values: Value) -> Value {
    json!({"type_id": type_id, "values": values})
}

fn bound_scene(scene_id: &str, actor: &str, graph_ref: &str) -> Vec<u8> {
    scene_json(
        scene_id,
        json!([entity(
            actor,
            json!([component(
                "editor.LogicBinding",
                json!({"asset_id": graph_ref, "version": 1})
            )])
        )]),
    )
}

fn graph_json(asset_id: &str, logical_path: &str, nodes: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "asset_id": asset_id,
        "logical_path": logical_path,
        "version": 1,
        "nodes": nodes,
        "edges": [],
    }))
    .expect("graph json")
}

fn node(id: &str, role: &str, node_type_id: &str) -> Value {
    json!({"node_id": id, "role": role, "node_type_id": node_type_id, "field_values": {}})
}

fn controller_diags(
    plan: &editor_application::doctor::game_plan::GamePlan,
) -> Vec<&editor_application::doctor::game_plan::PlanDiagnostic> {
    plan.diagnostics
        .iter()
        .filter(|d| d.kind == PlanDiagnosticKind::UnsupportedController)
        .collect()
}

/// AC2 characterization: `actuator.modify_health` has an evaluator
/// (it submits `health_delta` to the bus) but no destination applies
/// that output — preview drops it silently and the export template
/// (play-window) only consumes velocity/impulse. The plan must say
/// so, naming scene, actor, node and destination.
#[test]
fn plan_flags_actuator_without_export_executor_with_scene_actor_node_destination() {
    let logic = graph_json(
        "logic_health",
        "logic/health",
        json!([
            node("sense", "sensor", "sensor.always"),
            node("decide", "controller", "controller.if"),
            node("hp1", "actuator", "actuator.modify_health"),
        ]),
    );
    let store = store_with(&[
        (
            "scenes/main.scene.json",
            bound_scene("main", "hero", "logic/health"),
        ),
        ("logic_graphs/health.logic.json", logic),
        ("tpl/player", b"player".to_vec()),
    ]);
    let plan = build_game_plan(&store, &request_with_store_template()).unwrap();
    let diags = controller_diags(&plan);
    assert!(
        !diags.is_empty(),
        "modify_health must be flagged for export before packaging; diagnostics: {:?}",
        plan.diagnostics
    );
    assert!(plan.is_blocked(), "export-missing actuator must block");
    let diag = diags
        .iter()
        .find(|d| d.message.contains("hp1"))
        .expect("diagnostic naming node hp1");
    for needle in ["main", "hero", "hp1", "actuator.modify_health", "export"] {
        assert!(
            diag.message.contains(needle),
            "diagnostic must name {needle:?}: {}",
            diag.message
        );
    }
    assert_eq!(diag.reference.as_deref(), Some("actuator.modify_health"));
    assert!(diag.blocking);
}

/// AC2: an unknown node type is flagged with scene, actor, node and
/// destination (previously: graph file + node only).
#[test]
fn plan_flags_unknown_node_with_scene_actor_node_destination() {
    let logic = graph_json(
        "logic_bogus",
        "logic/bogus",
        json!([node("bogus1", "actuator", "actuator.bogus_xyz")]),
    );
    let store = store_with(&[
        (
            "scenes/main.scene.json",
            bound_scene("main", "hero", "logic/bogus"),
        ),
        ("logic_graphs/bogus.logic.json", logic),
        ("tpl/player", b"player".to_vec()),
    ]);
    let plan = build_game_plan(&store, &request_with_store_template()).unwrap();
    let diags = controller_diags(&plan);
    assert!(!diags.is_empty(), "diagnostics: {:?}", plan.diagnostics);
    let diag = diags
        .iter()
        .find(|d| d.message.contains("bogus1"))
        .expect("diagnostic naming node bogus1");
    for needle in ["main", "hero", "bogus1", "actuator.bogus_xyz", "export"] {
        assert!(
            diag.message.contains(needle),
            "diagnostic must name {needle:?}: {}",
            diag.message
        );
    }
}

/// AC2: a graph with no use does not block another scene. The bad
/// graph file sits in the project unbound; the shipped binding is a
/// supported graph, so the plan stays distributable.
#[test]
fn unused_graph_does_not_block_other_scene() {
    let good = graph_json(
        "logic_good",
        "logic/good",
        json!([node("ok1", "controller", "controller.if")]),
    );
    let bad = graph_json(
        "logic_bad",
        "logic/bad",
        json!([node("bad1", "actuator", "actuator.bogus_xyz")]),
    );
    let store = store_with(&[
        (
            "scenes/main.scene.json",
            bound_scene("main", "hero", "logic/good"),
        ),
        ("logic_graphs/good.logic.json", good),
        ("logic_graphs/bad.logic.json", bad),
        ("tpl/player", b"player".to_vec()),
    ]);
    let plan = build_game_plan(&store, &request_with_store_template()).unwrap();
    assert!(
        controller_diags(&plan).is_empty(),
        "unused graph must not diagnose: {:?}",
        plan.diagnostics
    );
    assert!(!plan.is_blocked(), "diagnostics: {:?}", plan.diagnostics);
}

/// AC2: the same bad graph bound only in a side scene is named
/// against that scene/actor, never against the good main binding.
#[test]
fn bad_graph_names_only_its_own_scene_and_actor() {
    let good = graph_json(
        "logic_good",
        "logic/good",
        json!([node("ok1", "controller", "controller.if")]),
    );
    let bad = graph_json(
        "logic_bad",
        "logic/bad",
        json!([node("bad1", "actuator", "actuator.bogus_xyz")]),
    );
    let store = store_with(&[
        (
            "scenes/main.scene.json",
            bound_scene("main", "hero", "logic/good"),
        ),
        (
            "scenes/side.scene.json",
            bound_scene("side", "villain", "logic/bad"),
        ),
        ("logic_graphs/good.logic.json", good),
        ("logic_graphs/bad.logic.json", bad),
        ("tpl/player", b"player".to_vec()),
    ]);
    let plan = build_game_plan(&store, &request_with_store_template()).unwrap();
    let diags = controller_diags(&plan);
    assert!(!diags.is_empty(), "diagnostics: {:?}", plan.diagnostics);
    for diag in &diags {
        assert!(
            diag.message.contains("side") && diag.message.contains("villain"),
            "diagnostic must name its own scene/actor: {}",
            diag.message
        );
        assert!(
            !diag.message.contains("hero"),
            "diagnostic must not blame the good main binding: {}",
            diag.message
        );
    }
}

/// AC3: an unknown node survives open/save (serde roundtrip of the
/// durable document, incl. field values and unknown fields) without
/// faking support — the plan still diagnoses it and stays read-only.
#[test]
fn unknown_node_survives_roundtrip_and_stays_diagnosed() {
    use editor_model::logic_graph::LogicGraphAsset;

    let raw = r#"{
        "asset_id": "logic_custom",
        "logical_path": "logic/custom",
        "version": 3,
        "future_top_level": {"keep": true},
        "nodes": [{
            "node_id": "mystery",
            "role": "actuator",
            "node_type_id": "actuator_elem.custom_thing",
            "field_values": {"custom": {"nested": [1, 2]}, "x": 3}
        }],
        "edges": []
    }"#;
    let opened: LogicGraphAsset = serde_json::from_str(raw).expect("open unknown-node graph");
    let saved = serde_json::to_string(&opened).expect("save roundtrip");
    let reopened: LogicGraphAsset = serde_json::from_str(&saved).expect("reopen");
    assert_eq!(reopened.nodes.len(), 1);
    assert_eq!(reopened.nodes[0].node_id.as_str(), "mystery");
    assert_eq!(
        reopened.nodes[0].node_type_id.as_str(),
        "actuator_elem.custom_thing"
    );
    assert_eq!(
        reopened.nodes[0].field_values,
        json!({"custom": {"nested": [1, 2]}, "x": 3})
    );

    // The plan still diagnoses it (never fakes support) and does not
    // mutate the stored graph (dry run).
    let store = store_with(&[
        (
            "scenes/main.scene.json",
            bound_scene("main", "hero", "logic/custom"),
        ),
        ("logic_graphs/custom.logic.json", saved.as_bytes().to_vec()),
        ("tpl/player", b"player".to_vec()),
    ]);
    let plan = build_game_plan(&store, &request_with_store_template()).unwrap();
    let diags = controller_diags(&plan);
    assert!(
        diags.iter().any(|d| d.message.contains("mystery")),
        "unknown node must stay diagnosed: {:?}",
        plan.diagnostics
    );
    let after = store
        .read("logic_graphs/custom.logic.json")
        .expect("read back");
    assert_eq!(after, saved.as_bytes(), "plan must not rewrite the graph");
}

/// AC1: the support table mirrors the three real sources — authorship
/// (descriptor catalog), execution (seeded evaluators in the global
/// registry) — so a new seeded node without a table row (or a new
/// descriptor without an evaluator) fails here instead of drifting.
#[test]
fn support_table_matches_authoring_catalog_and_real_registry() {
    use std::collections::BTreeSet;

    use editor_model::logic_graph::NodeTypeId;
    use editor_model::logic_registry::builtin_node_support;

    let table_ids: BTreeSet<&str> = builtin_node_support()
        .iter()
        .map(|s| s.node_type_id)
        .collect();

    // Authorship: every descriptor type is in the table, and vice versa.
    let descriptor_ids: BTreeSet<String> =
        editor_application::logic_animation::builtin_node_descriptors()
            .iter()
            .map(|d| d.node_type_id.as_str().to_string())
            .collect();
    assert_eq!(
        table_ids
            .iter()
            .map(|s| s.to_string())
            .collect::<BTreeSet<_>>(),
        descriptor_ids,
        "authoring descriptors and support table must cover the same types"
    );

    // Execution: the REAL global registry holds an evaluator for every
    // table type (and none for an unknown type).
    let registry = editor_bevy::logic_evaluator::global_node_registry();
    for support in builtin_node_support() {
        assert!(
            registry
                .get_evaluator(&NodeTypeId::new(support.node_type_id))
                .is_some(),
            "seeded executor missing for {}",
            support.node_type_id
        );
    }
    assert!(
        registry
            .get_evaluator(&NodeTypeId::new("actuator.bogus_xyz"))
            .is_none(),
        "unknown type must have no executor"
    );
}

/// AC1: inventory of the four built-in recipes per destination.
///
/// Authorship/execution are uniform (every recipe node has a
/// descriptor and a seeded evaluator); what differs per destination
/// is application: only `lga_recipe_jump` works end-to-end in all
/// four destinations today. Evidence: jump headless pulses are
/// proven by TASK-579 (`task579_headless_logic`), preview
/// impulse/velocity application by TASK-147 (`actuator_parity`,
/// `apply_actuator_outputs_in_preview` in editor-bevy); the
/// health/coin/proximity gaps below are exactly what BR-03/BR-04
/// (TASK-613/TASK-614) must close — the plan now names them.
#[test]
fn four_recipes_inventory_per_destination() {
    use std::collections::BTreeSet;

    use editor_model::logic_graph::LogicGraphAsset;
    use editor_model::logic_registry::{DestinationSupport, LogicDestination, node_type_support};

    const RECIPES: [(&str, &str, [bool; 4]); 4] = [
        (
            include_str!("../../editor-bevy/recipes/platformer_jump.json"),
            "lga_recipe_jump",
            [true, true, true, true],
        ),
        (
            include_str!("../../editor-bevy/recipes/health_damage.json"),
            "lga_recipe_health",
            [false, false, false, false],
        ),
        (
            include_str!("../../editor-bevy/recipes/proximity_trigger.json"),
            "lga_recipe_proximity",
            [false, false, false, false],
        ),
        (
            include_str!("../../editor-bevy/recipes/coin_collision.json"),
            "lga_recipe_coin",
            [false, false, false, false],
        ),
    ];

    for (json, asset_id, full_expected) in RECIPES {
        let asset: LogicGraphAsset = serde_json::from_str(json).expect("recipe parses");
        assert_eq!(asset.asset_id, asset_id);
        let types: BTreeSet<String> = asset
            .nodes
            .iter()
            .map(|n| n.node_type_id.as_str().to_string())
            .collect();
        for (index, destination) in LogicDestination::ALL.iter().enumerate() {
            let full = types.iter().all(|t| {
                node_type_support(t)
                    .unwrap_or_else(|| panic!("{t} must have a support row"))
                    .support(*destination)
                    == DestinationSupport::Works
            });
            assert_eq!(
                full,
                full_expected[index],
                "{asset_id} in destination {}",
                destination.as_str()
            );
        }
    }

    // Distinguishing rows behind the matrix above.
    let health = node_type_support("actuator.modify_health").expect("row");
    assert_eq!(health.preview, DestinationSupport::EvaluatesNotApplied);
    assert_eq!(health.headless, DestinationSupport::Works);
    assert_eq!(health.export, DestinationSupport::EvaluatesNotApplied);

    let emit = node_type_support("actuator.emit_signal").expect("row");
    assert_eq!(emit.preview, DestinationSupport::EvaluatesNotApplied);
    assert_eq!(emit.export, DestinationSupport::EvaluatesNotApplied);

    let collision = node_type_support("sensor.collision").expect("row");
    assert_eq!(collision.preview, DestinationSupport::Works);
    assert_eq!(collision.headless, DestinationSupport::EvaluatesInert);
    assert_eq!(collision.export, DestinationSupport::EvaluatesInert);

    let jump: LogicGraphAsset = serde_json::from_str(RECIPES[0].0).expect("jump recipe parses");
    let jump_types: BTreeSet<&str> = jump.nodes.iter().map(|n| n.node_type_id.as_str()).collect();
    assert_eq!(
        jump_types,
        BTreeSet::from([
            "actuator.apply_impulse",
            "actuator.set_velocity",
            "controller.gate",
            "sensor.key_pressed",
        ])
    );
}
