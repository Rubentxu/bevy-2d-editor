//! Sprite material preset data (TASK-58, B20-03).
//!
//! A preset is authored as plain data inside the `editor.Sprite2D`
//! component `values` JSON, under four optional keys:
//!
//! - `material_preset`: `"None"` | `"Flash"` | `"Dissolve"` (string)
//! - `material_intensity`: number in [0, 1] (Flash strength, default 0.85)
//! - `material_threshold`: number in [0, 1] (Dissolve cutoff, default 0.5)
//! - `material_edge_width`: number in [0, 1] (Dissolve edge band, default 0.06)
//!
//! Absent keys mean the defaults, so old scenes keep loading unchanged.
//! [`ensure_sprite_material_fields`] materializes the keys when a Sprite2D
//! enters a document (load / AddComponent / CreateEntity) because
//! `SetComponentField` can only edit keys that already exist; the Inspector
//! preset section then edits them through the regular reversible commands.
//! The same description is what a later export (TASK-62) consumes.

use serde_json::{Map, Value};

/// Component type id that carries the material preset fields.
pub const SPRITE2D_TYPE_ID: &str = "editor.Sprite2D";

/// Values key holding the preset name.
pub const MATERIAL_PRESET_KEY: &str = "material_preset";
/// Values key holding the Flash intensity parameter.
pub const MATERIAL_INTENSITY_KEY: &str = "material_intensity";
/// Values key holding the Dissolve threshold parameter.
pub const MATERIAL_THRESHOLD_KEY: &str = "material_threshold";
/// Values key holding the Dissolve edge-width parameter.
pub const MATERIAL_EDGE_WIDTH_KEY: &str = "material_edge_width";

/// Default Flash intensity (mix toward white) in [0, 1].
pub const DEFAULT_FLASH_INTENSITY: f64 = 0.85;
/// Default Dissolve threshold in [0, 1]; fragments whose noise falls below
/// it are discarded.
pub const DEFAULT_DISSOLVE_THRESHOLD: f64 = 0.5;
/// Default Dissolve edge band width in [0, 1].
pub const DEFAULT_DISSOLVE_EDGE_WIDTH: f64 = 0.06;

/// Flash fragment shader resource (embedded asset path, TASK-58).
pub const FLASH_SHADER_RESOURCE: &str = "shaders/sprite_flash.wesl";
/// Dissolve fragment shader resource (embedded asset path, TASK-58).
pub const DISSOLVE_SHADER_RESOURCE: &str = "shaders/sprite_dissolve.wesl";
/// Dissolve noise cells across the sprite (`z` uniform lane, TASK-58).
pub const DISSOLVE_NOISE_SCALE: f32 = 8.0;

/// Destinations a sprite material can be compared across (TASK-775):
/// the editor scene preview and the exported Player.
pub const MATERIAL_DESTINATION_SCENE: &str = "scene";
/// See [`MATERIAL_DESTINATION_SCENE`].
pub const MATERIAL_DESTINATION_PLAYER: &str = "player";

/// The two supported sprite material presets plus the no-preset state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpriteMaterialPreset {
    /// No material: the sprite renders exactly as authored (TASK-57 path).
    #[default]
    None,
    /// Flash: mix the sprite color toward white by `intensity`.
    Flash,
    /// Dissolve: discard fragments by noise against `threshold`.
    Dissolve,
}

impl SpriteMaterialPreset {
    /// Stable string form stored in the scene JSON.
    pub fn as_str(&self) -> &'static str {
        match self {
            SpriteMaterialPreset::None => "None",
            SpriteMaterialPreset::Flash => "Flash",
            SpriteMaterialPreset::Dissolve => "Dissolve",
        }
    }

    /// Parse the stored string. `Err` carries the raw value for diagnostics.
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim() {
            "" | "None" => Ok(SpriteMaterialPreset::None),
            "Flash" => Ok(SpriteMaterialPreset::Flash),
            "Dissolve" => Ok(SpriteMaterialPreset::Dissolve),
            other => Err(other.to_string()),
        }
    }
}

/// Parsed material description for one Sprite2D, with defaults applied and
/// parameters clamped to [0, 1]. An unrecognized preset string falls back
/// to [`SpriteMaterialPreset::None`] here; [`SpriteMaterialSpec::from_values_owned`]
/// additionally captures the raw string so the preview can diagnose it
/// instead of staying silent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpriteMaterialSpec {
    /// Effective preset (None when absent or unsupported).
    pub preset: SpriteMaterialPreset,
    /// Flash intensity in [0, 1].
    pub intensity: f32,
    /// Dissolve cutoff in [0, 1].
    pub threshold: f32,
    /// Dissolve edge band in [0, 1].
    pub edge_width: f32,
}

impl Default for SpriteMaterialSpec {
    fn default() -> Self {
        Self {
            preset: SpriteMaterialPreset::None,
            intensity: DEFAULT_FLASH_INTENSITY as f32,
            threshold: DEFAULT_DISSOLVE_THRESHOLD as f32,
            edge_width: DEFAULT_DISSOLVE_EDGE_WIDTH as f32,
        }
    }
}

fn clamped_param(values: &Value, key: &str, default: f64) -> f32 {
    let raw = values
        .get(key)
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite())
        .unwrap_or(default);
    raw.clamp(0.0, 1.0) as f32
}

impl SpriteMaterialSpec {
    /// Read the material description from a Sprite2D `values` object.
    /// Absent or malformed entries fall back to the defaults.
    pub fn from_values(values: &Value) -> Self {
        let mut spec = Self::default();
        if let Some(raw) = values.get(MATERIAL_PRESET_KEY).and_then(|v| v.as_str()) {
            match SpriteMaterialPreset::parse(raw) {
                Ok(preset) => spec.preset = preset,
                Err(_) => spec.preset = SpriteMaterialPreset::None,
            }
        }
        spec.intensity = clamped_param(values, MATERIAL_INTENSITY_KEY, DEFAULT_FLASH_INTENSITY);
        spec.threshold = clamped_param(values, MATERIAL_THRESHOLD_KEY, DEFAULT_DISSOLVE_THRESHOLD);
        spec.edge_width =
            clamped_param(values, MATERIAL_EDGE_WIDTH_KEY, DEFAULT_DISSOLVE_EDGE_WIDTH);
        spec
    }

    /// Built-in fragment shader resource for this preset (TASK-775):
    /// presets are fixed shaders with authored parameters, never an
    /// arbitrary shader editor surface. `None` for the no-preset state.
    pub fn shader_resource(&self) -> Option<&'static str> {
        match self.preset {
            SpriteMaterialPreset::None => None,
            SpriteMaterialPreset::Flash => Some(FLASH_SHADER_RESOURCE),
            SpriteMaterialPreset::Dissolve => Some(DISSOLVE_SHADER_RESOURCE),
        }
    }

    /// Uniform lanes the Bevy adapters bind at `@binding(20)` (TASK-775):
    /// Flash `[intensity, 0, 0, 0]`, Dissolve
    /// `[threshold, edge_width, DISSOLVE_NOISE_SCALE, 0]`. Single source
    /// shared by the scene-preview adapter and the Player resolution so
    /// the serialized parameters cannot drift between destinations.
    pub fn uniform_params(&self) -> [f32; 4] {
        match self.preset {
            SpriteMaterialPreset::Flash => [self.intensity, 0.0, 0.0, 0.0],
            SpriteMaterialPreset::Dissolve => {
                [self.threshold, self.edge_width, DISSOLVE_NOISE_SCALE, 0.0]
            }
            SpriteMaterialPreset::None => [0.0, 0.0, 0.0, 0.0],
        }
    }

    /// Serialized material description (TASK-775): preset, authored
    /// parameters, shader resource and uniform lanes as one JSON value.
    /// The Inspector GUI builds the identical shape from the same
    /// document values, and the Player comparison resolves through
    /// this function, so GUI == scene == Player is checkable by
    /// equality instead of by eyeballing rendered pixels.
    pub fn serialized_params(&self) -> Value {
        let params = self.uniform_params();
        serde_json::json!({
            "preset": self.preset.as_str(),
            "intensity": self.intensity,
            "threshold": self.threshold,
            "edge_width": self.edge_width,
            "shader": self.shader_resource().unwrap_or(""),
            "params": [params[0], params[1], params[2], params[3]],
        })
    }

    /// Like [`Self::from_values`] but also captures an unsupported preset
    /// string (owned) for diagnostics.
    pub fn from_values_owned(values: &Value) -> ParsedSpriteMaterial {
        let mut parsed = ParsedSpriteMaterial {
            spec: Self::from_values(values),
            unsupported_preset: None,
        };
        if let Some(raw) = values.get(MATERIAL_PRESET_KEY).and_then(|v| v.as_str()) {
            if SpriteMaterialPreset::parse(raw).is_err() {
                parsed.unsupported_preset = Some(raw.to_string());
            }
        }
        parsed
    }
}

/// [`SpriteMaterialSpec`] plus the owned unsupported-preset string, when any.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedSpriteMaterial {
    /// Effective spec with defaults and clamping applied.
    pub spec: SpriteMaterialSpec,
    /// Raw preset string when it named no supported preset.
    pub unsupported_preset: Option<String>,
}

/// The default key/value pairs written by [`ensure_sprite_material_fields`].
pub fn default_material_fields() -> Map<String, Value> {
    let mut map = Map::new();
    map.insert(
        MATERIAL_PRESET_KEY.to_string(),
        Value::String(SpriteMaterialPreset::None.as_str().to_string()),
    );
    map.insert(
        MATERIAL_INTENSITY_KEY.to_string(),
        serde_json::json!(DEFAULT_FLASH_INTENSITY),
    );
    map.insert(
        MATERIAL_THRESHOLD_KEY.to_string(),
        serde_json::json!(DEFAULT_DISSOLVE_THRESHOLD),
    );
    map.insert(
        MATERIAL_EDGE_WIDTH_KEY.to_string(),
        serde_json::json!(DEFAULT_DISSOLVE_EDGE_WIDTH),
    );
    map
}

/// Materialize the material keys on a Sprite2D `values` object with their
/// defaults, inserting only keys that are absent. `Null` values become an
/// empty object first; non-object values are left untouched. Values already
/// present (authored presets and parameters) are never overwritten.
pub fn ensure_sprite_material_fields(values: &mut Value) {
    if values.is_null() {
        *values = Value::Object(Map::new());
    }
    if let Some(obj) = values.as_object_mut() {
        for (key, default) in default_material_fields() {
            obj.entry(key).or_insert(default);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn absent_keys_parse_to_none_with_defaults() {
        let spec = SpriteMaterialSpec::from_values(&json!({"asset": "hero.png"}));
        assert_eq!(spec.preset, SpriteMaterialPreset::None);
        assert_eq!(spec.intensity, DEFAULT_FLASH_INTENSITY as f32);
        assert_eq!(spec.threshold, DEFAULT_DISSOLVE_THRESHOLD as f32);
        assert_eq!(spec.edge_width, DEFAULT_DISSOLVE_EDGE_WIDTH as f32);
    }

    #[test]
    fn parses_flash_and_dissolve_with_params() {
        let flash = SpriteMaterialSpec::from_values(&json!({
            "material_preset": "Flash", "material_intensity": 0.3
        }));
        assert_eq!(flash.preset, SpriteMaterialPreset::Flash);
        assert_eq!(flash.intensity, 0.3);

        let dissolve = SpriteMaterialSpec::from_values(&json!({
            "material_preset": "Dissolve",
            "material_threshold": 0.7,
            "material_edge_width": 0.1
        }));
        assert_eq!(dissolve.preset, SpriteMaterialPreset::Dissolve);
        assert_eq!(dissolve.threshold, 0.7);
        assert_eq!(dissolve.edge_width, 0.1);
    }

    #[test]
    fn params_are_clamped_to_unit_range() {
        let spec = SpriteMaterialSpec::from_values(&json!({
            "material_intensity": 1.7, "material_threshold": -0.5, "material_edge_width": 42
        }));
        assert_eq!(spec.intensity, 1.0);
        assert_eq!(spec.threshold, 0.0);
        assert_eq!(spec.edge_width, 1.0);
    }

    #[test]
    fn malformed_params_fall_back_to_defaults() {
        let spec = SpriteMaterialSpec::from_values(&json!({
            "material_intensity": "high", "material_threshold": true
        }));
        assert_eq!(spec.intensity, DEFAULT_FLASH_INTENSITY as f32);
        assert_eq!(spec.threshold, DEFAULT_DISSOLVE_THRESHOLD as f32);
    }

    #[test]
    fn unsupported_preset_is_captured_for_diagnostics() {
        let parsed = SpriteMaterialSpec::from_values_owned(&json!({
            "material_preset": "Sparkle"
        }));
        assert_eq!(parsed.spec.preset, SpriteMaterialPreset::None);
        assert_eq!(parsed.unsupported_preset.as_deref(), Some("Sparkle"));

        let known = SpriteMaterialSpec::from_values_owned(&json!({
            "material_preset": "Flash"
        }));
        assert_eq!(known.unsupported_preset, None);
    }

    #[test]
    fn ensure_inserts_only_missing_keys() {
        let mut values = json!({"asset": "hero.png", "material_preset": "Dissolve"});
        ensure_sprite_material_fields(&mut values);
        assert_eq!(values["material_preset"], "Dissolve");
        assert_eq!(values[MATERIAL_INTENSITY_KEY], DEFAULT_FLASH_INTENSITY);
        assert_eq!(values[MATERIAL_THRESHOLD_KEY], DEFAULT_DISSOLVE_THRESHOLD);
        assert_eq!(values[MATERIAL_EDGE_WIDTH_KEY], DEFAULT_DISSOLVE_EDGE_WIDTH);
        // Applying it again is a no-op (idempotent).
        let before = values.clone();
        ensure_sprite_material_fields(&mut values);
        assert_eq!(values, before);
    }

    #[test]
    fn ensure_turns_null_into_object_with_defaults() {
        let mut values = Value::Null;
        ensure_sprite_material_fields(&mut values);
        assert_eq!(values[MATERIAL_PRESET_KEY], "None");
        let spec = SpriteMaterialSpec::from_values(&values);
        assert_eq!(spec.preset, SpriteMaterialPreset::None);
    }

    // TASK-775 AC2: the serialized form an Inspector GUI edit lands in
    // the document and the Player resolution are one Rust function;
    // uniform lanes are the adapter's binding-20 lanes.
    #[test]
    fn serialized_params_match_gui_values_and_uniform_lanes() {
        let gui_flash = json!({
            "material_preset": "Flash", "material_intensity": 0.3,
            "material_threshold": 0.5, "material_edge_width": 0.06
        });
        let flash = SpriteMaterialSpec::from_values(&gui_flash);
        assert_eq!(flash.uniform_params(), [0.3, 0.0, 0.0, 0.0]);
        assert_eq!(flash.shader_resource(), Some(FLASH_SHADER_RESOURCE));
        assert_eq!(
            flash.serialized_params(),
            json!({
                "preset": "Flash", "intensity": 0.3_f32, "threshold": 0.5_f32,
                "edge_width": 0.06_f32, "shader": FLASH_SHADER_RESOURCE,
                "params": [0.3_f32, 0.0, 0.0, 0.0]
            })
        );

        let dissolve = SpriteMaterialSpec::from_values(&json!({
            "material_preset": "Dissolve",
            "material_threshold": 0.7, "material_edge_width": 0.1
        }));
        assert_eq!(
            dissolve.uniform_params(),
            [0.7, 0.1, DISSOLVE_NOISE_SCALE, 0.0]
        );
        assert_eq!(dissolve.shader_resource(), Some(DISSOLVE_SHADER_RESOURCE));

        // Defaults are the GUI defaults (ComponentCard MATERIAL_DEFAULTS).
        let defaults = SpriteMaterialSpec::from_values(&json!({
            "material_preset": "Flash"
        }));
        assert_eq!(defaults.intensity, DEFAULT_FLASH_INTENSITY as f32);
        let none = SpriteMaterialSpec::default();
        assert_eq!(none.uniform_params(), [0.0, 0.0, 0.0, 0.0]);
        assert_eq!(none.shader_resource(), None);
        assert_eq!(none.serialized_params()["shader"], "");
    }

    #[test]
    fn preset_strings_roundtrip() {
        for preset in [
            SpriteMaterialPreset::None,
            SpriteMaterialPreset::Flash,
            SpriteMaterialPreset::Dissolve,
        ] {
            assert_eq!(
                SpriteMaterialPreset::parse(preset.as_str()).unwrap(),
                preset
            );
        }
        assert!(SpriteMaterialPreset::parse("sparkle").is_err());
    }
}
