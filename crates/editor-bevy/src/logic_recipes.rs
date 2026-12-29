//! Built-in Logic Bricks recipe catalog.
//!
//! Ships four immutable `LogicGraphAsset` recipes embedded via `include_str!`.
//! Recipes are seeded into `LOGIC_GRAPH_REGISTRY` on first access (lazy seed).

use crate::logic_evaluator::register_logic_graph;
use crate::logic_graph::{LogicGraphAsset, LogicNode};

/// Metadata for a built-in recipe, used by `list_builtin_recipes`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RecipeMetadata {
    pub asset_id: String,
    pub name: String,
    pub description: String,
    pub node_count: usize,
}

/// Return all built-in recipes as a Vec of `(asset_id, name, description, node_count)`.
pub fn list_builtin_recipes() -> Vec<RecipeMetadata> {
    let recipes: Vec<RecipeMetadata> = RECIPE_METADATA
        .iter()
        .map(|meta| {
            // Parse the JSON to get the actual node count (already known here).
            let node_count = match meta.asset_id {
                // TASK-147: jump chain (gate + impulse + Space/ArrowUp
                // sensors) + lateral drive chains for
                // ArrowRight/ArrowLeft/KeyD/KeyA (2 each) = 12 nodes.
                // TASK-452: ArrowUp wired as second jump key (AC1).
                "lga_recipe_jump" => 12,
                "lga_recipe_health" => 3,
                "lga_recipe_proximity" => 3,
                "lga_recipe_coin" => 3,
                _ => 0,
            };
            RecipeMetadata {
                asset_id: meta.asset_id.to_string(),
                name: meta.name.to_string(),
                description: meta.description.to_string(),
                node_count,
            }
        })
        .collect();
    recipes
}

/// Return true if the given asset_id is a built-in recipe.
pub fn is_builtin_recipe(asset_id: &str) -> bool {
    RECIPE_METADATA.iter().any(|m| m.asset_id == asset_id)
}

/// Seed all built-in recipes into the LOGIC_GRAPH_REGISTRY.
/// Called lazily on first access from both `register_logic_graph` and `get_logic_graph_asset`.
/// Uses a thread-local guard to prevent nested seeding (avoids RefCell borrow conflicts)
/// without coordinating across threads — each thread-local registry seeds itself independently.
pub fn seed_builtin_recipes() {
    // Guard against nested calls on this thread only. `register_logic_graph` calls
    // `seed_builtin_recipes` recursively when initializing the registry; without a
    // guard that recursion would be infinite. Crucially, the guard is thread-local
    // (not a global atomic) so that parallel tests on different threads do not race
    // on a shared "is seeding in progress" flag.
    if SEEDING_LOCAL.with(|s| s.get()) {
        return;
    }
    SEEDING_LOCAL.with(|s| s.set(true));

    let recipes: Vec<LogicGraphAsset> = RECIPE_JSON_LIST
        .iter()
        .filter_map(|json_str| serde_json::from_str(*json_str).ok())
        .collect();

    for recipe in recipes {
        register_logic_graph(recipe);
    }

    SEEDING_LOCAL.with(|s| s.set(false));
}

// Thread-local re-entrancy guard. Was previously a global `AtomicBool`, which
// caused test flakes when multiple test threads raced on the shared flag: thread
// A would set it true mid-seed, thread B's first call to `seed_builtin_recipes`
// would see the flag set and bail without populating thread B's own thread-local
// registry, leading to `get_logic_graph_asset` returning `None` for recipes that
// should always be present after seeding.
thread_local! {
    static SEEDING_LOCAL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

// ─────────────────────────────────────────────────────────────────────────────
// Private recipe data
// ─────────────────────────────────────────────────────────────────────────────

struct RecipeMeta {
    asset_id: &'static str,
    name: &'static str,
    description: &'static str,
}

const RECIPE_JSON_LIST: &[&str] = &[
    include_str!("../recipes/platformer_jump.json"),
    include_str!("../recipes/health_damage.json"),
    include_str!("../recipes/proximity_trigger.json"),
    include_str!("../recipes/coin_collision.json"),
];

const RECIPE_METADATA: &[RecipeMeta] = &[
    RecipeMeta {
        asset_id: "lga_recipe_jump",
        name: "Platformer Jump",
        description: "Jump on Space or ArrowUp; lateral movement with ArrowLeft/ArrowRight or A/D. KeyPressed → Gate → ApplyImpulse, KeyPressed → SetVelocity.",
    },
    RecipeMeta {
        asset_id: "lga_recipe_health",
        name: "Health Damage",
        description: "Apply damage on hazard collision. Collision → Compare → ModifyHealth.",
    },
    RecipeMeta {
        asset_id: "lga_recipe_proximity",
        name: "Proximity Trigger",
        description: "Emit signal when an entity named like target_tag is within a 2px edge gap. Proximity → Compare → EmitSignal.",
    },
    RecipeMeta {
        asset_id: "lga_recipe_coin",
        name: "Coin Collision",
        description: "Emit signal when an entity named like target_tag overlaps this entity. Collision → Compare → EmitSignal.",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_builtin_recipes_returns_four() {
        let recipes = list_builtin_recipes();
        assert_eq!(recipes.len(), 4);
        // TASK-147: the jump recipe grew lateral drive chains; TASK-452
        // added the ArrowUp jump sensor (12 nodes).
        // health/proximity/coin stay at 3.
        let expected = [
            ("lga_recipe_jump", 12),
            ("lga_recipe_health", 3),
            ("lga_recipe_proximity", 3),
            ("lga_recipe_coin", 3),
        ];
        for (asset_id, node_count) in expected {
            let recipe = recipes
                .iter()
                .find(|r| r.asset_id == asset_id)
                .unwrap_or_else(|| panic!("recipe {asset_id} listed"));
            assert_eq!(recipe.node_count, node_count, "node count of {asset_id}");
        }
    }

    #[test]
    fn is_builtin_recipe_correctly_identifies() {
        assert!(is_builtin_recipe("lga_recipe_jump"));
        assert!(is_builtin_recipe("lga_recipe_health"));
        assert!(is_builtin_recipe("lga_recipe_proximity"));
        assert!(is_builtin_recipe("lga_recipe_coin"));
        assert!(!is_builtin_recipe("lga_user_graph"));
    }

    #[test]
    fn recipe_json_parses_to_logic_graph_asset() {
        for json_str in RECIPE_JSON_LIST {
            let asset: LogicGraphAsset = serde_json::from_str(json_str).unwrap();
            assert!(asset.builtin);
            assert!(asset.logical_path.starts_with("recipes/"));
            assert!(!asset.nodes.is_empty());
            // No structural validation errors (no cycles, no dangling edges)
            let issues = crate::logic_validation::validate_logic_graph(
                &asset,
                crate::logic_evaluator::global_node_registry(),
            );
            assert!(
                issues.is_empty(),
                "recipe {} should have no validation issues: {:?}",
                asset.asset_id,
                issues
            );
        }
    }

    #[test]
    fn seed_builtin_recipes_makes_them_available() {
        use crate::logic_evaluator::get_logic_graph_asset;
        // After seed, all three should be retrievable
        seed_builtin_recipes();
        assert!(get_logic_graph_asset("lga_recipe_jump").is_some());
        assert!(get_logic_graph_asset("lga_recipe_health").is_some());
        assert!(get_logic_graph_asset("lga_recipe_proximity").is_some());
        assert!(get_logic_graph_asset("lga_recipe_coin").is_some());
    }

    // TASK-452 (AC1/AC2): the jump recipe's key_pressed sensors all
    // carry a non-empty default key, and both jump keys (Space,
    // ArrowUp) are wired into the gate that drives the impulse.
    #[test]
    fn jump_recipe_key_sensors_carry_default_keys() {
        let asset: LogicGraphAsset = serde_json::from_str(RECIPE_JSON_LIST[0]).unwrap();
        assert_eq!(asset.asset_id, "lga_recipe_jump");
        let sensors: Vec<_> = asset
            .nodes
            .iter()
            .filter(|n| n.node_type_id.as_str() == "sensor.key_pressed")
            .collect();
        assert!(!sensors.is_empty());
        for sensor in &sensors {
            let key = sensor
                .field_values
                .get("key")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            assert!(
                !key.trim().is_empty(),
                "sensor {} must carry a default key (TASK-452)",
                sensor.node_id.as_str()
            );
        }
        for jump_sensor in ["sensor_press", "sensor_key_up"] {
            assert!(
                asset.edges.iter().any(|e| {
                    e.from_node.as_str() == jump_sensor
                        && e.from_port.as_str() == "pressed"
                        && e.to_node.as_str() == "ctrl_gate"
                        && e.to_port.as_str() == "trigger"
                }),
                "{jump_sensor} must feed ctrl_gate.trigger"
            );
        }
        let keys: Vec<&str> = sensors
            .iter()
            .filter_map(|s| s.field_values.get("key").and_then(|v| v.as_str()))
            .collect();
        assert!(keys.contains(&"Space"), "Space jump key present: {keys:?}");
        assert!(
            keys.contains(&"ArrowUp"),
            "ArrowUp jump key present: {keys:?}"
        );
    }

    // TASK-780 (AC2): reproduce the movement rule of the jump
    // recipe through the same command path the `logic.apply_command`
    // route uses (MCP catalog -> CLI logic-apply ->
    // SceneService::apply_logic_command -> model `apply`), then
    // accredit the three route outcomes on the reproduced graph:
    // `logic.validate` finds no issues, `logic.bind`'s stored
    // projection names the graph, and the evaluator turns a held
    // ArrowRight into the observable rightward velocity action on
    // the bound entity (a visible node alone never counts).
    #[test]
    fn movement_rule_reproduced_via_commands_validates_binds_and_moves() {
        use crate::logic_evaluator::{
            PortValue, evaluate_logic_binding_headless, global_node_registry,
            register_logic_graph,
        };
        use crate::logic_graph::{LogicInstance, editor_logic_binding_component};
        use editor_model::logic_operation_log::{LogicCommand, apply};
        use std::collections::HashSet;

        let mut doc = LogicGraphAsset {
            asset_id: "test/task780-move".to_string(),
            logical_path: "test/task780-move".to_string(),
            version: 1,
            ..Default::default()
        };
        for command in [
            LogicCommand::AddNode {
                node_id: crate::logic_graph::NodeId::new("sensor_move_right"),
                role: crate::logic_graph::LogicNodeRole::Sensor,
                node_type_id: crate::logic_graph::NodeTypeId::new("sensor.key_pressed"),
                field_values: serde_json::json!({ "key": "ArrowRight" }),
                controller_id: None,
            },
            LogicCommand::AddNode {
                node_id: crate::logic_graph::NodeId::new("actuator_move_right"),
                role: crate::logic_graph::LogicNodeRole::Actuator,
                node_type_id: crate::logic_graph::NodeTypeId::new("actuator.set_velocity"),
                field_values: serde_json::json!({ "direction": "right", "speed": 220.0 }),
                controller_id: None,
            },
            LogicCommand::ConnectPorts {
                from_node: crate::logic_graph::NodeId::new("sensor_move_right"),
                from_port: crate::logic_graph::PortId::new("pressed"),
                to_node: crate::logic_graph::NodeId::new("actuator_move_right"),
                to_port: crate::logic_graph::PortId::new("trigger"),
            },
        ] {
            apply(&mut doc, &command).expect("movement command applies");
        }
        assert_eq!(doc.nodes.len(), 2, "sensor + actuator reproduced");
        assert_eq!(doc.edges.len(), 1, "pressed -> trigger connected");

        // logic.validate route outcome: no structural issues.
        let issues = crate::logic_validation::validate_logic_graph(
            &doc,
            global_node_registry(),
        );
        assert!(issues.is_empty(), "reproduced graph validates: {issues:?}");

        // logic.bind route outcome: the component the bind stores.
        let component = editor_logic_binding_component(&LogicInstance {
            asset_id: doc.asset_id.clone(),
            version: doc.version,
        });
        assert_eq!(component.values["asset_id"], "test/task780-move");
        assert_eq!(component.values["version"], 1);

        // Observable effect on the bound entity: held ArrowRight
        // decides the rightward velocity; no key, no motion action.
        // (install_fresh_session resolves the delivery port the
        // headless drain reads, as in the TASK-664 headless tests.)
        crate::actuator_bus::test_helpers::install_fresh_session();
        let _ = crate::actuator_bus::drain_actuator_outputs();
        register_logic_graph(doc);
        let entity_bits = 780_001u64;
        let held: HashSet<String> = ["ArrowRight".to_string()].into_iter().collect();
        let outputs =
            evaluate_logic_binding_headless("test/task780-move", 1, entity_bits, &held)
                .expect("held-key evaluation succeeds");
        let velocity = outputs
            .iter()
            .find(|o| o.field == "velocity_x")
            .expect("held ArrowRight decides a velocity_x action");
        assert_eq!(velocity.entity_bits, entity_bits);
        assert!(
            matches!(velocity.value, PortValue::Float(v) if v == 220.0),
            "rightward speed 220 observable, got {:?}",
            velocity.value
        );

        let none: HashSet<String> = HashSet::new();
        let idle =
            evaluate_logic_binding_headless("test/task780-move", 1, entity_bits, &none)
                .expect("idle evaluation succeeds");
        assert!(
            idle.iter().all(|o| !matches!(&o.value, PortValue::Float(v) if *v == 220.0)),
            "no held key must not decide rightward motion: {idle:?}"
        );
    }

    #[test]
    fn seed_is_idempotent() {
        use crate::logic_evaluator::get_logic_graph_asset;
        seed_builtin_recipes();
        let before = get_logic_graph_asset("lga_recipe_jump").unwrap();
        seed_builtin_recipes();
        let after = get_logic_graph_asset("lga_recipe_jump").unwrap();
        // Should be exactly the same (not duplicated)
        assert_eq!(before.asset_id, after.asset_id);
        assert_eq!(before.version, after.version);
    }
}
