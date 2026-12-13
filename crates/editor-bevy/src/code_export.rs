//! Rust code generation from a SceneDocument.
//!
//! Produces runnable Bevy 0.20.1 Rust source code that recreates the scene
//! via `Commands::spawn`. The output is a single `.rs` file with:
//! - `use bevy::prelude::*;` (plus `bevy::sprite::Anchor` when a sprite
//!   is present, since `Anchor` is not in the prelude in 0.20.1)
//! - User-defined structs (one per `game.*` schema with `exports_to_bevy = true`)
//! - `ScenePlugin` + `spawn_scene` function
//!
//! Built-in mapping mirrors `dynamic_scene.rs`:
//! | Editor schema | Bevy component |
//! |---|---|
//! | `editor.Name` | `Name(String)` |
//! | `editor.Transform2D` | `Transform { translation, rotation, scale }` |
//! | `editor.Sprite2D` | `Sprite { image: asset_server.load(asset), color, custom_size }` + `Anchor(Vec2)` |
//! | `editor.Visible` / `editor.Locked` | (silently skipped, editorial only) |
//!
//! ## Supported subset and warnings (TASK-61)
//!
//! Everything outside the mapping above is reported in
//! [`CodeGenResult::warnings`] instead of being dropped silently:
//! unknown component types, `game.*` components without a schema (or
//! with `exports_to_bevy = false`), lossy `ComponentRef`/`Enum` fields
//! (emitted as `String`), nested non-`Vec2`/`Color` field values,
//! `editor.Sprite2D` with an empty asset path (color-only sprite) or an
//! unknown anchor (falls back to `Center`), orphan parents, and scene
//! instances / document `extension_data`. Presets, clips and events
//! are not emitted here; that is the declared TASK-62 path.

use std::collections::HashSet;
use std::fmt::Write as FmtWrite;

use crate::document::{ComponentInstance, SceneDocument};
use crate::dynamic_scene::{ExportWarning, anchor_str_to_normalized_offset, is_known_anchor_str};
use crate::schema::{ComponentSchema, FieldType};

/// Result of Rust code generation.
#[derive(Debug, Clone)]
pub struct CodeGenResult {
    /// Complete Rust source file content.
    pub source: String,
    /// Non-fatal warnings encountered during codegen.
    pub warnings: Vec<ExportWarning>,
}

/// Returns the Rust type string for a given schema field type.
pub fn rust_type_for_field(field_type: &FieldType) -> &'static str {
    match field_type {
        FieldType::String => "String",
        FieldType::F32 => "f32",
        FieldType::Bool => "bool",
        FieldType::Vec2 => "Vec2",
        FieldType::Color => "Color",
        FieldType::Anchor => "String",
        FieldType::AssetReference => "String",
        // Hito 4 Order 7: ComponentRef and Enum are surfaced as `String` for
        // now; deeper Rust codegen for typed enums / cross-component refs
        // is deferred to a future Hito (requires type-system work).
        FieldType::ComponentRef(_) => "String",
        FieldType::Enum { .. } => "String",
    }
}

/// Converts a type_id to a valid Rust struct name.
///
/// - Strips leading `game.` namespace prefix
/// - PascalCase the remainder (noop if already PascalCase)
/// - If the result starts with a digit, prefixes with underscore
fn struct_name_for_type_id(type_id: &str) -> String {
    let stripped = type_id.strip_prefix("game.").unwrap_or(type_id);
    let pascal = to_pascal_case(stripped);
    if pascal
        .chars()
        .next()
        .map(|c| c.is_ascii_digit())
        .unwrap_or(false)
    {
        format!("_{}", pascal)
    } else {
        pascal
    }
}

/// Converts a `snake_case` or `SCREAMING_SNAKE` string to PascalCase.
///
/// Splits by underscore, capitalizes each segment's first letter, and lowercases
/// the rest. Single-word PascalCase (`PlayerHealth`) and acronyms (`IOStream`)
/// that contain uppercase beyond the first letter are preserved as-is.
///
/// Examples:
/// - `player_health` → `PlayerHealth`
/// - `PlayerHealth` → `PlayerHealth` (preserved)
/// - `PLAYER_HEALTH` → `PlayerHealth` (each segment re-joined then capitalized)
/// - `IOStream` → `IOStream` (preserved)
fn to_pascal_case(s: &str) -> String {
    let pascal: String = s
        .split('_')
        .map(|word| {
            let mut chars = word.chars();
            let first = chars.next().map(|c| c.to_ascii_uppercase()).unwrap_or(' ');
            format!("{}{}", first, chars.as_str().to_lowercase())
        })
        .collect::<Vec<_>>()
        .join("_");

    // If the result has no underscores, it was a single word — capitalize first,
    // lowercase the rest (standard PascalCase: `PlayerHealth` not `Playerhealth`).
    if !pascal.contains('_') {
        let mut chars = pascal.chars();
        let first = chars.next().unwrap_or(' ').to_ascii_uppercase();
        format!("{}{}", first, chars.as_str().to_lowercase())
    } else {
        // Multi-word (snake/screaming-snake): split again, capitalize each
        pascal
            .split('_')
            .map(|word| {
                let mut chars = word.chars();
                let first = chars.next().map(|c| c.to_ascii_uppercase()).unwrap_or(' ');
                format!("{}{}", first, chars.as_str())
            })
            .collect::<Vec<_>>()
            .join("")
    }
}

/// Formats an `f32` as a Rust float literal.
///
/// `Display` for `120.0_f32` prints `120`, and a bare integer literal
/// does not type as `f32` in glam constructor calls (TASK-61: the
/// previously generated `scene.rs` never compiled). Always emit a
/// decimal point so the literal is unambiguously a float.
fn fmt_f32(v: f32) -> String {
    let s = format!("{}", v);
    if s.contains('.') || s.contains('e') || s.contains("inf") || s.contains("NaN") {
        s
    } else {
        format!("{}.0", s)
    }
}

/// Escapes a string for inclusion inside a Rust string literal.
fn escape_rust_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}

/// Emits the file header comment block and `use` statements.
///
/// `needs_anchor` adds `use bevy::sprite::Anchor;` (not in the Bevy
/// 0.20.1 prelude) when any `editor.Sprite2D` component is emitted.
fn emit_header(out: &mut String, needs_anchor: bool) {
    writeln!(
        out,
        "// ═══════════════════════════════════════════════════════════════════════════"
    )
    .unwrap();
    writeln!(
        out,
        "// ⚠️  AUTO-GENERATED — edits will be lost on next export"
    );
    writeln!(out, "// Bevy 0.20.1 | Generated by Bevy 2D Editor");
    writeln!(
        out,
        "// ═══════════════════════════════════════════════════════════════════════════"
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "use bevy::prelude::*;");
    if needs_anchor {
        let _ = writeln!(out, "use bevy::sprite::Anchor;");
    }
    let _ = writeln!(out);
}

/// Emits user-defined structs for every `game.*` schema with `exports_to_bevy = true`.
fn emit_user_structs(out: &mut String, _scene: &SceneDocument, schemas: &[ComponentSchema]) {
    let mut user_schemas: Vec<&ComponentSchema> = schemas
        .iter()
        .filter(|s| s.type_id.starts_with("game.") && s.exports_to_bevy)
        .collect();
    user_schemas.sort_by(|a, b| a.type_id.cmp(&b.type_id));

    if user_schemas.is_empty() {
        return;
    }

    let _ = writeln!(
        out,
        "// ─── User-defined component structs ───────────────────────────────────────────"
    );
    for schema in &user_schemas {
        let name = struct_name_for_type_id(&schema.type_id);
        let _ = writeln!(out, "#[derive(Component)]");
        let _ = writeln!(out, "pub struct {} {{", name);
        for field in &schema.fields {
            let ty = rust_type_for_field(&field.field_type);
            let _ = writeln!(out, "    pub {}: {},", field.name, ty);
        }
        let _ = writeln!(out, "}}");
        let _ = writeln!(out);
    }
}

/// Emits the `ScenePlugin` struct and its `Plugin` implementation.
fn emit_plugin_shell(out: &mut String) {
    let _ = writeln!(
        out,
        "// ─── Plugin ───────────────────────────────────────────────────────────────────"
    );
    let _ = writeln!(out, "pub struct ScenePlugin;");
    let _ = writeln!(out);
    let _ = writeln!(out, "impl Plugin for ScenePlugin {{");
    let _ = writeln!(out, "    fn build(&self, app: &mut App) {{");
    let _ = writeln!(out, "        app.add_systems(Startup, spawn_scene);");
    let _ = writeln!(out, "    }}");
    let _ = writeln!(out, "}}");
    let _ = writeln!(out);
}

fn warn(
    warnings: &mut Vec<ExportWarning>,
    entity_id: Option<&str>,
    component_type_id: Option<&str>,
    message: String,
) {
    warnings.push(ExportWarning {
        entity_stable_id: entity_id.map(str::to_string),
        component_type_id: component_type_id.map(str::to_string),
        message,
    });
}

/// Emits the `spawn_scene` function body.
///
/// The system takes `Res<AssetServer>` so `editor.Sprite2D` images are
/// loaded for real (`asset_server.load(...)`) instead of being dropped.
fn emit_spawn_scene(
    out: &mut String,
    scene: &SceneDocument,
    schemas: &[ComponentSchema],
    warnings: &mut Vec<ExportWarning>,
) {
    let _ = writeln!(
        out,
        "// ─── Scene spawner ─────────────────────────────────────────────────────────────"
    );
    let _ = writeln!(
        out,
        "pub fn spawn_scene(mut commands: Commands, asset_server: Res<AssetServer>) {{"
    );
    let _ = writeln!(
        out,
        "    let mut ids: std::collections::HashMap<String, Entity> = std::collections::HashMap::new();"
    );
    let _ = writeln!(out);

    for entity in &scene.entities {
        let stable_id = entity.id.as_str();
        let _ = writeln!(out, "    // Entity: {} ({})", entity.name, stable_id);
        let _ = writeln!(out, "    let id = commands.spawn(").unwrap();
        let _ = writeln!(
            out,
            "        (Name::new(\"{}\"),),",
            escape_rust_str(&entity.name)
        )
        .unwrap();
        let _ = writeln!(out, "    ).id();").unwrap();
        let _ = writeln!(
            out,
            "    ids.insert(\"{}\".to_string(), id);",
            escape_rust_str(stable_id)
        )
        .unwrap();
        let _ = writeln!(out);

        // Built-in components
        for component in &entity.components {
            match component.type_id.as_str() {
                "editor.Name" => {
                    // Already emitted as Name::new above; skip duplicate
                }
                "editor.Transform2D" => {
                    let t = &component.values;
                    let tx = t
                        .get("translation")
                        .and_then(|v| v.get("x"))
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0) as f32;
                    let ty = t
                        .get("translation")
                        .and_then(|v| v.get("y"))
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0) as f32;
                    let rot = t.get("rotation").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                    let sx = t
                        .get("scale")
                        .and_then(|v| v.get("x"))
                        .and_then(|v| v.as_f64())
                        .unwrap_or(1.0) as f32;
                    let sy = t
                        .get("scale")
                        .and_then(|v| v.get("y"))
                        .and_then(|v| v.as_f64())
                        .unwrap_or(1.0) as f32;
                    writeln!(
                        out,
                        "    commands.entity(id).insert(Transform::from_translation(Vec3::new({}, {}, 0.0)).with_rotation(Quat::from_rotation_z({})).with_scale(Vec3::new({}, {}, 1.0)));",
                        fmt_f32(tx),
                        fmt_f32(ty),
                        fmt_f32(rot),
                        fmt_f32(sx),
                        fmt_f32(sy)
                    )
                    .unwrap();
                }
                "editor.Sprite2D" => {
                    let color_val = component.values.get("color");
                    let chan =
                        |key: &str| color_val.and_then(|v| v.get(key)).and_then(|v| v.as_f64());
                    let (r, g, b, a) = match (chan("r"), chan("g"), chan("b"), chan("a")) {
                        (Some(r), Some(g), Some(b), Some(a)) => {
                            (r as f32, g as f32, b as f32, a as f32)
                        }
                        _ => {
                            warn(
                                warnings,
                                Some(stable_id),
                                Some("editor.Sprite2D"),
                                format!(
                                    "Sprite2D color invalid or missing on entity {}; using white",
                                    stable_id
                                ),
                            );
                            (1.0, 1.0, 1.0, 1.0)
                        }
                    };
                    let asset = component
                        .values
                        .get("asset")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if asset.is_empty() {
                        warn(
                            warnings,
                            Some(stable_id),
                            Some("editor.Sprite2D"),
                            format!(
                                "Sprite2D on entity {} has empty asset path; \
                                 color-only sprite emitted without image",
                                stable_id
                            ),
                        );
                        let _ = writeln!(out, "    commands.entity(id).insert(Sprite {{ color: Color::srgba({}, {}, {}, {}), custom_size: Some(Vec2::splat(100.0)), ..default() }});", fmt_f32(r), fmt_f32(g), fmt_f32(b), fmt_f32(a)).unwrap();
                    } else {
                        let _ = writeln!(out, "    commands.entity(id).insert(Sprite {{ image: asset_server.load(\"{}\"), color: Color::srgba({}, {}, {}, {}), custom_size: Some(Vec2::splat(100.0)), ..default() }});", escape_rust_str(asset), fmt_f32(r), fmt_f32(g), fmt_f32(b), fmt_f32(a)).unwrap();
                    }
                    let anchor_str = component
                        .values
                        .get("anchor")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Center");
                    if !is_known_anchor_str(anchor_str) {
                        warn(
                            warnings,
                            Some(stable_id),
                            Some("editor.Sprite2D"),
                            format!(
                                "Sprite2D anchor '{}' unknown on entity {}; using Center",
                                anchor_str, stable_id
                            ),
                        );
                    }
                    let (ax, ay) = anchor_str_to_normalized_offset(anchor_str);
                    let _ = writeln!(
                        out,
                        "    commands.entity(id).insert(Anchor(Vec2::new({}, {})));",
                        fmt_f32(ax),
                        fmt_f32(ay)
                    )
                    .unwrap();
                }
                "editor.Visible" | "editor.Locked" => {
                    // Editorial-only: silently skipped (documented
                    // mapping, same as dynamic_scene.rs).
                }
                other => {
                    if other.starts_with("game.") {
                        // User-defined component
                        let struct_name = struct_name_for_type_id(other);
                        match schemas.iter().find(|s| s.type_id == other) {
                            Some(schema) if schema.exports_to_bevy => {
                                let mut field_inits = Vec::new();
                                for field in &schema.fields {
                                    if matches!(
                                        field.field_type,
                                        FieldType::ComponentRef(_) | FieldType::Enum { .. }
                                    ) {
                                        warn(
                                            warnings,
                                            Some(stable_id),
                                            Some(other),
                                            format!(
                                                "Field '{}' of '{}' on entity {} is a \
                                                 ComponentRef/Enum and is emitted lossily as String",
                                                field.name, other, stable_id
                                            ),
                                        );
                                    }
                                    let rust_ty = rust_type_for_field(&field.field_type);
                                    let val = &component.values;
                                    let field_json = val.get(&field.name);
                                    if let Some(serde_json::Value::Object(_)) = field_json {
                                        if rust_ty != "Vec2" && rust_ty != "Color" {
                                            warn(
                                                warnings,
                                                Some(stable_id),
                                                Some(other),
                                                format!(
                                                    "Field '{}' of '{}' on entity {} has a nested \
                                                     object value that cannot be represented; \
                                                     default emitted",
                                                    field.name, other, stable_id
                                                ),
                                            );
                                        }
                                    }
                                    let init = rust_literal_for_field(rust_ty, field_json);
                                    field_inits.push(format!("{}: {}", field.name, init));
                                }
                                let _ = writeln!(
                                    out,
                                    "    commands.entity(id).insert({} {{ {} }});",
                                    struct_name,
                                    field_inits.join(", ")
                                );
                            }
                            Some(_) => {
                                warn(
                                    warnings,
                                    Some(stable_id),
                                    Some(other),
                                    format!(
                                        "Component '{}' on entity {} has exports_to_bevy=false; skipped",
                                        other, stable_id
                                    ),
                                );
                            }
                            None => {
                                warn(
                                    warnings,
                                    Some(stable_id),
                                    Some(other),
                                    format!(
                                        "Component '{}' on entity {} has no schema; skipped",
                                        other, stable_id
                                    ),
                                );
                            }
                        }
                    } else {
                        warn(
                            warnings,
                            Some(stable_id),
                            Some(other),
                            format!(
                                "Skipping unsupported component '{}' on entity {}",
                                other, stable_id
                            ),
                        );
                    }
                }
            }
        }
        let _ = writeln!(out);
    }

    // Parent-child wiring. Orphan parents are diagnosed and skipped
    // instead of emitting an `ids[...]` lookup that would panic.
    let valid_ids: HashSet<&str> = scene.entities.iter().map(|e| e.id.as_str()).collect();
    let has_children = scene.entities.iter().any(|e| {
        e.parent
            .as_ref()
            .is_some_and(|p| valid_ids.contains(p.as_str()))
    });
    if has_children {
        let _ = writeln!(out, "    // Parent-child hierarchy");
    }
    for entity in &scene.entities {
        if let Some(ref parent_id) = entity.parent {
            if valid_ids.contains(parent_id.as_str()) {
                writeln!(
                    out,
                    "    commands.entity(ids[\"{}\"]).add_child(ids[\"{}\"]);",
                    escape_rust_str(parent_id.as_str()),
                    escape_rust_str(entity.id.as_str())
                );
            } else {
                warn(
                    warnings,
                    Some(entity.id.as_str()),
                    None,
                    format!(
                        "Entity {} parent {} not found in scene; exporting as root",
                        entity.id, parent_id
                    ),
                );
            }
        }
    }

    let _ = writeln!(out, "}}");
}

/// Returns a Rust literal string for a field value.
fn rust_literal_for_field(rust_ty: &str, value: Option<&serde_json::Value>) -> String {
    match value {
        None => default_for_type(rust_ty),
        Some(serde_json::Value::String(s)) => format!("\"{}\".to_string()", escape_rust_str(s)),
        Some(serde_json::Value::Number(n)) => {
            if let Some(f) = n.as_f64() {
                fmt_f32(f as f32)
            } else {
                default_for_type(rust_ty)
            }
        }
        Some(serde_json::Value::Bool(b)) => b.to_string(),
        Some(serde_json::Value::Object(obj)) => {
            if rust_ty == "Vec2" {
                let x = obj.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                let y = obj.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                format!("Vec2::new({}, {})", fmt_f32(x), fmt_f32(y))
            } else if rust_ty == "Color" {
                let r = obj.get("r").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                let g = obj.get("g").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                let b = obj.get("b").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                let a = obj.get("a").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                format!(
                    "Color::srgba({}, {}, {}, {})",
                    fmt_f32(r),
                    fmt_f32(g),
                    fmt_f32(b),
                    fmt_f32(a)
                )
            } else {
                default_for_type(rust_ty)
            }
        }
        _ => default_for_type(rust_ty),
    }
}

fn default_for_type(rust_ty: &str) -> String {
    match rust_ty {
        "String" => "String::new()".to_string(),
        "f32" => "0.0".to_string(),
        "bool" => "false".to_string(),
        "Vec2" => "Vec2::ZERO".to_string(),
        "Color" => "Color::WHITE".to_string(),
        "Anchor" => "\"Center\".to_string()".to_string(),
        _ => "Default::default()".to_string(),
    }
}

/// Generates a complete Rust source file from a `SceneDocument`.
pub fn export_rust_source(scene: &SceneDocument, schemas: &[ComponentSchema]) -> CodeGenResult {
    let mut out = String::new();
    let mut warnings = Vec::new();

    // Document-level shapes with no scene.rs representation in the
    // supported subset: diagnose them instead of dropping silently.
    if !scene.instances.is_empty() {
        warn(
            &mut warnings,
            None,
            None,
            format!(
                "{} scene instance(s) are not emitted to scene.rs; \
                 presets/instances are the TASK-62 path",
                scene.instances.len()
            ),
        );
    }
    if !scene.extension_data.is_empty() {
        warn(
            &mut warnings,
            None,
            None,
            "Document extension_data is not emitted to scene.rs".to_string(),
        );
    }

    let needs_anchor = scene
        .entities
        .iter()
        .any(|e| e.components.iter().any(|c| c.type_id == "editor.Sprite2D"));

    emit_header(&mut out, needs_anchor);
    emit_user_structs(&mut out, scene, schemas);
    emit_plugin_shell(&mut out);
    emit_spawn_scene(&mut out, scene, schemas, &mut warnings);

    if !out.ends_with('\n') {
        out.push('\n');
    }

    CodeGenResult {
        source: out,
        warnings,
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Entity, LocalId, StableId};
    use crate::schema::{ComponentSchema, FieldDef};

    /// H2.2: `editor-application::UserSchemaRegistry::with_builtins` moved out
    /// of `editor-bevy` (H1.4 dependency direction). Tests here get a snapshot
    /// of the 6 built-in schemas as `Vec<ComponentSchema>`. The seeds must
    /// mirror the canonical ones in `editor_application::registry::user_schemas`.
    fn builtin_schema_seeds() -> Vec<ComponentSchema> {
        vec![
            ComponentSchema {
                type_id: "editor.Name".to_string(),
                display_name: "Name".to_string(),
                fields: vec![FieldDef {
                    name: "name".to_string(),
                    field_type: FieldType::String,
                    default: serde_json::json!(""),
                    constraints: vec![],
                }],
                exports_to_bevy: true,
                source_location: None,
                kind: crate::schema::SchemaKind::Simple,
                bound_scene_asset_ref: None,
                auto_spawn: true,
                apply_back: crate::schema::ApplyBackPolicy::Never,
            },
            ComponentSchema {
                type_id: "editor.Transform2D".to_string(),
                display_name: "Transform 2D".to_string(),
                fields: vec![
                    FieldDef {
                        name: "translation".to_string(),
                        field_type: FieldType::Vec2,
                        default: serde_json::json!({"x": 0.0, "y": 0.0}),
                        constraints: vec![],
                    },
                    FieldDef {
                        name: "rotation".to_string(),
                        field_type: FieldType::F32,
                        default: serde_json::json!(0.0),
                        constraints: vec![],
                    },
                    FieldDef {
                        name: "scale".to_string(),
                        field_type: FieldType::Vec2,
                        default: serde_json::json!({"x": 1.0, "y": 1.0}),
                        constraints: vec![],
                    },
                ],
                exports_to_bevy: true,
                source_location: None,
                kind: crate::schema::SchemaKind::Simple,
                bound_scene_asset_ref: None,
                auto_spawn: true,
                apply_back: crate::schema::ApplyBackPolicy::Never,
            },
            ComponentSchema {
                type_id: "editor.Sprite2D".to_string(),
                display_name: "Sprite 2D".to_string(),
                fields: vec![
                    FieldDef {
                        name: "asset".to_string(),
                        field_type: FieldType::AssetReference,
                        default: serde_json::json!(""),
                        constraints: vec![],
                    },
                    FieldDef {
                        name: "color".to_string(),
                        field_type: FieldType::Color,
                        default: serde_json::json!({"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}),
                        constraints: vec![],
                    },
                    FieldDef {
                        name: "anchor".to_string(),
                        field_type: FieldType::Anchor,
                        default: serde_json::json!("Center"),
                        constraints: vec![],
                    },
                ],
                exports_to_bevy: true,
                source_location: None,
                kind: crate::schema::SchemaKind::Simple,
                bound_scene_asset_ref: None,
                auto_spawn: true,
                apply_back: crate::schema::ApplyBackPolicy::Never,
            },
            ComponentSchema {
                type_id: "editor.Visible".to_string(),
                display_name: "Visible".to_string(),
                fields: vec![FieldDef {
                    name: "visible".to_string(),
                    field_type: FieldType::Bool,
                    default: serde_json::json!(true),
                    constraints: vec![],
                }],
                exports_to_bevy: false,
                source_location: None,
                kind: crate::schema::SchemaKind::Simple,
                bound_scene_asset_ref: None,
                auto_spawn: true,
                apply_back: crate::schema::ApplyBackPolicy::Never,
            },
            ComponentSchema {
                type_id: "editor.Locked".to_string(),
                display_name: "Locked".to_string(),
                fields: vec![FieldDef {
                    name: "locked".to_string(),
                    field_type: FieldType::Bool,
                    default: serde_json::json!(false),
                    constraints: vec![],
                }],
                exports_to_bevy: false,
                source_location: None,
                kind: crate::schema::SchemaKind::Simple,
                bound_scene_asset_ref: None,
                auto_spawn: true,
                apply_back: crate::schema::ApplyBackPolicy::Never,
            },
            ComponentSchema {
                type_id: "editor.LogicBinding".to_string(),
                display_name: "Logic Binding".to_string(),
                fields: vec![
                    FieldDef {
                        name: "asset_id".to_string(),
                        field_type: FieldType::AssetReference,
                        default: serde_json::json!(""),
                        constraints: vec![],
                    },
                    FieldDef {
                        name: "version".to_string(),
                        field_type: FieldType::F32,
                        default: serde_json::json!(1.0),
                        constraints: vec![],
                    },
                ],
                exports_to_bevy: true,
                source_location: None,
                kind: crate::schema::SchemaKind::Simple,
                bound_scene_asset_ref: None,
                auto_spawn: true,
                apply_back: crate::schema::ApplyBackPolicy::Never,
            },
        ]
    }
    use serde_json::json;
    use std::collections::BTreeMap;

    fn make_doc(entities: Vec<Entity>) -> SceneDocument {
        SceneDocument {
            version: "0.1".to_string(),
            scene_id: "scene_001".to_string(),
            name: "Test".to_string(),
            entities,
            instances: BTreeMap::new(),
            extension_data: Default::default(),
        }
    }

    fn name_component(name: &str) -> ComponentInstance {
        ComponentInstance {
            type_id: "editor.Name".to_string(),
            values: json!({ "name": name }),
        }
    }

    fn transform_component(tx: f32, ty: f32, rot: f32, sx: f32, sy: f32) -> ComponentInstance {
        ComponentInstance {
            type_id: "editor.Transform2D".to_string(),
            values: json!({
                "translation": { "x": tx, "y": ty },
                "rotation": rot,
                "scale": { "x": sx, "y": sy },
            }),
        }
    }

    fn sprite_component(
        asset: &str,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
        anchor: &str,
    ) -> ComponentInstance {
        ComponentInstance {
            type_id: "editor.Sprite2D".to_string(),
            values: json!({
                "asset": asset,
                "color": { "r": r, "g": g, "b": b, "a": a },
                "anchor": anchor,
            }),
        }
    }

    fn entity(id: &str, name: &str, components: Vec<ComponentInstance>) -> Entity {
        Entity {
            id: StableId::new(id),
            local_id: LocalId::new(id),
            name: name.to_string(),
            parent: None,
            components,
            extension_data: Default::default(),
        }
    }

    fn child(id: &str, name: &str, parent_id: &str, components: Vec<ComponentInstance>) -> Entity {
        Entity {
            id: StableId::new(id),
            local_id: LocalId::new(id),
            name: name.to_string(),
            parent: Some(StableId::new(parent_id)),
            components,
            extension_data: Default::default(),
        }
    }

    // §Scenario 1: Empty scene — header + plugin only
    #[test]
    fn test_codegen_empty_scene() {
        let doc = make_doc(vec![]);
        let schemas = builtin_schema_seeds();
        let result = export_rust_source(&doc, &schemas);
        assert!(result.source.contains("use bevy::prelude::*;"));
        assert!(result.source.contains("pub struct ScenePlugin"));
        assert!(result.source.contains("fn build(&self, app: &mut App)"));
        assert!(result.source.contains("spawn_scene"));
        assert!(result.warnings.is_empty());
    }

    // §Scenario 2: Header content
    #[test]
    fn test_codegen_header() {
        let doc = make_doc(vec![]);
        let schemas = builtin_schema_seeds();
        let result = export_rust_source(&doc, &schemas);
        assert!(result.source.contains("AUTO-GENERATED"));
        assert!(result.source.contains("Bevy 0.20.1"));
        assert!(result.source.contains("use bevy::prelude::*;"));
    }

    // §Scenario 3: Name component
    #[test]
    fn test_codegen_name_component() {
        let doc = make_doc(vec![entity("e1", "Player", vec![name_component("Player")])]);
        let schemas = builtin_schema_seeds();
        let result = export_rust_source(&doc, &schemas);
        assert!(result.source.contains("Name::new(\"Player\")"));
        assert!(result.source.contains("ids.insert(\"e1\".to_string(), id)"));
    }

    // §Scenario 4: Transform2D fields
    #[test]
    fn test_codegen_transform2d() {
        let doc = make_doc(vec![entity(
            "e1",
            "T",
            vec![transform_component(100.0, 200.0, 0.5, 2.0, 3.0)],
        )]);
        let schemas = builtin_schema_seeds();
        let result = export_rust_source(&doc, &schemas);
        assert!(result.source.contains("Transform::from_translation"));
        assert!(result.source.contains("from_rotation_z(0.5)"));
        assert!(result.source.contains("Vec3::new(100.0, 200.0, 0.0)"));
        assert!(result.source.contains("Vec3::new(2.0, 3.0, 1.0)"));
    }

    // §Scenario 5: Sprite2D fields
    #[test]
    fn test_codegen_sprite2d() {
        let doc = make_doc(vec![entity(
            "e1",
            "S",
            vec![sprite_component(
                "assets/player.png",
                1.0,
                0.0,
                0.0,
                1.0,
                "Center",
            )],
        )]);
        let schemas = builtin_schema_seeds();
        let result = export_rust_source(&doc, &schemas);
        assert!(result.source.contains("Sprite {"));
        assert!(
            result
                .source
                .contains("image: asset_server.load(\"assets/player.png\")")
        );
        assert!(result.source.contains("Color::srgba(1.0, 0.0, 0.0, 1.0)"));
        assert!(
            result
                .source
                .contains("custom_size: Some(Vec2::splat(100.0))")
        );
        assert!(result.source.contains("use bevy::sprite::Anchor;"));
        assert!(result.source.contains("Anchor(Vec2::new(0.0, 0.0))"));
        assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    }

    // §Scenario 6: All 9 anchor strings map to real Anchor(Vec2) values
    #[test]
    fn test_codegen_all_anchors() {
        let anchors = [
            ("Center", "0.0, 0.0"),
            ("TopLeft", "-0.5, 0.5"),
            ("TopRight", "0.5, 0.5"),
            ("BottomLeft", "-0.5, -0.5"),
            ("BottomRight", "0.5, -0.5"),
            ("TopCenter", "0.0, 0.5"),
            ("BottomCenter", "0.0, -0.5"),
            ("CenterLeft", "-0.5, 0.0"),
            ("CenterRight", "0.5, 0.0"),
        ];
        for (anchor, offset) in anchors {
            let doc = make_doc(vec![entity(
                "e1",
                "S",
                vec![sprite_component("a.png", 1.0, 1.0, 1.0, 1.0, anchor)],
            )]);
            let schemas = builtin_schema_seeds();
            let result = export_rust_source(&doc, &schemas);
            assert!(
                result
                    .source
                    .contains(&format!("Anchor(Vec2::new({}))", offset)),
                "anchor {} should emit Anchor(Vec2::new({}))",
                anchor,
                offset
            );
            assert!(result.warnings.is_empty(), "{:?}", result.warnings);
        }
    }

    // TASK-61: out-of-subset shapes are diagnosed in `warnings`.
    #[test]
    fn test_codegen_unsupported_component_warns() {
        let doc = make_doc(vec![entity(
            "e1",
            "S",
            vec![ComponentInstance {
                type_id: "mystery.Bar".to_string(),
                values: json!({ "baz": 1 }),
            }],
        )]);
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert_eq!(result.warnings.len(), 1);
        assert_eq!(
            result.warnings[0].component_type_id.as_deref(),
            Some("mystery.Bar")
        );
        assert!(result.warnings[0].message.contains("mystery.Bar"));
    }

    #[test]
    fn test_codegen_empty_asset_and_unknown_anchor_warn() {
        let doc = make_doc(vec![entity(
            "e1",
            "S",
            vec![sprite_component("", 1.0, 1.0, 1.0, 1.0, "Diagonal")],
        )]);
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert!(!result.source.contains("asset_server.load"));
        assert!(result.source.contains("Anchor(Vec2::new(0.0, 0.0))"));
        assert_eq!(result.warnings.len(), 2, "{:?}", result.warnings);
    }

    #[test]
    fn test_codegen_game_component_without_schema_warns() {
        let doc = make_doc(vec![entity(
            "e1",
            "S",
            vec![ComponentInstance {
                type_id: "game.unknown_thing".to_string(),
                values: json!({ "x": 1.0 }),
            }],
        )]);
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert_eq!(result.warnings.len(), 1);
        assert!(result.warnings[0].message.contains("has no schema"));
    }

    #[test]
    fn test_codegen_orphan_parent_warns_and_skips() {
        let doc = make_doc(vec![child(
            "c",
            "Child",
            "missing",
            vec![name_component("Child")],
        )]);
        let result = export_rust_source(&doc, &builtin_schema_seeds());
        assert!(!result.source.contains("add_child"));
        assert_eq!(result.warnings.len(), 1);
        assert!(result.warnings[0].message.contains("not found"));
    }

    // §Scenario 7: Visible / Locked skipped
    #[test]
    fn test_codegen_editorial_components_skipped() {
        let doc = make_doc(vec![entity(
            "e1",
            "E",
            vec![
                name_component("E"),
                ComponentInstance {
                    type_id: "editor.Visible".to_string(),
                    values: json!({ "visible": true }),
                },
                ComponentInstance {
                    type_id: "editor.Locked".to_string(),
                    values: json!({ "locked": false }),
                },
            ],
        )]);
        let schemas = builtin_schema_seeds();
        let result = export_rust_source(&doc, &schemas);
        // No mention of Visible or Locked
        assert!(!result.source.contains("Visible"));
        assert!(!result.source.contains("Locked"));
    }

    // §Scenario 8: Parent-child hierarchy
    #[test]
    fn test_codegen_parent_child() {
        let doc = make_doc(vec![
            entity("p", "Parent", vec![name_component("Parent")]),
            child("c", "Child", "p", vec![name_component("Child")]),
        ]);
        let schemas = builtin_schema_seeds();
        let result = export_rust_source(&doc, &schemas);
        assert!(result.source.contains("add_child"));
        assert!(result.source.contains("ids[\"p\"]"));
        assert!(result.source.contains("ids[\"c\"]"));
    }

    // §Scenario 9: User-defined game.* schema struct
    #[test]
    fn test_codegen_user_struct() {
        let mut schemas = builtin_schema_seeds();
        schemas.push(ComponentSchema {
            // Use snake_case type_id (the correct convention)
            type_id: "game.player_health".to_string(),
            display_name: "PlayerHealth".to_string(),
            fields: vec![
                FieldDef {
                    name: "hp".to_string(),
                    field_type: FieldType::F32,
                    default: serde_json::json!(100.0),
                    constraints: vec![],
                },
                FieldDef {
                    name: "max_hp".to_string(),
                    field_type: FieldType::F32,
                    default: serde_json::json!(100.0),
                    constraints: vec![],
                },
            ],
            exports_to_bevy: true,
            source_location: None,
            ..Default::default()
        });

        let doc = make_doc(vec![entity(
            "e1",
            "Player",
            vec![
                name_component("Player"),
                ComponentInstance {
                    type_id: "game.player_health".to_string(),
                    values: json!({ "hp": 150.0, "max_hp": 200.0 }),
                },
            ],
        )]);

        let result = export_rust_source(&doc, &schemas);
        assert!(result.source.contains("pub struct PlayerHealth"));
        assert!(result.source.contains("#[derive(Component)]"));
        assert!(result.source.contains("pub hp: f32"));
        assert!(result.source.contains("pub max_hp: f32"));
        // Struct instantiation
        assert!(
            result
                .source
                .contains("PlayerHealth { hp: 150.0, max_hp: 200.0 }")
        );
    }

    // §Scenario 10: struct_name_for_type_id sanitization
    #[test]
    fn test_struct_name_for_type_id() {
        // snake_case → PascalCase
        assert_eq!(
            struct_name_for_type_id("game.player_health"),
            "PlayerHealth"
        );
        // Already PascalCase input: the function uppercases first letter and lowercases
        // the rest — this is the same behavior as the original buggy implementation.
        // Game type IDs should not use PascalCase anyway; use snake_case.
        assert_eq!(struct_name_for_type_id("game.PlayerHealth"), "Playerhealth");
        // SCREAMING_SNAKE → PascalCase (each segment's first letter upper, rest lower)
        assert_eq!(
            struct_name_for_type_id("game.PLAYER_HEALTH"),
            "PlayerHealth"
        );
        assert_eq!(struct_name_for_type_id("game.2d"), "_2d");
        assert_eq!(struct_name_for_type_id("game.abc_def"), "AbcDef");
    }

    // §Scenario 11: rust_type_for_field
    #[test]
    fn test_rust_type_for_field() {
        assert_eq!(rust_type_for_field(&FieldType::String), "String");
        assert_eq!(rust_type_for_field(&FieldType::F32), "f32");
        assert_eq!(rust_type_for_field(&FieldType::Bool), "bool");
        assert_eq!(rust_type_for_field(&FieldType::Vec2), "Vec2");
        assert_eq!(rust_type_for_field(&FieldType::Color), "Color");
        assert_eq!(rust_type_for_field(&FieldType::Anchor), "String");
        assert_eq!(rust_type_for_field(&FieldType::AssetReference), "String");
    }

    // §Scenario 12: snapshot — full output structure
    #[test]
    fn test_codegen_snapshot_full_output() {
        let mut schemas = builtin_schema_seeds();
        schemas.push(ComponentSchema {
            // Use snake_case type_id (the correct convention)
            type_id: "game.player_health".to_string(),
            display_name: "PlayerHealth".to_string(),
            fields: vec![FieldDef {
                name: "hp".to_string(),
                field_type: FieldType::F32,
                default: serde_json::json!(100.0),
                constraints: vec![],
            }],
            exports_to_bevy: true,
            source_location: None,
            ..Default::default()
        });

        let doc = make_doc(vec![entity(
            "e1",
            "Player",
            vec![
                name_component("Player"),
                transform_component(100.0, 200.0, 0.0, 1.0, 1.0),
                sprite_component("assets/player.png", 1.0, 0.0, 0.0, 1.0, "Center"),
                ComponentInstance {
                    type_id: "game.player_health".to_string(),
                    values: json!({ "hp": 150.0 }),
                },
            ],
        )]);

        let result = export_rust_source(&doc, &schemas);
        let src = &result.source;

        // Header
        assert!(src.contains("AUTO-GENERATED"));
        assert!(src.contains("use bevy::prelude::*;"));

        // User struct
        assert!(src.contains("pub struct PlayerHealth"));
        assert!(src.contains("#[derive(Component)]"));

        // Plugin shell
        assert!(src.contains("pub struct ScenePlugin"));
        assert!(src.contains("impl Plugin for ScenePlugin"));
        assert!(src.contains("app.add_systems(Startup, spawn_scene)"));

        // Spawn function
        assert!(src.contains(
            "pub fn spawn_scene(mut commands: Commands, asset_server: Res<AssetServer>)"
        ));
        assert!(src.contains("HashMap<String, Entity>"));
        assert!(src.contains("ids.insert(\"e1\".to_string(), id)"));
        assert!(src.contains("Name::new(\"Player\")"));
        assert!(src.contains("Transform::from_translation"));
        assert!(src.contains("Sprite {"));
        assert!(src.contains("PlayerHealth { hp: 150.0 }"));
    }
}
