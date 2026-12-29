//! Component Schema Registry — Bevy adapter facade.
//!
//! H2.2 (single-session composition root): this module is a thin
//! Bevy-side facade over the canonical registry in
//! `editor_application::registry::user_schemas`, accessed via the
//! `UserSchemaRegistryPort` port cell in `editor_model::ports`.
//!
//! Value types (`ComponentSchema`, `FieldType`, `Constraint`, `FieldDef`,
//! `SourceLocation`, `SchemaKind`, `SchemaError`, `ApplyBackPolicy`,
//! `ComponentTypeId`) are re-exported from `editor_model::schema` so
//! existing call sites continue to compile. The legacy `REGISTRY`
//! `OnceLock<ComponentSchemaRegistry>` and `USER_SCHEMAS` `thread_local!`
//! have been removed — built-in seeds live on `EditorSession.user_schemas`
//! at the WASM composition root.
//!
//! The facade functions in this module are kept for backward source
//! compatibility with WASM exports and Bevy internals:
//!
//! - `register_schema` / `unregister_schema` delegate to the port cell.
//! - `combined_registry()` returns a `Vec<ComponentSchema>` snapshot from
//!   the port cell (callers that previously iterated `ComponentSchemaRegistry`
//!   must be updated to iterate the `Vec` — see `code_export.rs`).
//! - `is_builtin_type` delegates to `editor_model::schema::is_builtin_type`.

pub use editor_model::schema::{
    ApplyBackPolicy, ComponentSchema, ComponentTypeId, Constraint, FieldDef, FieldType,
    SchemaError, SchemaKind, SourceLocation, is_builtin_type,
};

use std::sync::Arc;

// ─────────────────────────────────────────────────────────────────────────────
// Mutable user-schema facade (H2.2 — port-cell-backed)
// ─────────────────────────────────────────────────────────────────────────────

/// Register a user-defined schema in memory (does NOT save to OPFS).
/// Built-in `editor.*` schemas are rejected.
pub fn register_schema(schema: ComponentSchema) -> Result<(), SchemaError> {
    crate::schema::ports_bridge::with_registry_write(|reg| reg.register(schema))
}

/// Unregister a user-defined schema from memory (does NOT delete OPFS file).
/// Built-in `editor.*` schemas are rejected. Missing schemas are a no-op success.
pub fn unregister_schema(type_id: &str) -> Result<(), SchemaError> {
    crate::schema::ports_bridge::with_registry_write(|reg| reg.unregister(type_id))
}

/// Returns a snapshot of all schemas (built-ins + user-defined).
///
/// H2.2: returns `Vec<ComponentSchema>` instead of the legacy
/// `ComponentSchemaRegistry` struct (which moved to
/// `editor_application::registry::user_schemas::UserSchemaRegistry`).
/// Callers that need iteration should iterate the `Vec` directly; callers
/// that need lookup should call `get_schema(type_id)`.
pub fn combined_registry() -> Vec<ComponentSchema> {
    crate::schema::ports_bridge::with_registry_read(|reg| reg.combined_view())
}

/// Look up a schema by type_id from the combined (built-ins + user) view.
///
/// H2.2 replacement for the previous `ComponentSchemaRegistry::get` method
/// on the returned-by-`combined_registry()` value.
pub fn get_schema(type_id: &str) -> Option<ComponentSchema> {
    crate::schema::ports_bridge::with_registry_read(|reg| reg.get(type_id))
}

/// Iterate the combined (built-ins + user) view.
///
/// H2.2 replacement for the previous `ComponentSchemaRegistry::iter`.
/// Provided as a free function because `Vec` already has `iter()`; this
/// exists for source-compat with sites that used `combined_registry().iter()`.
pub fn iter_schemas() -> Vec<ComponentSchema> {
    combined_registry()
}

// ─────────────────────────────────────────────────────────────────────────────
// Internal: ports bridge helper
// ─────────────────────────────────────────────────────────────────────────────

/// Test-only helper used by `editor-bevy` unit tests to initialise the
/// `USER_SCHEMA_REGISTRY` port cell with the 6 built-in schemas.
///
/// H2.2: `editor-bevy` cannot import `editor_application::UserSchemaRegistry`
/// directly (H1.4 dependency direction), so the seed data is duplicated
/// here as a test fixture. The canonical seeds live in
/// `editor_application::registry::user_schemas::UserSchemaRegistry::with_builtins`.
///
/// Production code MUST NOT use this module — production code path is
/// `editor_wasm::init_project_store` → installed composition root →
/// `editor-bevy` facades.
#[doc(hidden)]
pub mod __test_only {
    use super::*;
    use editor_model::ports::UserSchemaRegistryPort;
    use std::sync::{Arc, Mutex};

    fn seed() -> Vec<ComponentSchema> {
        vec![
            ComponentSchema {
                extra: Default::default(),
                type_id: crate::schema::ComponentTypeId::new("editor.Name"),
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
                ..Default::default()
            },
            ComponentSchema {
                extra: Default::default(),
                type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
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
                ..Default::default()
            },
            ComponentSchema {
                extra: Default::default(),
                type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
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
                ..Default::default()
            },
            ComponentSchema {
                extra: Default::default(),
                type_id: crate::schema::ComponentTypeId::new("editor.Visible"),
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
                ..Default::default()
            },
            ComponentSchema {
                extra: Default::default(),
                type_id: crate::schema::ComponentTypeId::new("editor.Locked"),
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
                ..Default::default()
            },
            ComponentSchema {
                extra: Default::default(),
                type_id: crate::schema::ComponentTypeId::new("editor.LogicBinding"),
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
                ..Default::default()
            },
        ]
    }

    /// Register the test registry in the port cell. Idempotent within a
    /// single test process — re-registration is a no-op.
    pub fn register_builtins() {
        // Use a one-shot inner registry; the port cell stores an Arc clone.
        struct TestRegistry {
            schemas: HashMap<crate::schema::ComponentTypeId, ComponentSchema>,
        }
        impl UserSchemaRegistryPort for TestRegistry {
            fn register(&mut self, schema: ComponentSchema) -> Result<(), SchemaError> {
                self.schemas.insert(schema.type_id.clone(), schema);
                Ok(())
            }
            fn unregister(&mut self, type_id: &str) -> Result<(), SchemaError> {
                self.schemas.remove(type_id);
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

        let mut registry = TestRegistry {
            schemas: HashMap::new(),
        };
        for schema in seed() {
            // Built-in seed: bypass `register` validation (it would reject
            // editor.* as new entries). Use insert directly.
            registry.schemas.insert(schema.type_id.clone(), schema);
        }
        let arc: Arc<Mutex<dyn UserSchemaRegistryPort>> = Arc::new(Mutex::new(registry));
        // Merge into the installed root (not wholesale replace): tests
        // register the session first and the schemas second on the same
        // thread, and both fields must survive (TASK-322).
        let root = editor_model::ports::composition_root()
            .unwrap_or_default()
            .with_user_schema_registry(Arc::clone(&arc));
        editor_model::ports::install_composition_root(root);
    }

    /// Returns the test registry handle (used by tests that want to add
    /// user schemas to the same registry the facades see).
    pub fn handle() -> Arc<Mutex<dyn UserSchemaRegistryPort>> {
        crate::ports_bridge::with_user_schema_registry().expect(
            "register_builtins() must be called before handle() — typically via \
             init_user_schema_registry() in test setup",
        )
    }
}

// Re-export HashMap for the test-only module above.
use std::collections::HashMap;

mod ports_bridge {
    use super::*;
    use editor_model::ports::UserSchemaRegistryPort;

    /// Convenience: run `f` with the registered registry (or panic if not
    /// initialised, since Bevy facade calls assume the composition root
    /// has been wired).
    ///
    /// Bevy systems that run before `editor_wasm::init_project_store`
    /// would panic here — but per ADR-0057, the composition root is the
    /// only owner of session lifecycle, so the cell is always populated
    /// before any Bevy system observes the editor.
    ///
    /// `read_only` selects between `&*guard` (for `is_builtin`,
    /// `combined_view`, `get`) and `&mut *guard` (for `register`,
    /// `unregister`). The caller picks the variant at the call site.
    pub(crate) fn with_registry_read<R>(f: impl FnOnce(&dyn UserSchemaRegistryPort) -> R) -> R {
        let arc: Arc<std::sync::Mutex<dyn UserSchemaRegistryPort>> = crate::ports_bridge::with_user_schema_registry().expect(
            "USER_SCHEMA_REGISTRY not initialised — composition root must call \
             `crate::ports_bridge::with_user_schema_registry` (installed composition root) before Bevy \
             systems observe the editor",
        );
        let guard = arc.lock().expect("USER_SCHEMA_REGISTRY lock poisoned");
        f(&*guard)
    }

    pub(crate) fn with_registry_write<R>(
        f: impl FnOnce(&mut dyn UserSchemaRegistryPort) -> R,
    ) -> R {
        let arc: Arc<std::sync::Mutex<dyn UserSchemaRegistryPort>> = crate::ports_bridge::with_user_schema_registry().expect(
            "USER_SCHEMA_REGISTRY not initialised — composition root must call \
             `crate::ports_bridge::with_user_schema_registry` (installed composition root) before Bevy \
             systems observe the editor",
        );
        let mut guard = arc.lock().expect("USER_SCHEMA_REGISTRY lock poisoned");
        f(&mut *guard)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Schema catalog workflows (TASK-725, R26 b31)
//
// The catalog/authoring operations that used to live in the `editor-bevy`
// root now live here, next to `register_schema`/`combined_registry`. The
// cores are typed and `JsValue`-free (except the OPFS workflows at the
// bottom, which are `pub(crate)` and only reachable from the root
// `#[wasm_bindgen]` wrappers) so they are exercisable from native tests.
// Error `Display` texts reproduce the historical JS strings exactly.
// ─────────────────────────────────────────────────────────────────────────────

/// Errors of the schema-catalog workflows, by cause, so the root
/// wrappers can reproduce the historical JS encodings exactly.
#[derive(Debug)]
pub enum SchemaCatalogError {
    /// JSON parse failure (`Parse error: …`).
    Parse(String),
    /// Registry refusal (built-in protection, validation, …).
    Registry(SchemaError),
    /// No schema with the given type_id (`Schema not found: …`).
    NotFound(String),
    /// Serialization failure (message preserved verbatim).
    Serialize(String),
    /// `create_scene_component` received a non-SceneComponent schema.
    WrongKind,
    /// `create_scene_component` received an empty/missing binding.
    MissingBinding,
}

impl std::fmt::Display for SchemaCatalogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(e) => write!(f, "Parse error: {}", e),
            Self::Registry(e) => write!(f, "{}", e),
            Self::NotFound(type_id) => write!(f, "Schema not found: {}", type_id),
            Self::Serialize(e) => write!(f, "{}", e),
            Self::WrongKind => write!(f, "create_scene_component requires kind = SceneComponent"),
            Self::MissingBinding => {
                write!(f, "create_scene_component requires non-empty bound_scene_asset_ref")
            }
        }
    }
}

impl std::error::Error for SchemaCatalogError {}

impl From<SchemaError> for SchemaCatalogError {
    fn from(e: SchemaError) -> Self {
        Self::Registry(e)
    }
}

/// Serialize the schema registered under `type_id` (historical
/// `get_schema_json` core from the root).
pub fn schema_json(type_id: &str) -> Result<String, SchemaCatalogError> {
    let schema = get_schema(type_id).ok_or_else(|| SchemaCatalogError::NotFound(type_id.to_string()))?;
    serde_json::to_string(&schema).map_err(|e| SchemaCatalogError::Serialize(e.to_string()))
}

/// Source-location JSON for `type_id`, or `"null"` when the type is
/// unknown or carries no location (historical behavior).
pub fn source_location_json(type_id: &str) -> String {
    match get_schema(type_id) {
        Some(schema) => {
            serde_json::to_string(&schema.source_location).unwrap_or_else(|_| "null".to_string())
        }
        None => "null".to_string(),
    }
}

/// Stable IDs of entities in `doc` carrying a component of `type_id`.
pub fn entity_ids_with_component_type(
    doc: &crate::document::SceneDocument,
    type_id: &str,
) -> Vec<String> {
    doc.entities
        .iter()
        .filter(|e| e.components.iter().any(|c| c.type_id == type_id))
        .map(|e| e.id.as_str().to_string())
        .collect()
}

/// Register a schema from JSON (in-memory only, no OPFS save).
/// Built-in schemas (editor.*) are rejected by the registry.
pub fn register_schema_from_json(schema_json: &str) -> Result<(), SchemaCatalogError> {
    let schema: ComponentSchema =
        serde_json::from_str(schema_json).map_err(|e| SchemaCatalogError::Parse(e.to_string()))?;
    register_schema(schema)?;
    Ok(())
}

/// Create a new SceneComponent schema and register it. Returns the
/// registered schema's `type_id`. The schema's `kind` MUST be
/// `SceneComponent` and `bound_scene_asset_ref` MUST be non-empty;
/// the bound asset itself is not validated here (the caller creates
/// it via the scene-asset catalog first), exactly as before.
pub fn create_scene_component(schema_json: &str) -> Result<String, SchemaCatalogError> {
    let schema: ComponentSchema =
        serde_json::from_str(schema_json).map_err(|e| SchemaCatalogError::Parse(e.to_string()))?;
    if schema.kind != SchemaKind::SceneComponent {
        return Err(SchemaCatalogError::WrongKind);
    }
    match &schema.bound_scene_asset_ref {
        Some(s) if !s.is_empty() => {}
        _ => return Err(SchemaCatalogError::MissingBinding),
    }
    let type_id = schema.type_id.to_string();
    register_schema(schema)?;
    Ok(type_id)
}

/// Bind an existing schema to a scene asset, or clear the binding
/// (`None`/empty downgrades SceneComponent → Simple). Re-registers
/// the mutated schema through the standard path.
pub fn bind_scene_to_schema(
    type_id: &str,
    scene_asset_id: Option<&str>,
) -> Result<(), SchemaCatalogError> {
    let mut schema =
        get_schema(type_id).ok_or_else(|| SchemaCatalogError::NotFound(type_id.to_string()))?;
    match scene_asset_id {
        Some(s) if !s.is_empty() => {
            schema.kind = SchemaKind::SceneComponent;
            schema.bound_scene_asset_ref = Some(s.to_string());
        }
        _ => {
            schema.kind = SchemaKind::Simple;
            schema.bound_scene_asset_ref = None;
        }
    }
    register_schema(schema)?;
    Ok(())
}

/// Type IDs of the combined registry (built-ins + user), in registry order.
pub fn list_schema_type_ids() -> Vec<ComponentTypeId> {
    combined_registry().into_iter().map(|s| s.type_id).collect()
}

/// All schemas with `kind = SceneComponent` from the combined registry.
pub fn list_scene_component_schemas() -> Vec<ComponentSchema> {
    combined_registry()
        .into_iter()
        .filter(|s| s.kind == SchemaKind::SceneComponent)
        .collect()
}

/// Combined registry size (built-ins + user).
pub fn combined_registry_size() -> usize {
    combined_registry().len()
}

/// The full combined registry (built-ins + user) as a JSON array string;
/// `"[]"` on serialization failure, as before.
pub fn combined_schemas_json() -> String {
    let schemas = combined_registry();
    serde_json::to_string(&schemas).unwrap_or_else(|_| "[]".to_string())
}

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsValue;

/// Helper: update project.json's schemas list (add or remove a type_id).
#[cfg(target_arch = "wasm32")]
pub(crate) async fn update_project_schemas(type_id: &str, add: bool) -> Result<(), String> {
    let mut project = if crate::js_exists(crate::persistence::PROJECT_FILE).await {
        match crate::js_load_file(crate::persistence::PROJECT_FILE).await {
            Ok(json_str) => {
                match serde_json::from_str::<crate::ProjectMetadata>(&json_str) {
                    Ok(mut pm) => {
                        // SEM-5 (SDD-0046 S3): same as update_project_metadata —
                        // a silent default here would destroy a future-version
                        // project.json on write-back.
                        let v = editor_model::migration::parse_version_string(
                            "crate::ProjectMetadata",
                            &pm.version,
                        )
                        .map_err(|e| e.to_string())?;
                        editor_model::migration::migrate::project_metadata(v, &mut pm)
                            .map_err(|e| e.to_string())?;
                        pm
                    }
                    Err(_) => crate::ProjectMetadata::default(),
                }
            }
            Err(_) => crate::ProjectMetadata::default(),
        }
    } else {
        crate::ProjectMetadata::default()
    };

    if add {
        if !project.schemas.contains(&type_id.to_string()) {
            project.schemas.push(type_id.to_string());
        }
    } else {
        project.schemas.retain(|s| s != type_id);
    }

    let json = serde_json::to_string(&project).map_err(|e| e.to_string())?;
    crate::js_save_file(crate::persistence::PROJECT_FILE, &json).await
}


/// Save a schema to OPFS at `schemas/<type_id>.schema.json`.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn save_schema(type_id: &str) -> Result<String, JsValue> {
    let schema_json = schema_json(type_id).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let path = crate::persistence::schema_path(type_id);
    crate::js_save_file(&path, &schema_json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;
    update_project_schemas(type_id, true)
        .await
        .map_err(|e| JsValue::from_str(&e))?;
    Ok(path)
}


/// Load a schema from OPFS and register it in the combined registry.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn load_schema(type_id: &str) -> Result<String, JsValue> {
    let path = crate::persistence::schema_path(type_id);
    let json_str = crate::js_load_file(&path)
        .await
        .map_err(|e| JsValue::from_str(&e))?;
    let schema: ComponentSchema = serde_json::from_str(&json_str)
        .map_err(|e| JsValue::from_str(&format!("Parse error: {}", e)))?;
    register_schema(schema).map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(json_str)
}


/// Delete a schema from OPFS and unregister it (built-ins protected).
#[cfg(target_arch = "wasm32")]
pub(crate) async fn delete_schema(type_id: &str) -> Result<(), JsValue> {
    if is_builtin_type(type_id) {
        return Err(JsValue::from_str("Cannot delete built-in schema"));
    }
    let path = crate::persistence::schema_path(type_id);
    let promise = crate::opfs_delete_file_raw(&path);
    crate::js_await(promise)
        .await
        .map_err(|e| JsValue::from_str(&format!("{:?}", e)))?;
    unregister_schema(type_id).map_err(|e| JsValue::from_str(&e.to_string()))?;
    update_project_schemas(type_id, false)
        .await
        .map_err(|e| JsValue::from_str(&e))?;
    Ok(())
}

