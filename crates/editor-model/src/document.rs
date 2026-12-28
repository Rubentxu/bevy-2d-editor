//! SceneDocument data model for the Bevy 2D Editor.
//!
//! This module contains the core types for representing editor scenes
//! as structured JSON documents.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::component::ComponentInstance;
use crate::ids::{LocalId, StableId};
use crate::scene_instance::SceneInstance;

/// 2D vector with x and y components.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    /// X component.
    pub x: f32,
    /// Y component.
    pub y: f32,
}

impl Vec2 {
    /// Construct a new Vec2 from x and y components.
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// Construct a Vec2 with both components set to `v`.
    pub fn splat(v: f32) -> Self {
        Self { x: v, y: v }
    }
}

/// RGBA color with floating-point components in [0, 1] range.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Color {
    /// Red component.
    pub r: f32,
    /// Green component.
    pub g: f32,
    /// Blue component.
    pub b: f32,
    /// Alpha (opacity) component.
    pub a: f32,
}

impl Color {
    /// Construct a new Color from r, g, b, a components.
    pub fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Construct an opaque Color from sRGB components (assumes alpha = 1.0).
    pub fn srgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }
}

/// Anchor point for sprites and other positioned elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum Anchor {
    /// Center point.
    Center,
    /// Top-left corner.
    TopLeft,
    /// Top-right corner.
    TopRight,
    /// Bottom-left corner.
    BottomLeft,
    /// Bottom-right corner.
    BottomRight,
    /// Top center.
    TopCenter,
    /// Bottom center.
    BottomCenter,
    /// Center left.
    CenterLeft,
    /// Center right.
    CenterRight,
}

/// The root document type representing a complete scene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneDocument {
    /// Document format version.
    pub version: String,
    /// Stable identifier for this scene.
    pub scene_id: String,
    /// Human-readable scene name.
    pub name: String,
    /// All entities belonging to this scene.
    pub entities: Vec<Entity>,
    /// Placed Scene Instances indexed by StableId.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub instances: BTreeMap<StableId, SceneInstance>,
    /// Unknown JSON fields preserved for forward compatibility (ADR-0046 rule 2).
    #[serde(default, flatten)]
    pub extension_data: BTreeMap<String, serde_json::Value>,
}

impl Default for SceneDocument {
    fn default() -> Self {
        Self {
            version: "0.1".to_string(),
            scene_id: String::new(),
            name: String::new(),
            entities: Vec::new(),
            instances: BTreeMap::new(),
            extension_data: BTreeMap::new(),
        }
    }
}

impl SceneDocument {
    /// Canonical stored form of a scene: pretty JSON plus a final
    /// newline, byte-identical for equal documents (TASK-375: the
    /// single derivation shared by the native store write
    /// `editor_application::scene_service::canonical_scene_bytes`,
    /// the gallery ChangeSet processor, and the WASM reject
    /// cleanup — the application helper itself is native-gated, so
    /// the derivation lives here in the model).
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut text =
            serde_json::to_string_pretty(self).expect("a SceneDocument always serializes");
        text.push('\n');
        text.into_bytes()
    }
}

/// A single entity within a scene with its associated components.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    /// Stable identifier for this entity.
    pub id: StableId,
    /// Local identifier within the scene. Falls back to id if not set.
    #[serde(default, skip_serializing_if = "LocalId::is_empty")]
    pub local_id: LocalId,
    /// Human-readable name.
    pub name: String,
    /// StableId of the parent entity, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<StableId>,
    /// Components attached to this entity.
    pub components: Vec<ComponentInstance>,
    /// Unknown JSON fields preserved for forward compatibility (ADR-0046 rule 2).
    #[serde(default, flatten)]
    pub extension_data: BTreeMap<String, serde_json::Value>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_serialize_populated_scene() {
        let doc = SceneDocument {
            version: "0.1".to_string(),
            scene_id: "scene_001".to_string(),
            name: "Test Scene".to_string(),
            entities: vec![Entity {
                id: StableId::new("ent_01"),
                local_id: LocalId::new("ent_01"),
                name: "Player".to_string(),
                parent: None,
                components: vec![],
                extension_data: BTreeMap::new(),
            }],
            instances: BTreeMap::new(),
            extension_data: BTreeMap::new(),
        };

        let json = serde_json::to_string(&doc).unwrap();
        assert!(json.contains("\"version\":\"0.1\""));
        assert!(json.contains("\"scene_id\":\"scene_001\""));
        assert!(json.contains("\"name\":\"Test Scene\""));
        assert!(json.contains("\"entities\""));
    }

    #[test]
    fn test_serialize_empty_scene() {
        let doc = SceneDocument {
            version: "0.1".to_string(),
            scene_id: "empty".to_string(),
            name: "Empty Scene".to_string(),
            entities: vec![],
            instances: BTreeMap::new(),
            extension_data: BTreeMap::new(),
        };

        let json = serde_json::to_string(&doc).unwrap();
        let deserialized: SceneDocument = serde_json::from_str(&json).unwrap();
        assert!(deserialized.entities.is_empty());
    }

    #[test]
    fn test_deserialize_well_formed_scene() {
        let json = r#"{
            "version": "0.1",
            "scene_id": "scene_001",
            "name": "Test Scene",
            "entities": [
                {
                    "id": "ent_01",
                    "name": "Player",
                    "components": [
                        {
                            "type_id": "editor.Transform2D",
                            "values": {"translation": {"x": 100.0, "y": 200.0}}
                        }
                    ]
                }
            ]
        }"#;

        let doc: SceneDocument = serde_json::from_str(json).unwrap();
        assert_eq!(doc.version, "0.1");
        assert_eq!(doc.scene_id, "scene_001");
        assert_eq!(doc.entities.len(), 1);
        assert_eq!(doc.entities[0].name, "Player");
        assert_eq!(doc.entities[0].components[0].type_id, "editor.Transform2D");
    }

    #[test]
    fn test_roundtrip_preserves_hierarchy() {
        let doc = SceneDocument {
            version: "0.1".to_string(),
            scene_id: "scene_001".to_string(),
            name: "Hierarchy Test".to_string(),
            entities: vec![
                Entity {
                    id: StableId::new("parent_01"),
                    local_id: LocalId::new("parent_01"),
                    name: "Parent".to_string(),
                    parent: None,
                    components: vec![],
                    extension_data: BTreeMap::new(),
                },
                Entity {
                    id: StableId::new("child_01"),
                    local_id: LocalId::new("child_01"),
                    name: "Child".to_string(),
                    parent: Some(StableId::new("parent_01")),
                    components: vec![],
                    extension_data: BTreeMap::new(),
                },
            ],
            instances: BTreeMap::new(),
            extension_data: BTreeMap::new(),
        };

        let json = serde_json::to_string(&doc).unwrap();
        let roundtripped: SceneDocument = serde_json::from_str(&json).unwrap();

        assert_eq!(doc.version, roundtripped.version);
        assert_eq!(doc.entities.len(), roundtripped.entities.len());
        assert_eq!(doc.entities[1].parent, roundtripped.entities[1].parent);
    }

    #[test]
    fn test_rename_preserves_id() {
        let mut entity = Entity {
            id: StableId::new("ent_01J..."),
            local_id: LocalId::new("ent_01J..."),
            name: "Player".to_string(),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        };

        entity.name = "PlayerSpawn".to_string();
        assert_eq!(entity.id.as_str(), "ent_01J...");
    }

    #[test]
    fn test_ids_are_opaque() {
        let id1 = StableId::new("ent_01");
        let id2 = StableId::new("ent_02");
        let id1_clone = StableId::new("ent_01");

        assert_eq!(id1, id1_clone);
        assert_ne!(id1, id2);
        assert_eq!(id1.as_str(), "ent_01");
    }

    #[test]
    fn test_vec2_color_anchor_json_shapes() {
        let vec2 = Vec2::new(10.0, 20.0);
        let vec2_json = serde_json::to_string(&vec2).unwrap();
        assert!(vec2_json.contains("\"x\":10"));
        assert!(vec2_json.contains("\"y\":20"));

        let color = Color::new(1.0, 0.5, 0.25, 1.0);
        let color_json = serde_json::to_string(&color).unwrap();
        assert!(color_json.contains("\"r\":1"));
        assert!(color_json.contains("\"g\":0.5"));
        assert!(color_json.contains("\"b\":0.25"));
        assert!(color_json.contains("\"a\":1"));

        let anchor = Anchor::Center;
        let anchor_json = serde_json::to_string(&anchor).unwrap();
        assert_eq!(anchor_json, "\"Center\"");
    }

    #[test]
    fn test_unknown_field_preserved() {
        let json = r#"{
            "version": "0.1",
            "scene_id": "scene_001",
            "name": "Test",
            "entities": [
                {
                    "id": "ent_01",
                    "name": "Test",
                    "components": [
                        {
                            "type_id": "editor.Custom",
                            "values": {"unknown_field": "preserved", "x": 1}
                        }
                    ]
                }
            ]
        }"#;

        let doc: SceneDocument = serde_json::from_str(json).unwrap();
        let values = &doc.entities[0].components[0].values;
        assert_eq!(values.get("unknown_field").unwrap(), "preserved");
        assert_eq!(values.get("x").unwrap(), 1);
    }

    #[test]
    fn test_version_field_preserved() {
        let doc = SceneDocument {
            version: "0.1".to_string(),
            scene_id: "scene_001".to_string(),
            name: "Test".to_string(),
            entities: vec![],
            instances: BTreeMap::new(),
            extension_data: BTreeMap::new(),
        };

        let json = serde_json::to_string(&doc).unwrap();
        let roundtripped: SceneDocument = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtripped.version, "0.1");
    }

    #[test]
    fn test_instance_has_namespaced_type_id() {
        let instance = ComponentInstance {
            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
            values: serde_json::json!({}),
        };

        assert!(instance.type_id.contains("editor."));
        let json = serde_json::to_string(&instance).unwrap();
        assert!(json.contains("\"type_id\":\"editor.Transform2D\""));
    }

    #[test]
    fn test_component_instance_structure() {
        let instance = ComponentInstance {
            type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            values: serde_json::json!({
                "color": {"r": 1.0, "g": 0.0, "b": 0.0, "a": 1.0},
                "anchor": "Center"
            }),
        };

        let json = serde_json::to_string(&instance).unwrap();
        let roundtripped: ComponentInstance = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtripped.type_id, "editor.Sprite2D");
        assert_eq!(roundtripped.values["color"]["r"], 1.0);
    }

    // TASK-691 characterization: Vec2, Color and Anchor have no Default
    // impl in either crate (public fields + new/splat/srgb constructors
    // only); their exact serde shapes must survive the editor-bevy
    // re-export unchanged.
    fn assert_vec2_color_traits<T: std::fmt::Debug + Clone + Copy + PartialEq + serde::Serialize + serde::de::DeserializeOwned>() {}
    fn assert_anchor_traits<T: std::fmt::Debug + Clone + Copy + PartialEq + Eq + serde::Serialize + serde::de::DeserializeOwned>() {}

    #[test]
    fn test_vec2_color_anchor_exact_serde_shapes_task691() {
        assert_vec2_color_traits::<Vec2>();
        assert_vec2_color_traits::<Color>();
        assert_anchor_traits::<Anchor>();

        assert_eq!(
            serde_json::to_string(&Vec2::new(10.0, 20.0)).unwrap(),
            "{\"x\":10.0,\"y\":20.0}"
        );
        assert_eq!(
            serde_json::to_string(&Vec2::splat(-3.5)).unwrap(),
            "{\"x\":-3.5,\"y\":-3.5}"
        );
        let v: Vec2 = serde_json::from_str("{\"x\":10.0,\"y\":20.0}").unwrap();
        assert_eq!(v, Vec2 { x: 10.0, y: 20.0 });

        assert_eq!(
            serde_json::to_string(&Color::new(1.0, 0.5, 0.25, 1.0)).unwrap(),
            "{\"r\":1.0,\"g\":0.5,\"b\":0.25,\"a\":1.0}"
        );
        assert_eq!(
            Color::srgb(1.0, 0.0, 0.0),
            Color {
                r: 1.0,
                g: 0.0,
                b: 0.0,
                a: 1.0
            }
        );
        let c: Color = serde_json::from_str("{\"r\":1.0,\"g\":0.5,\"b\":0.25,\"a\":1.0}").unwrap();
        assert_eq!(c, Color::new(1.0, 0.5, 0.25, 1.0));

        let anchors = [
            (Anchor::Center, "\"Center\""),
            (Anchor::TopLeft, "\"TopLeft\""),
            (Anchor::TopRight, "\"TopRight\""),
            (Anchor::BottomLeft, "\"BottomLeft\""),
            (Anchor::BottomRight, "\"BottomRight\""),
            (Anchor::TopCenter, "\"TopCenter\""),
            (Anchor::BottomCenter, "\"BottomCenter\""),
            (Anchor::CenterLeft, "\"CenterLeft\""),
            (Anchor::CenterRight, "\"CenterRight\""),
        ];
        for (anchor, expected) in anchors {
            assert_eq!(serde_json::to_string(&anchor).unwrap(), expected);
            let back: Anchor = serde_json::from_str(expected).unwrap();
            assert_eq!(back, anchor);
        }
    }

    // TASK-691: a historical v0.1 scene carrying Vec2/Color/Anchor JSON
    // shapes inside component values must round-trip byte-identically
    // through canonical_bytes before and after the editor-bevy re-export.
    #[test]
    fn test_historical_scene_vec2_color_anchor_roundtrip_task691() {
        let historical = r#"{"version":"0.1","scene_id":"legacy","name":"Legacy","entities":[{"id":"e1","name":"Hero","components":[{"type_id":"editor.Transform2D","values":{"translation":{"x":100.0,"y":200.0},"scale":{"x":2.0,"y":2.0}}},{"type_id":"editor.Sprite2D","values":{"color":{"r":1.0,"g":0.5,"b":0.25,"a":1.0},"anchor":"BottomRight"}}]}]}"#;

        let doc: SceneDocument = serde_json::from_str(historical).unwrap();
        let first = doc.canonical_bytes();
        let reparsed: SceneDocument = serde_json::from_slice(&first).unwrap();
        assert_eq!(reparsed, doc);
        assert_eq!(reparsed.canonical_bytes(), first);

        let transform = &doc.entities[0].components[0].values;
        assert_eq!(transform["translation"]["x"], 100.0);
        assert_eq!(transform["translation"]["y"], 200.0);
        let sprite = &doc.entities[0].components[1].values;
        assert_eq!(sprite["color"]["r"], 1.0);
        assert_eq!(sprite["color"]["g"], 0.5);
        assert_eq!(sprite["color"]["b"], 0.25);
        assert_eq!(sprite["color"]["a"], 1.0);
        assert_eq!(sprite["anchor"], "BottomRight");
    }
}
