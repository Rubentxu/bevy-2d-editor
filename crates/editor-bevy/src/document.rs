//! SceneDocument data model for the Bevy 2D Editor.
//!
//! This module contains the core types for representing editor scenes
//! as structured JSON documents.

use std::collections::BTreeMap;
use std::fmt;

use crate::scene_instance::SceneInstance;

// StableId is a type alias to editor_model::ids::StableId (see above).
// ComponentInstance is still defined locally in this module.
// scene_instance module re-exports ComponentInstance from editor_model::component
// (see scene_instance.rs) to break the document ↔ scene_instance circular import.

/// Opaque stable identifier for entities.
///
/// Type alias to the canonical `editor_model::ids::StableId` (ADR-0049).
/// The inner `String` serializes as a plain string via serde `#[serde(transparent)]`
/// on the editor_model type.
pub type StableId = editor_model::ids::StableId;

// T-02-14 LocalId collapse (completed in v0.88): canonical definition lives in
// editor_model::ids::LocalId. This re-export keeps `editor_bevy::document::LocalId`
// paths compiling; the API is identical (new/as_str/is_empty/Display, serde transparent).
pub use editor_model::ids::LocalId;

/// 2D vector with x and y components.
///
/// TASK-691: re-export of the canonical `editor_model::document::Vec2`.
/// The former local copy was member-by-member identical (public
/// `x`/`y: f32`, `new`/`splat`, `Debug + Clone + Copy + PartialEq +
/// Serialize + Deserialize`, no `Default`, serde shape `{"x":…,"y":…}`),
/// proven by the TASK-691 characterization tests in this module passing
/// unchanged before and after the switch. No conversion is needed
/// because there is a single type now.
pub use editor_model::document::Vec2;

/// RGBA color with floating-point components in [0, 1] range.
///
/// TASK-691: re-export of the canonical `editor_model::document::Color`.
/// The former local copy was member-by-member identical (public
/// `r`/`g`/`b`/`a: f32`, `new`/`srgb`, `Debug + Clone + Copy + PartialEq
/// + Serialize + Deserialize`, no `Default`, serde shape
/// `{"r":…,"g":…,"b":…,"a":…}`).
pub use editor_model::document::Color;

/// Anchor point for sprites and other positioned elements.
/// Serializes as PascalCase strings (e.g., "Center", "TopLeft").
///
/// TASK-691: re-export of the canonical `editor_model::document::Anchor`.
/// The former local copy was member-by-member identical (same 9 variants
/// in the same order, `Debug + Clone + Copy + PartialEq + Eq + Serialize
/// + Deserialize`, `#[serde(rename_all = "PascalCase")]`, no `Default`).
/// The model copy additionally carries `Anchor::to_pivot` (composition),
/// which this path now shares.
pub use editor_model::document::Anchor;

/// The root document type representing a complete scene.
/// This is the source-of-truth structure stored as JSON.
///
/// H2.3: type alias to `editor_model::document::SceneDocument`. The two
/// types were structurally identical except for `extension_data: BTreeMap<String, Value>`
/// (added by ADR-0046 in editor-model for forward compatibility). The editor-model
/// version is now the canonical source; the bevy path is a thin alias. Empty
/// `extension_data` serializes transparently, so existing JSON documents
/// round-trip unchanged.
pub type SceneDocument = editor_model::document::SceneDocument;

/// A single entity within a scene with its associated components.
///
/// H2.3: type alias to `editor_model::document::Entity`. Structurally identical;
/// now shares the canonical definition.
pub type Entity = editor_model::document::Entity;

/// A component instance attaching typed values to an entity.
///
/// H2.3: type alias to `editor_model::ComponentInstance` — the two types were
/// structurally identical (both `type_id: ComponentTypeId` + `values: serde_json::Value`)
/// and now share the canonical definition. Existing callers continue to compile
/// because the alias preserves the name; field access is unchanged.
pub type ComponentInstance = editor_model::ComponentInstance;

#[cfg(test)]
mod tests {
    use super::*;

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
                extension_data: Default::default(),
            }],
            instances: BTreeMap::new(),
            extension_data: Default::default(),
        };

        let json = serde_json::to_string(&doc).unwrap();
        assert!(json.contains("\"version\":\"0.1\""));
        assert!(json.contains("\"scene_id\":\"scene_001\""));
        assert!(json.contains("\"name\":\"Test Scene\""));
        assert!(json.contains("\"entities\""));
    }

    // §2.1: Serialize an empty scene
    #[test]
    fn test_serialize_empty_scene() {
        let doc = SceneDocument {
            version: "0.1".to_string(),
            scene_id: "empty".to_string(),
            name: "Empty Scene".to_string(),
            entities: vec![],
            instances: BTreeMap::new(),
            extension_data: Default::default(),
        };

        let json = serde_json::to_string(&doc).unwrap();
        let deserialized: SceneDocument = serde_json::from_str(&json).unwrap();
        assert!(deserialized.entities.is_empty());
    }

    // §2.2: Deserialize a well-formed scene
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

    // §2.3: Roundtrip preserves hierarchy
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
                    extension_data: Default::default(),
                },
                Entity {
                    id: StableId::new("child_01"),
                    local_id: LocalId::new("child_01"),
                    name: "Child".to_string(),
                    parent: Some(StableId::new("parent_01")),
                    components: vec![],
                    extension_data: Default::default(),
                },
            ],
            instances: BTreeMap::new(),
            extension_data: Default::default(),
        };

        let json = serde_json::to_string(&doc).unwrap();
        let roundtripped: SceneDocument = serde_json::from_str(&json).unwrap();

        assert_eq!(doc.version, roundtripped.version);
        assert_eq!(doc.entities.len(), roundtripped.entities.len());
        assert_eq!(doc.entities[1].parent, roundtripped.entities[1].parent);
    }

    // §2.4: Rename preserves ID
    #[test]
    fn test_rename_preserves_id() {
        let mut entity = Entity {
            id: StableId::new("ent_01J..."),
            local_id: LocalId::new("ent_01J..."),
            name: "Player".to_string(),
            parent: None,
            components: vec![],
            extension_data: Default::default(),
        };

        entity.name = "PlayerSpawn".to_string();
        assert_eq!(entity.id.as_str(), "ent_01J...");
    }

    // §2.5: IDs are opaque and value-comparable
    #[test]
    fn test_ids_are_opaque() {
        let id1 = StableId::new("ent_01");
        let id2 = StableId::new("ent_02");
        let id1_clone = StableId::new("ent_01");

        assert_eq!(id1, id1_clone);
        assert_ne!(id1, id2);
        // IDs are opaque strings, not indices
        assert_eq!(id1.as_str(), "ent_01");
    }

    // §2.6: Vec2, Color, Anchor JSON shapes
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

    // §2.7: Unknown field preserved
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

    // §2.8: Version field preserved
    #[test]
    fn test_version_field_preserved() {
        let doc = SceneDocument {
            version: "0.1".to_string(),
            scene_id: "scene_001".to_string(),
            name: "Test".to_string(),
            entities: vec![],
            instances: BTreeMap::new(),
            extension_data: Default::default(),
        };

        let json = serde_json::to_string(&doc).unwrap();
        let roundtripped: SceneDocument = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtripped.version, "0.1");
    }

    // §2.9: Instance has namespaced type_id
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

    // §2.10: Component instance structure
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

    // TASK-691: the bevy paths must be the very same types as the model
    // ones (assignments only compile if they are identical types).
    #[test]
    fn test_vec2_color_anchor_are_the_model_types_task691() {
        let v: editor_model::document::Vec2 = super::Vec2::new(1.0, 2.0);
        let _back: super::Vec2 = v;
        let c: editor_model::document::Color = super::Color::srgb(1.0, 0.0, 0.0);
        let _back: super::Color = c;
        let a: editor_model::document::Anchor = super::Anchor::TopLeft;
        let _back: super::Anchor = a;
        // The model-side inherent impl travels with the type.
        let _pivot = super::Anchor::Center.to_pivot();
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
