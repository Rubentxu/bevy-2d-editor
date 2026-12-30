//! Typed Sprite2D diagnostics shared across the session/WASM boundary
//! (TASK-424).
//!
//! These three records are the canonical owner types for preview sprite
//! failures. Before TASK-424 they lived in `editor-bevy`
//! (`preview_runtime` / `sprite_materials`) and the session bridge view
//! (`PreviewInspectorState`) stored them as `serde_json::Value`, so
//! publishing ran Rust → `Value` → Rust and the read side used
//! `filter_map(|v| from_value(v).ok())`, silently discarding any entry
//! that failed to deserialize. The types now live in `editor-model`
//! (which `editor-bevy` already depends on; the reverse would be an
//! inverse dependency), the session stores them typed, and JSON
//! serialization happens only at the external boundary (the
//! `#[wasm_bindgen]` probes in `editor-bevy`). Field names, order and
//! serde defaults are unchanged, so the JSON contract seen by the
//! frontend is byte-identical.

use serde::{Deserialize, Serialize};

/// One failed Sprite2D asset resolution, surfaced to JS for probes/UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpriteImageDiagnostic {
    /// Asset id that failed to resolve (e.g. `"hero.png"`).
    pub asset: String,
    /// Underlying resolution error (e.g. store entry-not-found).
    pub error: String,
    /// Entity label whose Sprite2D referenced the asset when the
    /// failure was first recorded (TASK-787): the resolvable holder
    /// the validation view opens by reference. Empty for records
    /// published before the field existed (serde default keeps the
    /// pre-TASK-787 JSON byte-identical in that case).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub entity: String,
}

/// Effective texture-profile outcome for one asset, surfaced to JS probes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextureProfileDiagnostic {
    /// Asset id the profile outcome belongs to.
    pub asset: String,
    /// Recorded profile name; `""` when no profile was readable.
    pub profile: String,
    /// Recorded profile schema version; `0` when no profile was readable.
    pub profile_version: u32,
    /// Whether the profile's sampler was applied to the decoded image.
    pub applied: bool,
    /// `"nearest"`, `"linear"`, or `"default"` (no/stale profile).
    pub filter: String,
    /// `""` when applied; otherwise `"source_changed"`, `"derived_missing"`,
    /// or a TASK-414 sidecar failure: `"read_error"`, `"invalid_json"`,
    /// `"invalid_profile"`. A legitimate absence records no diagnostic at
    /// all, so it stays distinct from every failure reason.
    pub reason: String,
    /// Useful cause for a non-applied outcome: the underlying store or
    /// parse error for sidecar failures, the fingerprint pair for a stale
    /// source, the derived id for a missing derived asset. `""` when
    /// applied. Defaults on read so older published snapshots lacking the
    /// field still deserialize.
    #[serde(default)]
    pub detail: String,
}

/// One failed sprite-material application, surfaced to JS for probes/UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpriteMaterialDiagnostic {
    /// Entity label the preset was authored on.
    pub entity: String,
    /// Authored (unsupported/unapplied) preset name.
    pub preset: String,
    /// Why the preset was not applied.
    pub error: String,
    /// Texture resource the preset needs (TASK-775 AC3): the authored
    /// `asset` id, `""` when none is assigned or the producer predates
    /// the field. Lets the GUI name the missing resource instead of a
    /// generic "needs image" line.
    #[serde(default)]
    pub resource: String,
    /// Destination that could not apply the preset (TASK-775 AC3):
    /// `"scene"` (editor preview) or `"player"` (exported Player);
    /// `""` for legacy entries. A missing texture must say which
    /// destination lost the effect.
    #[serde(default)]
    pub destination: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    // TASK-424 AC1: the JSON contract (field names/order, defaults) is
    // the one the frontend consumed from the editor-bevy definitions.
    #[test]
    fn json_contract_is_unchanged() {
        let image = SpriteImageDiagnostic {
            asset: "hero.png".to_string(),
            error: "entry not found: resources/hero.png".to_string(),
            entity: String::new(),
        };
        assert_eq!(
            serde_json::to_string(&image).unwrap(),
            r#"{"asset":"hero.png","error":"entry not found: resources/hero.png"}"#
        );

        let profile = TextureProfileDiagnostic {
            asset: "hero.png".to_string(),
            profile: String::new(),
            profile_version: 0,
            applied: false,
            filter: "default".to_string(),
            reason: "invalid_json".to_string(),
            detail: "expected value at line 1 column 2".to_string(),
        };
        assert_eq!(
            serde_json::to_string(&profile).unwrap(),
            r#"{"asset":"hero.png","profile":"","profile_version":0,"applied":false,"filter":"default","reason":"invalid_json","detail":"expected value at line 1 column 2"}"#
        );

        let material = SpriteMaterialDiagnostic {
            entity: "entity e1".to_string(),
            preset: "Flash".to_string(),
            error: "needs image".to_string(),
            resource: "hero.png".to_string(),
            destination: "scene".to_string(),
        };
        assert_eq!(
            serde_json::to_string(&material).unwrap(),
            r#"{"entity":"entity e1","preset":"Flash","error":"needs image","resource":"hero.png","destination":"scene"}"#
        );
    }

    // TASK-775 AC3: a missing texture names the resource and the
    // affected destination; legacy entries without the fields still
    // deserialize with empty resource/destination.
    #[test]
    fn material_missing_texture_names_resource_and_destination() {
        let legacy = r#"{"entity":"entity e1","preset":"Flash","error":"needs image"}"#;
        let parsed: SpriteMaterialDiagnostic = serde_json::from_str(legacy).unwrap();
        assert_eq!(parsed.resource, "");
        assert_eq!(parsed.destination, "");

        let typed = SpriteMaterialDiagnostic {
            entity: "entity e2".to_string(),
            preset: "Dissolve".to_string(),
            error: "missing texture".to_string(),
            resource: "missing.png".to_string(),
            destination: "player".to_string(),
        };
        let roundtrip: SpriteMaterialDiagnostic =
            serde_json::from_str(&serde_json::to_string(&typed).unwrap()).unwrap();
        assert_eq!(roundtrip, typed);
        assert_eq!(roundtrip.resource, "missing.png");
        assert_eq!(roundtrip.destination, "player");
    }

    // TASK-414 back-compat: snapshots published before `detail` existed
    // still deserialize, with the cause defaulting to empty.
    #[test]
    fn profile_without_detail_still_deserializes() {
        let legacy = r#"{"asset":"hero.png","profile":"p","profile_version":1,"applied":true,"filter":"nearest","reason":""}"#;
        let parsed: TextureProfileDiagnostic = serde_json::from_str(legacy).unwrap();
        assert_eq!(parsed.detail, "");
        assert_eq!(parsed.reason, "");
    }
}
