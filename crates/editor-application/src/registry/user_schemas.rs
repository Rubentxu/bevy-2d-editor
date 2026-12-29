//! User-defined component schema registry — H2.2 (single-session composition root).
//!
//! `UserSchemaRegistry` is the canonical implementation of
//! `editor_model::ports::UserSchemaRegistryPort`. It owns both:
//!
//! 1. **Built-in schemas** (6 editor.* schemas seeded at `EditorSession::with_builtins`).
//!    These are immutable from the registry's API perspective — registration and
//!    removal are rejected for any type_id starting with `editor.`.
//! 1b. **Gameplay-kit schemas** (TASK-570: `game.PlayerController` and
//!    `game.EnemyPatrol`, seeded alongside the editor.* set so an empty
//!    project discovers them in the GUI picker and in SDK
//!    `listComponentSchemas` without installing the platformer kit or
//!    knowing the ids. Fields/defaults mirror the canonical schema files
//!    `examples/platformer-minimal/schemas/game.*.schema.json` (also
//!    shipped as `kits/platformer/assets/schemas/`); they are ordinary
//!    registerable entries, so a project schema with the same type_id
//!    still overrides them.
//! 2. **User-defined schemas** added at runtime through `register` / `unregister`.
//!
//! The registry is `Send + Sync`-capable via `Arc<Mutex<...>>` wrappers in
//! `editor_model::ports`. Mutations are routed through the port cell so that
//! `editor-bevy` and `editor-wasm` callers cannot bypass the session boundary
//! (per ADR-0057 — composition root, ADR-0059 — mutation path).

use std::collections::HashMap;

use editor_model::ports::UserSchemaRegistryPort;
use editor_model::schema::{
    ApplyBackPolicy, ComponentSchema, ComponentTypeId, Constraint, FieldDef, FieldType,
    SchemaError, SchemaKind, is_builtin_type, validate_component_schema,
};

/// In-memory registry of component schemas (built-ins + user-defined).
///
/// H2.2: replaces `editor_bevy::schema::ComponentSchemaRegistry` and the
/// `USER_SCHEMAS` thread_local. Constructed by `EditorSession::with_builtins`
/// and registered into the `USER_SCHEMA_REGISTRY` port cell at the
/// composition root (`editor-wasm`).
#[derive(Debug)]
pub struct UserSchemaRegistry {
    schemas: HashMap<ComponentTypeId, ComponentSchema>,
}

impl UserSchemaRegistry {
    /// Create a new empty registry.
    pub fn new() -> Self {
        Self {
            schemas: HashMap::new(),
        }
    }

    /// Create a registry seeded with the 6 built-in editor.* schemas
    /// (Name, Transform2D, Sprite2D, Visible, Locked, LogicBinding) plus
    /// the 2 gameplay-kit schemas (TASK-570: game.PlayerController,
    /// game.EnemyPatrol — mirrors of the platformer kit schema files).
    ///
    /// Returns `Err` only if a future seed introduces a SceneComponent
    /// schema without a `bound_scene_asset_ref`. Today's seeds are all
    /// `Simple`, so `Ok` is guaranteed.
    pub fn with_builtins() -> Result<Self, SchemaError> {
        let mut registry = Self::new();

        // editor.Name
        registry.insert(ComponentSchema {
            extra: Default::default(),
            type_id: ComponentTypeId::new("editor.Name"),
            display_name: "Name".to_string(),
            fields: vec![FieldDef {
                extra: Default::default(),
                name: "name".to_string(),
                field_type: FieldType::String,
                default: serde_json::json!(""),
                constraints: vec![],
            }],
            exports_to_bevy: true,
            source_location: None,
            kind: SchemaKind::Simple,
            bound_scene_asset_ref: None,
            auto_spawn: true,
            apply_back: ApplyBackPolicy::Never,
        })?;

        // editor.Transform2D
        registry.insert(ComponentSchema {
            extra: Default::default(),
            type_id: ComponentTypeId::new("editor.Transform2D"),
            display_name: "Transform 2D".to_string(),
            fields: vec![
                FieldDef {
                    extra: Default::default(),
                    name: "translation".to_string(),
                    field_type: FieldType::Vec2,
                    default: serde_json::json!({"x": 0.0, "y": 0.0}),
                    constraints: vec![],
                },
                FieldDef {
                    extra: Default::default(),
                    name: "rotation".to_string(),
                    field_type: FieldType::F32,
                    default: serde_json::json!(0.0),
                    constraints: vec![],
                },
                FieldDef {
                    extra: Default::default(),
                    name: "scale".to_string(),
                    field_type: FieldType::Vec2,
                    default: serde_json::json!({"x": 1.0, "y": 1.0}),
                    constraints: vec![],
                },
            ],
            exports_to_bevy: true,
            source_location: None,
            kind: SchemaKind::Simple,
            bound_scene_asset_ref: None,
            auto_spawn: true,
            apply_back: ApplyBackPolicy::Never,
        })?;

        // editor.Sprite2D
        registry.insert(ComponentSchema {
            extra: Default::default(),
            type_id: ComponentTypeId::new("editor.Sprite2D"),
            display_name: "Sprite 2D".to_string(),
            fields: vec![
                FieldDef {
                    extra: Default::default(),
                    name: "asset".to_string(),
                    field_type: FieldType::AssetReference,
                    default: serde_json::json!(""),
                    constraints: vec![],
                },
                FieldDef {
                    extra: Default::default(),
                    name: "color".to_string(),
                    field_type: FieldType::Color,
                    default: serde_json::json!({"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}),
                    constraints: vec![],
                },
                FieldDef {
                    extra: Default::default(),
                    name: "anchor".to_string(),
                    field_type: FieldType::Anchor,
                    default: serde_json::json!("Center"),
                    constraints: vec![],
                },
            ],
            exports_to_bevy: true,
            source_location: None,
            kind: SchemaKind::Simple,
            bound_scene_asset_ref: None,
            auto_spawn: true,
            apply_back: ApplyBackPolicy::Never,
        })?;

        // editor.Visible
        registry.insert(ComponentSchema {
            extra: Default::default(),
            type_id: ComponentTypeId::new("editor.Visible"),
            display_name: "Visible".to_string(),
            fields: vec![FieldDef {
                extra: Default::default(),
                name: "visible".to_string(),
                field_type: FieldType::Bool,
                default: serde_json::json!(true),
                constraints: vec![],
            }],
            exports_to_bevy: false,
            source_location: None,
            kind: SchemaKind::Simple,
            bound_scene_asset_ref: None,
            auto_spawn: true,
            apply_back: ApplyBackPolicy::Never,
        })?;

        // editor.Locked
        registry.insert(ComponentSchema {
            extra: Default::default(),
            type_id: ComponentTypeId::new("editor.Locked"),
            display_name: "Locked".to_string(),
            fields: vec![FieldDef {
                extra: Default::default(),
                name: "locked".to_string(),
                field_type: FieldType::Bool,
                default: serde_json::json!(false),
                constraints: vec![],
            }],
            exports_to_bevy: false,
            source_location: None,
            kind: SchemaKind::Simple,
            bound_scene_asset_ref: None,
            auto_spawn: true,
            apply_back: ApplyBackPolicy::Never,
        })?;

        // editor.LogicBinding
        registry.insert(ComponentSchema {
            extra: Default::default(),
            type_id: ComponentTypeId::new("editor.LogicBinding"),
            display_name: "Logic Binding".to_string(),
            fields: vec![
                FieldDef {
                    extra: Default::default(),
                    name: "asset_id".to_string(),
                    field_type: FieldType::AssetReference,
                    default: serde_json::json!(""),
                    constraints: vec![],
                },
                FieldDef {
                    extra: Default::default(),
                    name: "version".to_string(),
                    field_type: FieldType::F32,
                    default: serde_json::json!(1.0),
                    constraints: vec![],
                },
            ],
            exports_to_bevy: true,
            source_location: None,
            kind: SchemaKind::Simple,
            bound_scene_asset_ref: None,
            auto_spawn: true,
            apply_back: ApplyBackPolicy::Never,
        })?;

        // TASK-570: gameplay-kit schemas. Field names, defaults and
        // constraints mirror `examples/platformer-minimal/schemas/
        // game.PlayerController.schema.json` (speed 200, jump_force 400)
        // and `game.EnemyPatrol.schema.json` (speed 60, patrol_range 150,
        // both Min 0) — the same files the platformer kit ships. Seeding
        // them here (the single `with_builtins` source both the GUI
        // composition root and `SceneService` read) makes them
        // discoverable in an empty project with no kit installed.
        registry.insert(ComponentSchema {
            extra: Default::default(),
            type_id: ComponentTypeId::new("game.PlayerController"),
            display_name: "Player Controller".to_string(),
            fields: vec![
                FieldDef {
                    extra: Default::default(),
                    name: "speed".to_string(),
                    field_type: FieldType::F32,
                    default: serde_json::json!(200.0),
                    constraints: vec![],
                },
                FieldDef {
                    extra: Default::default(),
                    name: "jump_force".to_string(),
                    field_type: FieldType::F32,
                    default: serde_json::json!(400.0),
                    constraints: vec![],
                },
            ],
            exports_to_bevy: true,
            source_location: None,
            kind: SchemaKind::Simple,
            bound_scene_asset_ref: None,
            auto_spawn: true,
            apply_back: ApplyBackPolicy::Never,
        })?;

        registry.insert(ComponentSchema {
            extra: Default::default(),
            type_id: ComponentTypeId::new("game.EnemyPatrol"),
            display_name: "Enemy Patrol".to_string(),
            fields: vec![
                FieldDef {
                    extra: Default::default(),
                    name: "speed".to_string(),
                    field_type: FieldType::F32,
                    default: serde_json::json!(60.0),
                    constraints: vec![Constraint::Min(0.0)],
                },
                FieldDef {
                    extra: Default::default(),
                    name: "patrol_range".to_string(),
                    field_type: FieldType::F32,
                    default: serde_json::json!(150.0),
                    constraints: vec![Constraint::Min(0.0)],
                },
            ],
            exports_to_bevy: true,
            source_location: None,
            kind: SchemaKind::Simple,
            bound_scene_asset_ref: None,
            auto_spawn: true,
            apply_back: ApplyBackPolicy::Never,
        })?;

        Ok(registry)
    }

    /// Direct insert helper used by `with_builtins` and tests. Public so the
    /// port-trait `register` impl can delegate to it after built-in checks.
    pub fn insert(&mut self, schema: ComponentSchema) -> Result<(), SchemaError> {
        // TASK-784: registration and reload (load_schema registers
        // through this same port) reject internally incompatible
        // schemas — duplicate fields, empty Enum, Min > Max, or a
        // default that disagrees with its declared type — so the
        // type exposed afterwards matches what `component.set_field`
        // enforces.
        validate_component_schema(&schema).map_err(SchemaError::InvalidSchema)?;
        if schema.kind == SchemaKind::SceneComponent && schema.bound_scene_asset_ref.is_none() {
            return Err(SchemaError::MissingBoundSceneAsset(schema.type_id));
        }
        self.schemas.insert(schema.type_id.clone(), schema);
        Ok(())
    }

    /// Direct remove helper used by tests and the port-trait impl. Returns
    /// the removed schema if found.
    pub fn remove(&mut self, type_id: &str) -> Option<ComponentSchema> {
        self.schemas.remove(type_id)
    }
}

impl Default for UserSchemaRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl UserSchemaRegistryPort for UserSchemaRegistry {
    fn register(&mut self, schema: ComponentSchema) -> Result<(), SchemaError> {
        // Allow overrides of existing entries (built-in or user). For new
        // entries with the `editor.*` prefix, reject — only the canonical
        // seeds should be registered as built-ins. This fixes a pre-existing
        // bug where `bind_scene_to_schema` could not override built-ins.
        let is_existing = self.schemas.contains_key(&schema.type_id);
        if !is_existing && is_builtin_type(&schema.type_id) {
            return Err(SchemaError::CannotRegisterBuiltin(schema.type_id));
        }
        self.insert(schema)
    }

    fn unregister(&mut self, type_id: &str) -> Result<(), SchemaError> {
        if is_builtin_type(type_id) {
            return Err(SchemaError::CannotUnregisterBuiltin(type_id.to_string()));
        }
        self.remove(type_id);
        Ok(())
    }

    fn is_builtin(&self, type_id: &str) -> bool {
        is_builtin_type(type_id)
    }

    fn combined_view(&self) -> Vec<ComponentSchema> {
        self.schemas.values().cloned().collect()
    }

    fn get(&self, type_id: &str) -> Option<ComponentSchema> {
        self.schemas.get(type_id).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_model::schema::{ComponentSchema, FieldDef, FieldType, SchemaKind};

    fn user_schema(type_id: &str) -> ComponentSchema {
        ComponentSchema {
            extra: Default::default(),
            type_id: ComponentTypeId::new(type_id),
            display_name: type_id.to_string(),
            fields: vec![FieldDef {
                extra: Default::default(),
                name: "value".to_string(),
                field_type: FieldType::F32,
                default: serde_json::json!(0.0),
                constraints: vec![],
            }],
            exports_to_bevy: true,
            source_location: None,
            ..Default::default()
        }
    }

    // ───── Built-in seed tests (carry-over from editor-bevy schema tests) ─────

    #[test]
    fn with_builtin_seeds_has_six_editor_plus_two_gameplay_kit() {
        // TASK-570: 6 editor.* built-ins + game.PlayerController +
        // game.EnemyPatrol kit seeds = 8.
        let mut registry = UserSchemaRegistry::with_builtins().unwrap();
        let view = registry.combined_view();
        assert_eq!(view.len(), 8);
    }

    #[test]
    fn with_builtin_seeds_contains_known_type_ids() {
        let mut registry = UserSchemaRegistry::with_builtins().unwrap();
        for id in [
            "editor.Name",
            "editor.Transform2D",
            "editor.Sprite2D",
            "editor.Visible",
            "editor.Locked",
            "editor.LogicBinding",
            "game.PlayerController",
            "game.EnemyPatrol",
        ] {
            assert!(registry.get(id).is_some(), "missing {id}");
        }
    }

    #[test]
    fn with_builtin_seeds_transform2d_fields() {
        let mut registry = UserSchemaRegistry::with_builtins().unwrap();
        let schema = registry.get("editor.Transform2D").unwrap();
        let names: Vec<&str> = schema.fields.iter().map(|f| f.name.as_str()).collect();
        assert!(names.contains(&"translation"));
        assert!(names.contains(&"rotation"));
        assert!(names.contains(&"scale"));
    }

    #[test]
    fn with_builtin_seeds_gameplay_kit_fields_match_kit_schema_files() {
        // TASK-570: seeds mirror examples/platformer-minimal/schemas/
        // game.*.schema.json (also kits/platformer/assets/schemas/).
        let mut registry = UserSchemaRegistry::with_builtins().unwrap();
        let player = registry.get("game.PlayerController").unwrap();
        let player_fields: Vec<(&str, serde_json::Value)> = player
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f.default.clone()))
            .collect();
        assert_eq!(
            player_fields,
            vec![
                ("speed", serde_json::json!(200.0)),
                ("jump_force", serde_json::json!(400.0)),
            ]
        );
        assert!(player.exports_to_bevy);
        let patrol = registry.get("game.EnemyPatrol").unwrap();
        let patrol_fields: Vec<(&str, serde_json::Value, Vec<Constraint>)> = patrol
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f.default.clone(), f.constraints.clone()))
            .collect();
        assert_eq!(
            patrol_fields,
            vec![
                ("speed", serde_json::json!(60.0), vec![Constraint::Min(0.0)]),
                (
                    "patrol_range",
                    serde_json::json!(150.0),
                    vec![Constraint::Min(0.0)]
                ),
            ]
        );
        assert!(patrol.exports_to_bevy);
        // Kit seeds are ordinary entries: a project schema may override.
        assert!(!registry.is_builtin("game.EnemyPatrol"));
    }

    #[test]
    fn with_builtin_seeds_visible_locked_editorial_only() {
        let mut registry = UserSchemaRegistry::with_builtins().unwrap();
        let visible = registry.get("editor.Visible").unwrap();
        assert!(!visible.exports_to_bevy);
        let locked = registry.get("editor.Locked").unwrap();
        assert!(!locked.exports_to_bevy);
    }

    // ───── Port-trait behaviour ─────

    #[test]
    fn register_rejects_builtin() {
        let mut registry = UserSchemaRegistry::with_builtins().unwrap();
        let result = registry.register(user_schema("editor.NewName"));
        assert!(matches!(result, Err(SchemaError::CannotRegisterBuiltin(_))));
    }

    #[test]
    fn register_adds_user_schema() {
        let mut registry = UserSchemaRegistry::with_builtins().unwrap();
        registry.register(user_schema("game.PlayerHealth")).unwrap();
        assert!(registry.get("game.PlayerHealth").is_some());
    }

    #[test]
    fn register_replaces_existing_user() {
        let mut registry = UserSchemaRegistry::with_builtins().unwrap();
        registry.register(user_schema("game.EnemyAI")).unwrap();

        let mut replacement = user_schema("game.EnemyAI");
        replacement.fields.push(FieldDef {
            extra: Default::default(),
            name: "speed".to_string(),
            field_type: FieldType::F32,
            default: serde_json::json!(1.0),
            constraints: vec![],
        });
        registry.register(replacement).unwrap();

        let schema = registry.get("game.EnemyAI").unwrap();
        assert_eq!(schema.fields.len(), 2);
    }

    #[test]
    fn unregister_removes_user_schema() {
        let mut registry = UserSchemaRegistry::with_builtins().unwrap();
        registry.register(user_schema("game.Foo")).unwrap();
        assert!(registry.get("game.Foo").is_some());
        registry.unregister("game.Foo").unwrap();
        assert!(registry.get("game.Foo").is_none());
    }

    #[test]
    fn unregister_rejects_builtin() {
        let mut registry = UserSchemaRegistry::with_builtins().unwrap();
        let result = registry.unregister("editor.Transform2D");
        assert!(matches!(
            result,
            Err(SchemaError::CannotUnregisterBuiltin(_))
        ));
    }

    #[test]
    fn unregister_nonexistent_is_noop() {
        let mut registry = UserSchemaRegistry::with_builtins().unwrap();
        assert!(registry.unregister("game.NeverRegistered").is_ok());
    }

    #[test]
    fn is_builtin_recognises_editor_prefix() {
        let mut registry = UserSchemaRegistry::with_builtins().unwrap();
        assert!(registry.is_builtin("editor.Transform2D"));
        assert!(!registry.is_builtin("game.Player"));
    }

    #[test]
    fn combined_view_includes_builtins_and_user() {
        let mut registry = UserSchemaRegistry::with_builtins().unwrap();
        registry.register(user_schema("game.Bar")).unwrap();
        let view = registry.combined_view();
        assert_eq!(view.len(), 9);
        assert!(view.iter().any(|s| s.type_id == "editor.Name"));
        assert!(view.iter().any(|s| s.type_id == "game.Bar"));
    }

    #[test]
    fn insert_scene_component_requires_bound_asset() {
        let mut registry = UserSchemaRegistry::with_builtins().unwrap();
        let schema = ComponentSchema {
            extra: Default::default(),
            type_id: ComponentTypeId::new("game.Enemy"),
            display_name: "Enemy".to_string(),
            fields: vec![],
            exports_to_bevy: true,
            source_location: None,
            kind: SchemaKind::SceneComponent,
            bound_scene_asset_ref: None,
            ..Default::default()
        };
        let result = registry.register(schema);
        assert!(matches!(
            result,
            Err(SchemaError::MissingBoundSceneAsset(_))
        ));
    }

    #[test]
    fn insert_scene_component_with_bound_asset_succeeds() {
        let mut registry = UserSchemaRegistry::with_builtins().unwrap();
        let schema = ComponentSchema {
            extra: Default::default(),
            type_id: ComponentTypeId::new("game.Enemy"),
            display_name: "Enemy".to_string(),
            fields: vec![],
            exports_to_bevy: true,
            source_location: None,
            kind: SchemaKind::SceneComponent,
            bound_scene_asset_ref: Some("level1".to_string()),
            ..Default::default()
        };
        assert!(registry.register(schema).is_ok());
    }

    // ───── TASK-784: registration gate + reload parity (schemas/set_field routes) ─────

    fn incompatible_schema(type_id: &str, field: FieldDef) -> ComponentSchema {
        ComponentSchema {
            extra: Default::default(),
            type_id: ComponentTypeId::new(type_id),
            display_name: type_id.to_string(),
            fields: vec![field],
            exports_to_bevy: true,
            source_location: None,
            ..Default::default()
        }
    }

    #[test]
    fn register_rejects_incompatible_schemas() {
        let mut registry = UserSchemaRegistry::with_builtins().unwrap();

        // Default disagrees with the declared type.
        let bad_default = incompatible_schema(
            "game.BadDefault",
            FieldDef {
                extra: Default::default(),
                name: "speed".to_string(),
                field_type: FieldType::F32,
                default: serde_json::json!("fast"),
                constraints: vec![],
            },
        );
        let result = registry.register(bad_default);
        assert!(
            matches!(result, Err(SchemaError::InvalidSchema(_))),
            "bad default must reject, got {result:?}"
        );
        assert!(registry.get("game.BadDefault").is_none());

        // Empty Enum variants.
        let empty_enum = incompatible_schema(
            "game.EmptyEnum",
            FieldDef {
                extra: Default::default(),
                name: "mode".to_string(),
                field_type: FieldType::Enum { variants: vec![] },
                default: serde_json::Value::Null,
                constraints: vec![],
            },
        );
        assert!(matches!(
            registry.register(empty_enum),
            Err(SchemaError::InvalidSchema(_))
        ));

        // Duplicate field names.
        let mut dup = user_schema("game.Dup");
        dup.fields.push(FieldDef {
            extra: Default::default(),
            name: "value".to_string(),
            field_type: FieldType::Bool,
            default: serde_json::json!(true),
            constraints: vec![],
        });
        assert!(matches!(
            registry.register(dup),
            Err(SchemaError::InvalidSchema(_))
        ));
    }

    #[test]
    fn reloaded_schema_exposes_rust_type_to_field_validation() {
        // AC2 parity: serialize a Rust-built schema, simulate the
        // reload route (fresh JSON parse + register), then judge
        // writes against the reloaded schema. Before the FieldType
        // Deserialize fix the reloaded "F32" became
        // ComponentRef("F32") and this rejected numbers / accepted
        // strings — the opposite of the Rust-exposed type.
        let original = ComponentSchema {
            extra: Default::default(),
            type_id: ComponentTypeId::new("game.Speedy"),
            display_name: "Speedy".to_string(),
            fields: vec![FieldDef {
                extra: Default::default(),
                name: "speed".to_string(),
                field_type: FieldType::F32,
                default: serde_json::json!(1.0),
                constraints: vec![
                    editor_model::schema::Constraint::Min(0.0),
                    editor_model::schema::Constraint::Max(10.0),
                ],
            }],
            exports_to_bevy: true,
            source_location: None,
            ..Default::default()
        };
        let json = serde_json::to_string(&original).unwrap();
        let reloaded: ComponentSchema = serde_json::from_str(&json).unwrap();

        let mut registry = UserSchemaRegistry::with_builtins().unwrap();
        registry.register(reloaded).unwrap();
        let exposed = registry.get("game.Speedy").unwrap();
        assert_eq!(exposed.fields[0].field_type, FieldType::F32);

        assert!(
            editor_model::schema::validate_field_value(
                &exposed,
                "speed",
                &serde_json::json!("fast")
            )
            .is_err()
        );
        assert!(
            editor_model::schema::validate_field_value(&exposed, "speed", &serde_json::json!(5))
                .is_ok()
        );
        assert!(
            editor_model::schema::validate_field_value(&exposed, "speed", &serde_json::json!(99))
                .is_err()
        );
    }

    #[test]
    fn reload_rejects_unknown_field_type_names() {
        // The reload route (component.schemas after load_schema)
        // must reject incompatible type names instead of exposing
        // them reinterpreted.
        let json = r#"{
            "type_id": "game.Bad",
            "display_name": "Bad",
            "exports_to_bevy": true,
            "fields": [{"name": "q", "field_type": "Quaternion", "default": null, "constraints": []}]
        }"#;
        assert!(serde_json::from_str::<ComponentSchema>(json).is_err());
    }
}
