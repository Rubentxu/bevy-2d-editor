//! Entity creation templates (TASK-810).
//!
//! Single canonical definition of the initial components an entity is
//! created with on every surface (native scene CLI, MCP server, browser
//! WebMCP adapter, and the GUI "Add entity" action). The composition and
//! the schema-declared defaults are resolved here in Rust: no surface
//! copies component defaults into TypeScript, and none inspects a sample
//! GUI entity to guess them.
//!
//! Two templates exist:
//! - `empty`: no components — the historical contract of
//!   `entity.create` / `Command::CreateEntity`.
//! - `visible`: the starter entity the GUI creates from the Add entity
//!   button (`editor.Transform2D` + `editor.Sprite2D`), with every
//!   schema default materialized.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::component::ComponentInstance;
use crate::schema::{ComponentSchema, ComponentTypeId};
use crate::sprite_material::{SPRITE2D_TYPE_ID, ensure_sprite_material_fields};

/// Template id: bare entity without components (historical contract).
pub const TEMPLATE_EMPTY: &str = "empty";

/// Template id: starter entity matching the GUI Add entity action.
pub const TEMPLATE_VISIBLE: &str = "visible";

/// Component types of the `visible` starter template, in order.
pub const VISIBLE_STARTER_COMPONENT_TYPES: &[&str] = &["editor.Transform2D", SPRITE2D_TYPE_ID];

/// All template ids, in presentation order.
pub const ENTITY_TEMPLATE_IDS: &[&str] = &[TEMPLATE_EMPTY, TEMPLATE_VISIBLE];

/// One entity creation template with its resolved initial components.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntityTemplate {
    /// Stable template identifier (`empty`, `visible`).
    pub id: String,
    /// Human-readable summary of what the template creates.
    pub description: String,
    /// Initial components with schema defaults already materialized.
    pub components: Vec<ComponentInstance>,
}

/// Failure resolving an entity template.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EntityTemplateError {
    /// The requested template id is not defined.
    #[error("Unknown entity template: {0}")]
    UnknownTemplate(String),
    /// A component type required by the template has no known schema.
    #[error("Schema not found for template component: {0}")]
    MissingSchema(String),
}

/// Description and component types of one template id.
fn template_spec(id: &str) -> Option<(&'static str, &'static str, &'static [&'static str])> {
    match id {
        TEMPLATE_EMPTY => Some((
            TEMPLATE_EMPTY,
            "Entity with no components (historical entity.create contract).",
            &[],
        )),
        TEMPLATE_VISIBLE => Some((
            TEMPLATE_VISIBLE,
            "Starter entity with editor.Transform2D and editor.Sprite2D (GUI Add entity).",
            VISIBLE_STARTER_COMPONENT_TYPES,
        )),
        _ => None,
    }
}

/// Component types a template starts with; `None` for an unknown id.
pub fn template_component_types(id: &str) -> Option<&'static [&'static str]> {
    template_spec(id).map(|(_, _, types)| types)
}

/// Materialize one component's initial values: non-null schema defaults
/// (absent keys only) plus the `editor.Sprite2D` material-preset keys —
/// the same shape the processor writes on `CreateEntity`.
fn materialized_values(schema: &ComponentSchema, type_id: &str) -> Value {
    let mut values = Value::Object(serde_json::Map::new());
    if let Some(obj) = values.as_object_mut() {
        for field in &schema.fields {
            if !field.default.is_null() {
                obj.entry(field.name.clone())
                    .or_insert_with(|| field.default.clone());
            }
        }
    }
    if type_id == SPRITE2D_TYPE_ID {
        ensure_sprite_material_fields(&mut values);
    }
    values
}

/// Resolve one template id into concrete components, looking schemas up
/// through `schema_for`.
pub fn resolve_entity_template(
    id: &str,
    schema_for: impl Fn(&str) -> Option<ComponentSchema>,
) -> Result<EntityTemplate, EntityTemplateError> {
    let Some((template_id, description, types)) = template_spec(id) else {
        return Err(EntityTemplateError::UnknownTemplate(id.to_string()));
    };
    let mut components = Vec::with_capacity(types.len());
    for type_id in types {
        let schema = schema_for(type_id)
            .ok_or_else(|| EntityTemplateError::MissingSchema((*type_id).to_string()))?;
        components.push(ComponentInstance {
            type_id: ComponentTypeId::new(*type_id),
            values: materialized_values(&schema, type_id),
        });
    }
    Ok(EntityTemplate {
        id: template_id.to_string(),
        description: description.to_string(),
        components,
    })
}

/// Resolve every defined template, in presentation order.
pub fn entity_templates(
    schema_for: impl Fn(&str) -> Option<ComponentSchema>,
) -> Result<Vec<EntityTemplate>, EntityTemplateError> {
    ENTITY_TEMPLATE_IDS
        .iter()
        .map(|id| resolve_entity_template(id, &schema_for))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{FieldDef, FieldType};
    use serde_json::json;

    fn schema(type_id: &str, fields: Vec<FieldDef>) -> ComponentSchema {
        ComponentSchema {
            extra: Default::default(),
            type_id: ComponentTypeId::new(type_id),
            display_name: type_id.to_string(),
            fields,
            ..ComponentSchema::default()
        }
    }

    fn field(name: &str, field_type: FieldType, default: Value) -> FieldDef {
        FieldDef {
            extra: Default::default(),
            name: name.to_string(),
            field_type,
            default,
            constraints: vec![],
        }
    }

    fn lookup(type_id: &str) -> Option<ComponentSchema> {
        match type_id {
            "editor.Transform2D" => Some(schema(
                type_id,
                vec![
                    field("translation", FieldType::Vec2, json!({"x": 0.0, "y": 0.0})),
                    field("rotation", FieldType::F32, json!(0.0)),
                    field("scale", FieldType::Vec2, json!({"x": 1.0, "y": 1.0})),
                ],
            )),
            SPRITE2D_TYPE_ID => Some(schema(
                type_id,
                vec![
                    field("asset", FieldType::AssetReference, json!("")),
                    field(
                        "color",
                        FieldType::Color,
                        json!({"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}),
                    ),
                    field("anchor", FieldType::Anchor, json!("Center")),
                    // Null default declares "no default": never materialized.
                    field("note", FieldType::String, Value::Null),
                ],
            )),
            _ => None,
        }
    }

    #[test]
    fn empty_template_has_no_components() {
        let template = resolve_entity_template(TEMPLATE_EMPTY, lookup).unwrap();
        assert_eq!(template.id, "empty");
        assert!(template.components.is_empty());
    }

    #[test]
    fn visible_template_matches_gui_starter_components() {
        let template = resolve_entity_template(TEMPLATE_VISIBLE, lookup).unwrap();
        assert_eq!(template.id, "visible");
        let type_ids: Vec<&str> = template
            .components
            .iter()
            .map(|c| c.type_id.as_str())
            .collect();
        assert_eq!(type_ids, vec!["editor.Transform2D", "editor.Sprite2D"]);
        assert_eq!(
            template.components[0].values,
            json!({
                "translation": {"x": 0.0, "y": 0.0},
                "rotation": 0.0,
                "scale": {"x": 1.0, "y": 1.0},
            })
        );
        let sprite = &template.components[1].values;
        assert_eq!(sprite["asset"], json!(""));
        assert_eq!(
            sprite["color"],
            json!({"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0})
        );
        assert_eq!(sprite["anchor"], json!("Center"));
        assert!(sprite.get("note").is_none());
        assert_eq!(sprite["material_preset"], json!("None"));
    }

    #[test]
    fn unknown_template_is_rejected() {
        let error = resolve_entity_template("nope", lookup).unwrap_err();
        assert_eq!(
            error,
            EntityTemplateError::UnknownTemplate("nope".to_string())
        );
    }

    #[test]
    fn missing_schema_is_rejected() {
        let error = resolve_entity_template(TEMPLATE_VISIBLE, |_| None).unwrap_err();
        assert_eq!(
            error,
            EntityTemplateError::MissingSchema("editor.Transform2D".to_string())
        );
    }

    #[test]
    fn templates_list_covers_every_id() {
        let templates = entity_templates(lookup).unwrap();
        let ids: Vec<&str> = templates.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ENTITY_TEMPLATE_IDS.to_vec());
        assert_eq!(
            template_component_types("visible"),
            Some(VISIBLE_STARTER_COMPONENT_TYPES)
        );
        assert_eq!(template_component_types("empty"), Some(&[][..]));
        assert_eq!(template_component_types("nope"), None);
    }
}
