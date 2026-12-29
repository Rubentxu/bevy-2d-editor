//! Component Schema Registry — canonical value types.
//!
//! H2.2 (single-session composition root): this module is the canonical
//! location for the editor's component schema value types. Both
//! `editor-bevy` (legacy) and `editor-application` (current) consume the
//! types defined here. The registry implementation lives in
//! `editor_application::registry::user_schemas` and is accessed through
//! the `UserSchemaRegistryPort` trait in `editor_model::ports`.
//!
//! The shape of every type in this module is the production-proven shape
//! that was previously defined in the editor-bevy schema module. The legacy
//! model-local types (Option-based `SourceLocation`, tag-based `FieldType`,
//! `Range`/`Step`/`Pattern`/`Required` constraints, `location`/`description`
//! fields on `FieldDef` and `ComponentSchema`) have been removed in H2.2;
//! the canonical set is narrower and matches the JSON shapes already
//! shipped to v0.72.0+ clients.

use serde::{Deserialize, Deserializer, Serialize, Serializer, ser::SerializeMap};
use thiserror::Error;

// ─────────────────────────────────────────────────────────────────────────────
// Apply-back policy (ADR-0042, ADR-0050)
// ─────────────────────────────────────────────────────────────────────────────

/// Policy governing whether and how a component's runtime values may be
/// applied back to the authoring state (ADR-0050, ADR-0042).
///
/// Serialized as part of `ComponentSchema`. Defaults to `Never` for all
/// existing schemas (per D4 — conservative default).
///
/// Canonical definition (TASK-276): this is the single source for
/// `ApplyBackPolicy`; `editor-application` re-exports it instead of
/// mirroring it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApplyBackPolicy {
    /// Never apply runtime values back to authoring state.
    #[default]
    Never,
    /// Apply back only when explicitly requested by the user.
    ExplicitOnly,
    /// Apply back is suggested; user may tune the value.
    Tunable,
}

/// Scope of an apply-back operation (ADR-0050).
///
/// v1 only supports `ThisInstance` — apply-back targets the same scene
/// instance that produced the delta.
///
/// Canonical definition (TASK-276): single source next to
/// [`ApplyBackPolicy`]; `editor-application` re-exports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApplyBackScope {
    /// Apply back only to the same scene instance that produced the delta.
    ThisInstance,
}

// ─────────────────────────────────────────────────────────────────────────────
// Identity (ADR-0031)
// ─────────────────────────────────────────────────────────────────────────────

/// Opaque component type identifier used by the Component Schema Registry.
/// Transparent so it serializes as a plain string, e.g. `editor.Transform2D`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ComponentTypeId(
    /// Inner string id (e.g. `editor.Transform2D`).
    pub String,
);

impl ComponentTypeId {
    /// Construct a new `ComponentTypeId` from any string-convertible value.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Borrow the inner string.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Consume the wrapper and return the inner string.
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl Default for ComponentTypeId {
    fn default() -> Self {
        Self(String::new())
    }
}

impl std::fmt::Display for ComponentTypeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::ops::Deref for ComponentTypeId {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl std::borrow::Borrow<str> for ComponentTypeId {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for ComponentTypeId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl From<&str> for ComponentTypeId {
    fn from(s: &str) -> Self {
        ComponentTypeId(s.to_string())
    }
}

impl From<String> for ComponentTypeId {
    fn from(s: String) -> Self {
        ComponentTypeId(s)
    }
}

impl From<&String> for ComponentTypeId {
    fn from(s: &String) -> Self {
        ComponentTypeId(s.clone())
    }
}

impl PartialEq<str> for ComponentTypeId {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for ComponentTypeId {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl PartialEq<String> for ComponentTypeId {
    fn eq(&self, other: &String) -> bool {
        &self.0 == other
    }
}

impl PartialEq<&String> for ComponentTypeId {
    fn eq(&self, other: &&String) -> bool {
        &self.0 == *other
    }
}

impl PartialEq<&ComponentTypeId> for ComponentTypeId {
    fn eq(&self, other: &&ComponentTypeId) -> bool {
        self == *other
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Source location
// ─────────────────────────────────────────────────────────────────────────────

/// Source location in a Rust source file.
/// Used for "jump to definition" navigation from component schema to source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceLocation {
    /// Project-relative path to the source file.
    pub file_id: String,
    /// 1-based line number.
    pub line: u32,
    /// 1-based column number; defaults to 1 when missing in JSON.
    #[serde(default = "default_source_location_column")]
    pub column: u32,
}

fn default_source_location_column() -> u32 {
    1
}

// ─────────────────────────────────────────────────────────────────────────────
// Field definitions
// ─────────────────────────────────────────────────────────────────────────────

/// Field type enumeration for schema field definitions.
///
/// Hito 4 Order 7 (`scene-component-authoring`): added `ComponentRef` and
/// `Enum` variants. `ComponentRef` serializes as a plain string (the
/// type_id) for backward compat with v0.72.0 and earlier clients.
///
/// Deserialization is hand-written (TASK-784): the derived untagged form
/// buffered every plain string and matched `ComponentRef` first, so a
/// schema reloaded from JSON turned e.g. `"F32"` into
/// `ComponentRef("F32")` — numeric fields then validated as strings,
/// breaking parity between the Rust-exposed type and
/// `component.set_field` after a reload. The manual form maps the seven
/// known names to their variants, a dotted type-id string to
/// `ComponentRef`, and `{"variants": [...]}` (plus the legacy
/// `{"Enum": {"variants": [...]}}` envelope) to `Enum`; anything else is
/// rejected instead of being silently reinterpreted.
///
/// Serialization is manual for the same reason (TASK-784): derived
/// untagged unit variants serialize as `null`, so a registered
/// schema persisted `"field_type": null` and only the in-memory
/// Rust seeds carried the real types. The manual form emits the
/// same shapes the manual `Deserialize` accepts — variant names as
/// strings, `ComponentRef` as its type-id string, `Enum` as
/// `{"variants": [...]}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldType {
    /// UTF-8 string value.
    String,
    /// 32-bit floating-point.
    F32,
    /// Boolean value.
    Bool,
    /// 2D vector of f32.
    Vec2,
    /// RGBA color.
    Color,
    /// Bevy sprite anchor (serialized as `String`).
    Anchor,
    /// Reference to a project asset (logical path).
    AssetReference,
    /// Reference to another component schema by type_id.
    /// Serializes as a plain string (the type_id).
    ComponentRef(ComponentTypeId),
    /// Bounded string-enum; only values in `variants` are accepted.
    Enum {
        /// Allowed variant names.
        variants: Vec<String>,
    },
}

/// True when `s` has the shape of a component type id
/// (`<namespace>.<Name>`, every segment non-empty, no whitespace) —
/// the only plain strings a `ComponentRef` may target. Single-word
/// strings such as `"Quaternion"` are unknown field types, not refs.
fn is_component_ref_target(s: &str) -> bool {
    !s.chars().any(char::is_whitespace)
        && s.split('.').count() >= 2
        && s.split('.').all(|segment| !segment.is_empty())
}

fn field_type_parse_error<E: serde::de::Error>(value: &serde_json::Value) -> E {
    E::custom(format!(
        "unknown field type {value}: expected \"String\", \"F32\", \"Bool\", \
         \"Vec2\", \"Color\", \"Anchor\" or \"AssetReference\", a component \
         type id such as \"game.Enemy\", or {{\"variants\": [\"...\"]}}"
    ))
}

fn enum_variants_from<E: serde::de::Error>(
    value: &serde_json::Value,
    variants: &serde_json::Value,
) -> Result<FieldType, E> {
    let Some(items) = variants.as_array() else {
        return Err(field_type_parse_error::<E>(value));
    };
    let mut names = Vec::with_capacity(items.len());
    for item in items {
        match item.as_str() {
            Some(name) => names.push(name.to_string()),
            None => return Err(field_type_parse_error::<E>(value)),
        }
    }
    Ok(FieldType::Enum { variants: names })
}

impl Serialize for FieldType {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            FieldType::String => serializer.serialize_str("String"),
            FieldType::F32 => serializer.serialize_str("F32"),
            FieldType::Bool => serializer.serialize_str("Bool"),
            FieldType::Vec2 => serializer.serialize_str("Vec2"),
            FieldType::Color => serializer.serialize_str("Color"),
            FieldType::Anchor => serializer.serialize_str("Anchor"),
            FieldType::AssetReference => serializer.serialize_str("AssetReference"),
            FieldType::ComponentRef(target) => serializer.serialize_str(target.as_str()),
            FieldType::Enum { variants } => {
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("variants", variants)?;
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for FieldType {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        match &value {
            serde_json::Value::String(text) => match text.as_str() {
                "String" => Ok(FieldType::String),
                "F32" => Ok(FieldType::F32),
                "Bool" => Ok(FieldType::Bool),
                "Vec2" => Ok(FieldType::Vec2),
                "Color" => Ok(FieldType::Color),
                "Anchor" => Ok(FieldType::Anchor),
                "AssetReference" => Ok(FieldType::AssetReference),
                other if is_component_ref_target(other) => {
                    Ok(FieldType::ComponentRef(ComponentTypeId::new(other)))
                }
                _ => Err(field_type_parse_error::<D::Error>(&value)),
            },
            serde_json::Value::Object(map) if map.len() == 1 => {
                if let Some(variants) = map.get("variants") {
                    enum_variants_from::<D::Error>(&value, variants)
                } else if let Some(inner) = map.get("Enum") {
                    match inner.get("variants") {
                        Some(variants) => enum_variants_from::<D::Error>(&value, variants),
                        None => Err(field_type_parse_error::<D::Error>(&value)),
                    }
                } else {
                    Err(field_type_parse_error::<D::Error>(&value))
                }
            }
            _ => Err(field_type_parse_error::<D::Error>(&value)),
        }
    }
}

/// Constraint on a field value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Constraint {
    /// Inclusive lower bound for numeric fields.
    Min(f32),
    /// Inclusive upper bound for numeric fields.
    Max(f32),
    /// String must be non-empty.
    NonEmpty,
}

/// A single field definition within a component schema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldDef {
    /// Name of the field (Rust identifier in the generated code).
    pub name: String,
    /// Type discriminator for the field.
    pub field_type: FieldType,
    /// Default value when not specified; null by default.
    #[serde(default = "default_json_value")]
    pub default: serde_json::Value,
    /// Active constraints on this field's value.
    #[serde(default)]
    pub constraints: Vec<Constraint>,
    /// Unknown keys from older/newer schema revisions (TASK-784),
    /// preserved verbatim on a load → save roundtrip instead of being
    /// silently dropped.
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

fn default_json_value() -> serde_json::Value {
    serde_json::Value::Null
}

// ─────────────────────────────────────────────────────────────────────────────
// Schema discriminator
// ─────────────────────────────────────────────────────────────────────────────

/// Discriminator for component schema purpose.
///
/// Hito 4 Order 7 (`scene-component-authoring`): `SceneComponent` indicates
/// the schema wraps a `SceneAssetDocument` and is authored via Bevy 0.19's
/// `#[derive(SceneComponent)]` semantics. `Simple` is the legacy default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SchemaKind {
    /// Regular component with typed fields.
    #[default]
    Simple,
    /// Bound to a `SceneAssetDocument`; instancing spawns the bound scene
    /// (when `auto_spawn: true`, which is the default).
    SceneComponent,
}

// ─────────────────────────────────────────────────────────────────────────────
// ComponentSchema
// ─────────────────────────────────────────────────────────────────────────────

/// A component schema defining the structure of a component type.
///
/// Hito 4 Order 7: added 3 fields, all `#[serde(default)]` for backward
/// compatibility with v0.72.0 and earlier clients (they default to
/// `kind = Simple`, `bound_scene_asset_ref = None`, `auto_spawn = false`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComponentSchema {
    /// Type identifier (e.g. `editor.Transform2D` or `game.PlayerHealth`).
    pub type_id: ComponentTypeId,
    /// Human-readable label shown in the inspector.
    pub display_name: String,
    /// Field definitions in declaration order.
    pub fields: Vec<FieldDef>,
    /// Whether this component exports to Bevy runtime.
    /// Editorial-only components (Visible, Locked) set this to false.
    pub exports_to_bevy: bool,
    /// Optional source location for "jump to definition" navigation.
    /// Points to the Rust struct definition in the editor's source files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_location: Option<SourceLocation>,
    /// Hito 4 Order 7: schema discriminator.
    #[serde(default)]
    pub kind: SchemaKind,
    /// Hito 4 Order 7: when `kind == SceneComponent`, references the bound
    /// `SceneAssetDocument` id. Otherwise `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound_scene_asset_ref: Option<String>,
    /// Hito 4 Order 7: when `kind == SceneComponent`, controls whether
    /// instancing auto-spawns the bound scene (Bevy parity) or requires
    /// explicit opt-in. Defaults to `true` for SceneComponent schemas.
    #[serde(default = "default_auto_spawn")]
    pub auto_spawn: bool,
    /// Apply-back policy for fields of this component (ADR-0042, ADR-0050).
    ///
    /// Defaults to `Never` — runtime values are never applied back to the
    /// authoring state unless the schema explicitly opts in.
    #[serde(default)]
    pub apply_back: ApplyBackPolicy,
    /// Unknown keys from older/newer schema revisions (TASK-784, e.g.
    /// the `version` key shipped schema files carry), preserved
    /// verbatim on a load → save roundtrip instead of being silently
    /// dropped. Known keys above always win on (de)serialization.
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

fn default_auto_spawn() -> bool {
    // Default `true` so new SceneComponent schemas match Bevy 0.19
    // `#[derive(SceneComponent)]` behavior out of the box.
    true
}

impl Default for ComponentSchema {
    fn default() -> Self {
        Self {
            type_id: ComponentTypeId::new(""),
            display_name: String::new(),
            fields: Vec::new(),
            exports_to_bevy: true,
            source_location: None,
            kind: SchemaKind::default(), // Simple
            bound_scene_asset_ref: None,
            auto_spawn: default_auto_spawn(), // true
            apply_back: ApplyBackPolicy::Never,
            extra: serde_json::Map::new(),
        }
    }
}

impl ComponentSchema {
    /// True if this schema is bound to a scene asset.
    pub fn is_scene_component(&self) -> bool {
        matches!(self.kind, SchemaKind::SceneComponent)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Errors
// ─────────────────────────────────────────────────────────────────────────────

/// Errors returned by schema registry mutations.
#[derive(Debug, Error)]
pub enum SchemaError {
    /// Attempted to register a new schema with a built-in `editor.*` type id.
    #[error("Cannot register built-in schema: {0}")]
    CannotRegisterBuiltin(ComponentTypeId),

    /// Attempted to unregister a built-in `editor.*` type id.
    #[error("Cannot unregister built-in schema: {0}")]
    CannotUnregisterBuiltin(String),

    /// Attempted to delete a built-in `editor.*` type id.
    #[error("Cannot delete built-in schema: {0}")]
    CannotDeleteBuiltin(String),

    /// Schema lookup failed.
    #[error("Schema not found: {0}")]
    NotFound(String),

    /// Hito 4 Order 7: SceneComponent schema must reference a bound scene asset.
    #[error("SceneComponent schema {0} is missing bound_scene_asset_ref")]
    MissingBoundSceneAsset(ComponentTypeId),

    /// TASK-784: the schema is internally incompatible — duplicate
    /// field names, an `Enum` without variants, `Min > Max`, or a
    /// non-null default that does not match its declared field type
    /// (see [`validate_component_schema`]). Registration and reload
    /// reject it on every route instead of exposing a type that
    /// `component.set_field` would judge differently.
    #[error("Invalid component schema: {0}")]
    InvalidSchema(String),
}

// ─────────────────────────────────────────────────────────────────────────────
// Built-in predicate
// ─────────────────────────────────────────────────────────────────────────────

/// Returns true if the type_id is a built-in (starts with `editor.`).
/// Built-ins are immutable: cannot be registered, unregistered, or deleted.
///
/// H2.2: this is a pure function over the type_id. The port-trait impl
/// delegates to it for the `is_builtin` method.
pub fn is_builtin_type(type_id: &str) -> bool {
    type_id.starts_with("editor.")
}

// ─────────────────────────────────────────────────────────────────────────────
// Field-value type policy (TASK-572)
// ─────────────────────────────────────────────────────────────────────────────

/// Describe a JSON value for a rejection message (`string "abc"`, ...).
fn describe_value(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => "null".to_string(),
        serde_json::Value::Bool(b) => format!("boolean {b}"),
        serde_json::Value::Number(n) => format!("number {n}"),
        serde_json::Value::String(s) => format!("string {s:?}"),
        serde_json::Value::Array(_) => "array".to_string(),
        serde_json::Value::Object(_) => "object".to_string(),
    }
}

/// One rejection cause, shared verbatim by every surface that
/// consumes [`validate_field_value`].
fn invalid_field_value(
    schema: &ComponentSchema,
    field_path: &str,
    expected: &str,
    value: &serde_json::Value,
) -> String {
    format!(
        "Invalid value for field '{field_path}' ({}): expected {expected}, got {}",
        schema.type_id,
        describe_value(value)
    )
}

/// `Some(cause)` when `value` is not a number satisfying the
/// field's declared `Min`/`Max` constraints (inclusive).
fn number_problem(
    schema: &ComponentSchema,
    field: &FieldDef,
    field_path: &str,
    value: &serde_json::Value,
) -> Option<String> {
    let Some(number) = value.as_f64() else {
        return Some(invalid_field_value(schema, field_path, "a number", value));
    };
    for constraint in &field.constraints {
        match constraint {
            Constraint::Min(min) if number < f64::from(*min) => {
                return Some(invalid_field_value(
                    schema,
                    field_path,
                    &format!("a number >= {min}"),
                    value,
                ));
            }
            Constraint::Max(max) if number > f64::from(*max) => {
                return Some(invalid_field_value(
                    schema,
                    field_path,
                    &format!("a number <= {max}"),
                    value,
                ));
            }
            _ => {}
        }
    }
    None
}

/// `Some(cause)` when `value` is not an object whose declared
/// channels (`x`/`y`, `r`/`g`/`b`/`a`), when present, are numbers
/// satisfying the field's constraints.
fn object_channels_problem(
    schema: &ComponentSchema,
    field: &FieldDef,
    field_path: &str,
    value: &serde_json::Value,
    channels: &[&str],
) -> Option<String> {
    let Some(obj) = value.as_object() else {
        return Some(invalid_field_value(
            schema,
            field_path,
            &format!("an object with numeric {} channels", channels.join("/")),
            value,
        ));
    };
    for channel in channels {
        if let Some(channel_value) = obj.get(*channel) {
            if let Some(cause) = number_problem(schema, field, field_path, channel_value) {
                return Some(cause);
            }
        }
    }
    None
}

/// TASK-572: validate one field write against the schema-declared
/// type of its field — the single policy every `SetComponentField`
/// surface consumes (native authoring service behind CLI/MCP/SDK,
/// GUI command processor). The GUI's inline draft validation
/// (TASK-540) rejects the same non-numeric drafts at commit time;
/// this is its domain-side counterpart so the agentic path cannot
/// persist a shape the GUI would never commit.
///
/// Rules, all driven by the declared schema — nothing is invented:
/// - `F32` (whole field, or a `Vec2`/`Color` channel leaf such as
///   `translation.x`) must be a JSON number; declared `Min`/`Max`
///   constraints are inclusive bounds.
/// - `Bool` must be a JSON boolean.
/// - `String`/`AssetReference`/`Anchor`/`ComponentRef` must be a
///   JSON string; a declared `NonEmpty` constraint rejects blanks.
/// - `Enum` must be a string within the declared `variants`.
/// - `Vec2`/`Color` as a whole must be an object whose channels,
///   when present, are numbers (missing channels stay the caller's
///   document-shape concern, exactly as before this policy).
/// - A field the schema does not declare (e.g. the Sprite2D
///   material-preset keys) is not policed here: no rule is invented
///   for it and existing edits keep working.
///
/// Deliberately NOT enforced: ranges the schema does not declare
/// (the GUI clamps color channels to [0, 1] and rejects
/// non-positive `scale` axes inline — TASK-540; neither is a schema
/// rule, so this policy does not reject or clamp either).
///
/// Existence of the field in the document is the caller's check;
/// this policy only judges the value's type. Returns the rejection
/// cause verbatim for the caller to map onto its error vocabulary
/// (`invalid_input` natively, `InvalidArgument` in the processor).
pub fn validate_field_value(
    schema: &ComponentSchema,
    field_path: &str,
    value: &serde_json::Value,
) -> Result<(), String> {
    let mut parts = field_path.split('.');
    let head = parts.next().unwrap_or("");
    let Some(field) = schema.fields.iter().find(|f| f.name == head) else {
        return Ok(());
    };
    let is_leaf = parts.next().is_some();
    if is_leaf {
        // Below a Vec2/Color head the leaf is one numeric channel;
        // below any other head there is no schema knowledge.
        return match field.field_type {
            FieldType::Vec2 | FieldType::Color => {
                number_problem(schema, field, field_path, value).map_or(Ok(()), Err)
            }
            _ => Ok(()),
        };
    }
    let problem = match &field.field_type {
        FieldType::F32 => number_problem(schema, field, field_path, value),
        FieldType::Bool => {
            if value.is_boolean() {
                None
            } else {
                Some(invalid_field_value(schema, field_path, "a boolean", value))
            }
        }
        FieldType::String
        | FieldType::AssetReference
        | FieldType::Anchor
        | FieldType::ComponentRef(_) => match value.as_str() {
            None => Some(invalid_field_value(schema, field_path, "a string", value)),
            Some(text)
                if field
                    .constraints
                    .iter()
                    .any(|c| matches!(c, Constraint::NonEmpty))
                    && text.trim().is_empty() =>
            {
                Some(invalid_field_value(
                    schema,
                    field_path,
                    "a non-empty string",
                    value,
                ))
            }
            Some(_) => None,
        },
        FieldType::Enum { variants } => {
            let expected = format!("one of {variants:?}");
            match value.as_str() {
                Some(text) if variants.iter().any(|v| v == text) => None,
                _ => Some(invalid_field_value(schema, field_path, &expected, value)),
            }
        }
        FieldType::Vec2 => object_channels_problem(schema, field, field_path, value, &["x", "y"]),
        FieldType::Color => {
            object_channels_problem(schema, field, field_path, value, &["r", "g", "b", "a"])
        }
    };
    problem.map_or(Ok(()), Err)
}

/// TASK-784: judge a whole schema for internal compatibility before
/// it is exposed by the registry (`list_schemas` /
/// `component.schemas`) or used to judge field writes
/// (`component.set_field`). Registration and reload share this gate,
/// so an incompatible revision is rejected on both routes with the
/// same cause instead of registering a type whose declared fields
/// disagree with their own defaults.
///
/// Rejected: duplicate field names; an `Enum` with no variants (no
/// value could ever validate); `Min > Max` on one field; a non-null
/// `default` that fails [`validate_field_value`] for its declared
/// field type. A `null` default stays allowed — it is the serde
/// "no default declared" value, not a typed value.
pub fn validate_component_schema(schema: &ComponentSchema) -> Result<(), String> {
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for field in &schema.fields {
        if !seen.insert(field.name.as_str()) {
            return Err(format!(
                "duplicate field name {:?} in schema {}",
                field.name, schema.type_id
            ));
        }
        if let FieldType::Enum { variants } = &field.field_type {
            if variants.is_empty() {
                return Err(format!(
                    "field {:?} in schema {} is an Enum with no variants",
                    field.name, schema.type_id
                ));
            }
        }
        let mut min: Option<f32> = None;
        let mut max: Option<f32> = None;
        for constraint in &field.constraints {
            match constraint {
                Constraint::Min(value) => min = Some(*value),
                Constraint::Max(value) => max = Some(*value),
                Constraint::NonEmpty => {}
            }
        }
        if let (Some(lo), Some(hi)) = (min, max) {
            if lo > hi {
                return Err(format!(
                    "field {:?} in schema {} declares Min {lo} greater than Max {hi}",
                    field.name, schema.type_id
                ));
            }
        }
        if !field.default.is_null() {
            validate_field_value(schema, &field.name, &field.default).map_err(|cause| {
                format!(
                    "invalid default for field {:?} in schema {}: {cause}",
                    field.name, schema.type_id
                )
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_type_id_roundtrip() {
        let id = ComponentTypeId::new("editor.Transform2D");
        assert_eq!(id.as_str(), "editor.Transform2D");
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "\"editor.Transform2D\"");
        let parsed: ComponentTypeId = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, id);
    }

    #[test]
    fn field_type_component_ref_serializes_as_string() {
        let ft = FieldType::ComponentRef(ComponentTypeId::new("game.Enemy"));
        let json = serde_json::to_string(&ft).unwrap();
        assert_eq!(json, "\"game.Enemy\"");
        let parsed: FieldType = serde_json::from_str("\"game.Player\"").unwrap();
        assert_eq!(parsed, FieldType::ComponentRef(ComponentTypeId::new("game.Player")));
    }

    #[test]
    fn field_type_enum_serializes_with_variants() {
        let ft = FieldType::Enum {
            variants: vec!["red".to_string(), "green".to_string(), "blue".to_string()],
        };
        let json = serde_json::to_string(&ft).unwrap();
        let parsed: FieldType = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, ft);
    }

    #[test]
    fn source_location_default_column() {
        let json = r#"{"file_id": "lib.rs", "line": 10}"#;
        let loc: SourceLocation = serde_json::from_str(json).unwrap();
        assert_eq!(loc.column, 1);
    }

    #[test]
    fn source_location_serde_roundtrip() {
        let loc = SourceLocation {
            file_id: "src/components/player.rs".to_string(),
            line: 42,
            column: 7,
        };
        let json = serde_json::to_string(&loc).unwrap();
        let roundtrip: SourceLocation = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtrip, loc);
    }

    #[test]
    fn schema_backward_compat_no_kind_field() {
        // v0.72.0 and earlier schemas serialized without `kind`. The
        // #[serde(default)] ensures deserialization still works.
        let json = r#"{
            "type_id": "game.Old",
            "display_name": "Old",
            "fields": [],
            "exports_to_bevy": true
        }"#;
        let schema: ComponentSchema = serde_json::from_str(json).unwrap();
        assert_eq!(schema.kind, SchemaKind::Simple);
        assert_eq!(schema.bound_scene_asset_ref, None);
        assert!(schema.auto_spawn);
    }

    #[test]
    fn schema_kind_default_is_simple() {
        let schema = ComponentSchema {
            extra: Default::default(),
            type_id: crate::schema::ComponentTypeId::new("game.Test"),
            display_name: "Test".to_string(),
            fields: vec![],
            exports_to_bevy: true,
            source_location: None,
            ..Default::default()
        };
        assert_eq!(schema.kind, SchemaKind::Simple);
        assert!(schema.auto_spawn, "auto_spawn defaults to true");
    }

    #[test]
    fn is_builtin_type_recognizes_editor_prefix() {
        assert!(is_builtin_type("editor.Transform2D"));
        assert!(is_builtin_type("editor.Name"));
        assert!(is_builtin_type("editor."));
    }

    #[test]
    fn is_builtin_type_rejects_other_prefixes() {
        assert!(!is_builtin_type("game.PlayerHealth"));
        assert!(!is_builtin_type("my.Foo"));
        assert!(!is_builtin_type(""));
    }
// ───── TASK-572: field-value type policy ─────

    fn policy_schema() -> ComponentSchema {
        ComponentSchema {
            extra: Default::default(),
            type_id: ComponentTypeId::new("game.Policy"),
            display_name: "Policy".to_string(),
            fields: vec![
                FieldDef {
                    extra: Default::default(),
                    name: "speed".to_string(),
                    field_type: FieldType::F32,
                    default: serde_json::json!(0.0),
                    constraints: vec![Constraint::Min(0.0), Constraint::Max(10.0)],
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
                    name: "translation".to_string(),
                    field_type: FieldType::Vec2,
                    default: serde_json::json!({"x": 0.0, "y": 0.0}),
                    constraints: vec![],
                },
                FieldDef {
                    extra: Default::default(),
                    name: "tint".to_string(),
                    field_type: FieldType::Color,
                    default: serde_json::json!({"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}),
                    constraints: vec![],
                },
                FieldDef {
                    extra: Default::default(),
                    name: "enabled".to_string(),
                    field_type: FieldType::Bool,
                    default: serde_json::json!(true),
                    constraints: vec![],
                },
                FieldDef {
                    extra: Default::default(),
                    name: "mode".to_string(),
                    field_type: FieldType::Enum {
                        variants: vec!["idle".to_string(), "run".to_string()],
                    },
                    default: serde_json::json!("idle"),
                    constraints: vec![],
                },
                FieldDef {
                    extra: Default::default(),
                    name: "label".to_string(),
                    field_type: FieldType::String,
                    default: serde_json::json!(""),
                    constraints: vec![Constraint::NonEmpty],
                },
                FieldDef {
                    extra: Default::default(),
                    name: "asset".to_string(),
                    field_type: FieldType::AssetReference,
                    default: serde_json::json!(""),
                    constraints: vec![],
                },
            ],
            exports_to_bevy: true,
            source_location: None,
            ..Default::default()
        }
    }

    #[test]
    fn field_value_policy_rejects_non_numeric_for_numeric_fields() {
        let schema = policy_schema();
        let err = validate_field_value(&schema, "rotation", &serde_json::json!("abc")).unwrap_err();
        assert_eq!(
            err,
            "Invalid value for field 'rotation' (game.Policy): expected a number, got string \"abc\""
        );
        // Vec2 channel leaf and whole-field shapes.
        assert!(validate_field_value(&schema, "translation.x", &serde_json::json!("abc")).is_err());
        assert!(validate_field_value(&schema, "translation", &serde_json::json!(5)).is_err());
        assert!(
            validate_field_value(
                &schema,
                "translation",
                &serde_json::json!({"x": "a", "y": 1})
            )
            .is_err()
        );
        assert!(validate_field_value(&schema, "tint.r", &serde_json::json!(true)).is_err());
        assert!(
            validate_field_value(&schema, "tint", &serde_json::json!({"r": 1, "g": null})).is_err()
        );
        // Null is not a number either (the GUI empty-draft trap).
        assert!(validate_field_value(&schema, "rotation", &serde_json::Value::Null).is_err());
    }

    #[test]
    fn field_value_policy_accepts_numbers_including_negatives() {
        let schema = policy_schema();
        assert!(validate_field_value(&schema, "rotation", &serde_json::json!(-3)).is_ok());
        assert!(validate_field_value(&schema, "rotation", &serde_json::json!(-3.5)).is_ok());
        assert!(validate_field_value(&schema, "translation.x", &serde_json::json!(-3)).is_ok());
        assert!(
            validate_field_value(
                &schema,
                "translation",
                &serde_json::json!({"x": -1.5, "y": 2})
            )
            .is_ok()
        );
        assert!(
            validate_field_value(
                &schema,
                "tint",
                &serde_json::json!({"r": 0.5, "g": 0.0, "b": 1.0, "a": 1.0})
            )
            .is_ok()
        );
    }

    #[test]
    fn field_value_policy_enforces_declared_min_max_inclusively() {
        let schema = policy_schema();
        assert!(validate_field_value(&schema, "speed", &serde_json::json!(0)).is_ok());
        assert!(validate_field_value(&schema, "speed", &serde_json::json!(10)).is_ok());
        let below = validate_field_value(&schema, "speed", &serde_json::json!(-1)).unwrap_err();
        assert!(below.contains("a number >= 0"), "{below}");
        let above = validate_field_value(&schema, "speed", &serde_json::json!(11)).unwrap_err();
        assert!(above.contains("a number <= 10"), "{above}");
    }

    #[test]
    fn field_value_policy_rejects_malformed_bool_and_enum_and_string() {
        let schema = policy_schema();
        let bool_err =
            validate_field_value(&schema, "enabled", &serde_json::json!("yes")).unwrap_err();
        assert!(bool_err.contains("expected a boolean"), "{bool_err}");
        assert!(validate_field_value(&schema, "enabled", &serde_json::json!(true)).is_ok());
        assert!(validate_field_value(&schema, "enabled", &serde_json::json!(1)).is_err());

        let enum_err =
            validate_field_value(&schema, "mode", &serde_json::json!("jump")).unwrap_err();
        assert!(enum_err.contains("idle"), "{enum_err}");
        assert!(validate_field_value(&schema, "mode", &serde_json::json!("run")).is_ok());
        assert!(validate_field_value(&schema, "mode", &serde_json::json!(3)).is_err());

        assert!(validate_field_value(&schema, "label", &serde_json::json!("")).is_err());
        assert!(validate_field_value(&schema, "label", &serde_json::json!("  ")).is_err());
        assert!(validate_field_value(&schema, "label", &serde_json::json!("hero")).is_ok());
        assert!(validate_field_value(&schema, "asset", &serde_json::json!(5)).is_err());
        assert!(validate_field_value(&schema, "asset", &serde_json::json!("hero.png")).is_ok());
    }

    #[test]
    fn field_value_policy_leaves_undeclared_fields_unpoliced() {
        let schema = policy_schema();
        // Sprite2D-style material keys are not schema fields; any
        // shape stays editable (no rule invented).
        assert!(
            validate_field_value(&schema, "material_preset", &serde_json::json!("Flash")).is_ok()
        );
        assert!(
            validate_field_value(&schema, "material_intensity", &serde_json::json!("high")).is_ok()
        );
        assert!(
            validate_field_value(&schema, "material_intensity.deep", &serde_json::json!(true))
                .is_ok()
        );
    }

    // ───── TASK-784: FieldType reload parity, unknown-key preservation, schema gate ─────

    #[test]
    fn field_type_known_names_roundtrip_preserve_variants() {
        // Regression: the derived untagged Deserialize matched
        // ComponentRef for every plain string, so a schema reloaded
        // from JSON exposed "F32" as ComponentRef("F32").
        let cases: Vec<(FieldType, &str)> = vec![
            (FieldType::String, "\"String\""),
            (FieldType::F32, "\"F32\""),
            (FieldType::Bool, "\"Bool\""),
            (FieldType::Vec2, "\"Vec2\""),
            (FieldType::Color, "\"Color\""),
            (FieldType::Anchor, "\"Anchor\""),
            (FieldType::AssetReference, "\"AssetReference\""),
        ];
        for (variant, json) in cases {
            assert_eq!(serde_json::to_string(&variant).unwrap(), json);
            let parsed: FieldType = serde_json::from_str(json).unwrap();
            assert_eq!(parsed, variant, "roundtrip of {json}");
        }
        let reference: FieldType = serde_json::from_str("\"game.Enemy\"").unwrap();
        assert_eq!(
            reference,
            FieldType::ComponentRef(ComponentTypeId::new("game.Enemy"))
        );
    }

    #[test]
    fn field_type_unknown_shapes_are_rejected() {
        for json in [
            "\"Quaternion\"",
            "\"Vec3\"",
            "\"\"",
            "\"GameEnemy\"",
            "\"game.\"",
            "42",
            "true",
            "null",
            "{\"foo\":1}",
            "{\"variants\":\"idle\"}",
            "{\"variants\":[1]}",
            "[]",
        ] {
            let parsed: Result<FieldType, _> = serde_json::from_str(json);
            assert!(
                parsed.is_err(),
                "expected rejection for {json}, got {parsed:?}"
            );
        }
    }

    #[test]
    fn field_type_enum_accepts_both_envelopes() {
        let bare: FieldType = serde_json::from_str("{\"variants\":[\"idle\",\"run\"]}").unwrap();
        assert_eq!(
            bare,
            FieldType::Enum {
                variants: vec!["idle".to_string(), "run".to_string()]
            }
        );
        let legacy: FieldType =
            serde_json::from_str("{\"Enum\":{\"variants\":[\"idle\"]}}").unwrap();
        assert_eq!(
            legacy,
            FieldType::Enum {
                variants: vec!["idle".to_string()]
            }
        );
    }

    #[test]
    fn schema_unknown_keys_survive_roundtrip() {
        // AC3: an older revision carrying `version` (as shipped schema
        // files do) and future keys must not lose them on load → save.
        let json = r#"{
            "version": "0.1",
            "future_top": {"x": 1},
            "type_id": "game.Old",
            "display_name": "Old",
            "exports_to_bevy": true,
            "fields": [{
                "name": "speed",
                "field_type": "F32",
                "default": 3.0,
                "constraints": [],
                "unit": "px"
            }]
        }"#;
        let schema: ComponentSchema = serde_json::from_str(json).unwrap();
        assert_eq!(schema.fields[0].field_type, FieldType::F32);
        let out: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&schema).unwrap()).unwrap();
        assert_eq!(out["version"], serde_json::json!("0.1"));
        assert_eq!(out["future_top"], serde_json::json!({"x": 1}));
        assert_eq!(out["fields"][0]["unit"], serde_json::json!("px"));
        assert_eq!(out["fields"][0]["field_type"], serde_json::json!("F32"));
    }

    fn gate_schema(fields: Vec<FieldDef>) -> ComponentSchema {
        ComponentSchema {
            extra: Default::default(),
            type_id: ComponentTypeId::new("game.Gate"),
            display_name: "Gate".to_string(),
            fields,
            exports_to_bevy: true,
            source_location: None,
            ..Default::default()
        }
    }

    fn gate_field(
        name: &str,
        field_type: FieldType,
        default: serde_json::Value,
        constraints: Vec<Constraint>,
    ) -> FieldDef {
        FieldDef {
            extra: Default::default(),
            name: name.to_string(),
            field_type,
            default,
            constraints,
        }
    }

    #[test]
    fn validate_component_schema_rejects_incompatible_schemas() {
        // Duplicate field names.
        let dup = gate_schema(vec![
            gate_field("speed", FieldType::F32, serde_json::json!(0.0), vec![]),
            gate_field("speed", FieldType::Bool, serde_json::json!(true), vec![]),
        ]);
        let err = validate_component_schema(&dup).unwrap_err();
        assert!(err.contains("duplicate field name"), "{err}");

        // Empty Enum: no value could ever validate.
        let empty_enum = gate_schema(vec![gate_field(
            "mode",
            FieldType::Enum { variants: vec![] },
            serde_json::Value::Null,
            vec![],
        )]);
        let err = validate_component_schema(&empty_enum).unwrap_err();
        assert!(err.contains("no variants"), "{err}");

        // Default disagreeing with the declared type.
        let bad_default = gate_schema(vec![gate_field(
            "speed",
            FieldType::F32,
            serde_json::json!("fast"),
            vec![],
        )]);
        let err = validate_component_schema(&bad_default).unwrap_err();
        assert!(err.contains("invalid default"), "{err}");

        // Min > Max.
        let inverted = gate_schema(vec![gate_field(
            "speed",
            FieldType::F32,
            serde_json::json!(5.0),
            vec![Constraint::Min(10.0), Constraint::Max(0.0)],
        )]);
        let err = validate_component_schema(&inverted).unwrap_err();
        assert!(err.contains("Min 10 greater than Max 0"), "{err}");
    }

    #[test]
    fn validate_component_schema_accepts_valid_and_null_defaults() {
        let valid = gate_schema(vec![
            gate_field(
                "speed",
                FieldType::F32,
                serde_json::json!(3.0),
                vec![Constraint::Min(0.0)],
            ),
            gate_field("label", FieldType::String, serde_json::Value::Null, vec![]),
            gate_field(
                "mode",
                FieldType::Enum {
                    variants: vec!["idle".to_string()],
                },
                serde_json::json!("idle"),
                vec![],
            ),
        ]);
        assert!(validate_component_schema(&valid).is_ok());
    }
}
