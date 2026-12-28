//! BSN IR — lossy semantic projection of SceneAssetDocument aligned with Bevy 0.19 BSN.
//! See ADR-0005 §BSN IR.
//!
//! # Conversion map (editor document ↔ BSN), proven by `bsn_roundtrip_corpus`
//!
//! Direction editor → IR (`bsn_ir_from_scene_asset`), IR → `.bsn` text
//! (`bsn_export::emit_bsn_text`), `.bsn` text → IR (`bsn_import`), IR →
//! editor (`scene_asset_from_bsn_ir`). "Preserved" means the full text
//! round-trip editor → `.bsn` → editor restores the field (numbers
//! compared numerically, not byte-wise).
//!
//! | Field | IR projection | `.bsn` text round-trip |
//! |---|---|---|
//! | `logical_path` | `BsnIr.asset_refs = [logical_path]` | **Lossy**: text carries no `asset_refs`; import leaves `logical_path` empty. |
//! | `asset_id`, `role`, `version` | dropped | **Lossy**: import defaults (`""`, `Fragment`, `1`). |
//! | `metadata`, `exposed_properties`, `layers` (incl. `SceneInstance` overrides) | dropped | **Lossy**: import defaults (empty). Overrides live on instances, never projected. |
//! | doc/entity `extension_data` | preserved (`BsnIr`/`BsnIrNode.extension_data`) | **Preserved** via synthetic `editor.extension_doc` / `editor.extension` components emitted only when non-empty. |
//! | entity `local_id` | node `identifier` | **Preserved**. |
//! | entity `local_path`, `name` | dropped | **Reconstructed** on import (identifier path; `editor.Name` value), not preserved verbatim. |
//! | components (map `type_id → values`) | all types incl. unknown | See emitter rules below. Duplicate `type_id` on one entity: last wins in the IR map (**lossy**). |
//! | `Child` relationships (any depth) | nested `children` + edges | **Preserved** (recursive). |
//! | `Custom` relationships, `field_path` | dropped | **Lossy**. |
//! | entities unreachable from the root via `Child` edges | dropped | **Lossy** (single-root IR has no forest). |
//! | `BsnIr.patches` | always empty from a document | **Lossy** in text (never emitted; import yields empty). |
//! | `NodeKind::SceneComponent(type_id)` | never set from a document (always `Plain`) | **Preserved** for hand-built IRs via an `@type_id` line; documents never produce it. |
//!
//! Emitter rules (`bsn_export`): `editor.Name` → `Name("…")`,
//! `editor.Transform2D` → `Transform { … Vec2::new(…) }`,
//! `editor.Sprite2D` → `Sprite { … Color::srgba(…) }` (+ sibling
//! `Anchor(Vec2::new(…))` when non-center), `game.*` and any unknown
//! type → opaque passthrough with the verbatim `type_id` and lossless
//! JSON-value encoding (objects, arrays as `(…)`, `null`, nested
//! values). Import maps the Bevy names back to `editor.*`. Known
//! losses inside those mappings: extra fields beside the mapped ones
//! (e.g. `editor.Name.extra`, `Transform2D.skew`, `Sprite2D.flip_x`)
//! are dropped; `editor.Visible`/`editor.Locked` are skipped
//! (editor-only UI state); a `Sprite2D.anchor` string with no known
//! offset-table entry degrades to `Center`; numbers pass through
//! `f32` in `Transform`/`Sprite` (precision loss beyond `f32`).
//! The Rust-source emitter (`bsn_codegen`) is a *separate*, more
//! lossy path: it drops unknown types and nested fields with
//! warnings and ignores `NodeKind`/`extension_data`. Both emitters
//! share the typed interpretation of the mapped `editor.*` types
//! (`project_bsn_component`, TASK-705) but keep their own formatting,
//! supported subset and warnings.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::dynamic_scene::anchor_str_to_normalized_offset;
use crate::scene_asset::{RelationshipKind, SceneAssetDocument, SceneAssetLocalId};

/// A relationship edge in the BSN IR graph: identifies a target node
/// and the kind of edge (e.g., "child", "reference").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BsnIrRelationship {
    pub kind: String,
    pub target_identifier: String,
}

/// One node in the BSN IR tree: a stable identifier, a flat map of
/// Hito 4 Order 7 (`scene-component-authoring`): discriminator for a BSN node.
///
/// `Plain` is the default (a regular entity with components). `SceneComponent`
/// indicates the node is the materialized instance of a `SceneComponent`
/// schema (Bevy 0.19 `#[derive(SceneComponent)]`); `type_id` is the
/// schema's `type_id` (e.g. `game.Enemy`).
///
/// When emitting, the codegen produces `@type_id { ... }` for `SceneComponent`
/// and plain `identifier { ... }` for `Plain`. When importing, the
/// `bsn!`-style `@` prefix is parsed into this variant.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    #[default]
    Plain,
    SceneComponent(crate::schema::ComponentTypeId),
}

/// component type_id → component values, child nodes (nested), and
/// outgoing relationship edges.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BsnIrNode {
    pub identifier: String,
    pub components: BTreeMap<crate::schema::ComponentTypeId, serde_json::Value>,
    pub children: Vec<BsnIrNode>,
    pub relationships: Vec<BsnIrRelationship>,
    /// Hito 4 Order 7: discriminator. `Plain` (default) for regular entities,
    /// `SceneComponent(type_id)` for materialized SceneComponent instances.
    #[serde(default)]
    pub kind: NodeKind,
    /// Unknown editor fields of the source entity (ADR-0046 rule 2),
    /// carried opaquely through IR and `.bsn` text (TASK-37).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extension_data: BTreeMap<String, serde_json::Value>,
}

impl Default for BsnIrNode {
    fn default() -> Self {
        Self {
            identifier: String::new(),
            components: BTreeMap::new(),
            children: Vec::new(),
            relationships: Vec::new(),
            kind: NodeKind::default(),
            extension_data: BTreeMap::new(),
        }
    }
}

/// The kind of mutation a `BsnPatch` represents on the target node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BsnPatchOp {
    Replace,
    AddChild,
    RemoveChild,
    #[serde(rename = "custom")]
    Custom(String),
}

/// A pending mutation against a BSN IR node. Identified by the target
/// node's identifier; carries the operation and the new value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BsnPatch {
    pub target_identifier: String,
    pub op: BsnPatchOp,
    pub value: serde_json::Value,
}

/// Lossy semantic projection of a SceneAssetDocument (ADR-0005 §7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BsnIr {
    pub scene_root: BsnIrNode,
    pub asset_refs: Vec<String>,
    pub patches: Vec<BsnPatch>,
    /// Unknown editor fields of the source document (ADR-0046 rule 2),
    /// carried opaquely through IR and `.bsn` text (TASK-37).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extension_data: BTreeMap<String, serde_json::Value>,
}

/// Typed reading of a `editor.Transform2D` component's values, with the
/// historical defaults (translation/rotation `0.0`, scale `1.0`) applied
/// when a field is missing or not a number. Shared by both BSN emitters
/// (TASK-705); each emitter keeps its own text formatting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform2DProjection {
    pub translation_x: f32,
    pub translation_y: f32,
    pub rotation: f32,
    pub scale_x: f32,
    pub scale_y: f32,
}

/// Typed reading of an `editor.Sprite2D` component's values, with the
/// historical defaults (empty asset, opaque white, `Center` anchor)
/// applied when a field is missing or mistyped. `anchor_offset` is the
/// normalized offset for `anchor` (`(0.0, 0.0)` = center).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprite2DProjection<'a> {
    pub asset: &'a str,
    pub color_r: f32,
    pub color_g: f32,
    pub color_b: f32,
    pub color_a: f32,
    pub anchor: &'a str,
    pub anchor_offset: (f32, f32),
}

/// Shared typed interpretation of one component (TASK-705): classifies
/// the `type_id` and, for the mapped `editor.*` types, reads their
/// fields once. Emitters keep their own formatting and loss policy:
/// the `.bsn` text emitter passes `Other` through opaquely, while the
/// Rust-source emitter restricts `Other` to its `game.*` subset and
/// warns on the rest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BsnComponentProjection<'a> {
    /// `editor.Visible` / `editor.Locked`: editor-only UI state,
    /// silently skipped by every emitter.
    EditorOnly,
    /// `editor.Name`: the `name` field (empty when absent/non-string).
    Name(&'a str),
    /// `editor.Transform2D` with defaults applied.
    Transform2D(Transform2DProjection),
    /// `editor.Sprite2D` with defaults applied.
    Sprite2D(Sprite2DProjection<'a>),
    /// Any other type, including `game.*`: the emitter decides.
    Other(&'a str),
}

fn component_field_f32(values: &serde_json::Value, field: &str, default: f32) -> f32 {
    values
        .get(field)
        .and_then(|v| v.as_f64())
        .map(|v| v as f32)
        .unwrap_or(default)
}

fn nested_field_f32(values: &serde_json::Value, parent: &str, field: &str, default: f32) -> f32 {
    values
        .get(parent)
        .and_then(|p| p.get(field))
        .and_then(|v| v.as_f64())
        .map(|v| v as f32)
        .unwrap_or(default)
}

/// Interpret one component's `values` under its `type_id` (TASK-705).
/// This is the single reading of the mapped `editor.*` fields shared
/// by `bsn_export` (`.bsn` text) and `bsn_codegen` (Rust source);
/// neither emitter re-reads the JSON fields itself.
pub fn project_bsn_component<'a>(
    type_id: &'a str,
    values: &'a serde_json::Value,
) -> BsnComponentProjection<'a> {
    match type_id {
        "editor.Visible" | "editor.Locked" => BsnComponentProjection::EditorOnly,
        "editor.Name" => {
            BsnComponentProjection::Name(values.get("name").and_then(|v| v.as_str()).unwrap_or(""))
        }
        "editor.Transform2D" => BsnComponentProjection::Transform2D(Transform2DProjection {
            translation_x: nested_field_f32(values, "translation", "x", 0.0),
            translation_y: nested_field_f32(values, "translation", "y", 0.0),
            rotation: component_field_f32(values, "rotation", 0.0),
            scale_x: nested_field_f32(values, "scale", "x", 1.0),
            scale_y: nested_field_f32(values, "scale", "y", 1.0),
        }),
        "editor.Sprite2D" => {
            let anchor = values
                .get("anchor")
                .and_then(|v| v.as_str())
                .unwrap_or("Center");
            BsnComponentProjection::Sprite2D(Sprite2DProjection {
                asset: values.get("asset").and_then(|v| v.as_str()).unwrap_or(""),
                color_r: nested_field_f32(values, "color", "r", 1.0),
                color_g: nested_field_f32(values, "color", "g", 1.0),
                color_b: nested_field_f32(values, "color", "b", 1.0),
                color_a: nested_field_f32(values, "color", "a", 1.0),
                anchor,
                anchor_offset: anchor_str_to_normalized_offset(anchor),
            })
        }
        other => BsnComponentProjection::Other(other),
    }
}

/// Editor source-of-truth → BSN semantic projection (lossy; see the
/// module-level conversion map for the exact preserved/dropped fields).
/// Root = first entity; the tree is built recursively (any depth) from
/// `RelationshipKind::Child` edges. Entities unreachable from the root
/// via `Child` edges, `Custom` relationships and their `field_path`,
/// `metadata`, `exposed_properties`, `layers`, `asset_id`, `role` and
/// `version` are dropped. `patches` is always empty here (overrides
/// live on `SceneInstance`, not on the document).
pub fn bsn_ir_from_scene_asset(doc: &SceneAssetDocument) -> BsnIr {
    use std::collections::{HashMap, HashSet};

    use crate::scene_asset::SceneAssetEntity;

    let by_id: HashMap<&SceneAssetLocalId, &SceneAssetEntity> =
        doc.entities.iter().map(|e| (&e.local_id, e)).collect();

    fn build_node(
        entity: &SceneAssetEntity,
        doc: &SceneAssetDocument,
        by_id: &HashMap<&SceneAssetLocalId, &SceneAssetEntity>,
        visited: &mut HashSet<SceneAssetLocalId>,
    ) -> BsnIrNode {
        visited.insert(entity.local_id.clone());

        let mut children: Vec<BsnIrNode> = Vec::new();
        let mut relationships: Vec<BsnIrRelationship> = Vec::new();
        for rel in doc.relationships.iter().filter(|r| {
            r.from_local_id == entity.local_id && matches!(r.kind, RelationshipKind::Child)
        }) {
            if visited.contains(&rel.to_local_id) {
                continue; // cycle/duplicate guard: first visit wins
            }
            let Some(child_entity) = by_id.get(&rel.to_local_id) else {
                continue; // dangling edge: target entity does not exist
            };
            relationships.push(BsnIrRelationship {
                kind: "child".to_string(),
                target_identifier: rel.to_local_id.0.clone(),
            });
            children.push(build_node(child_entity, doc, by_id, visited));
        }

        BsnIrNode {
            identifier: entity.local_id.0.clone(),
            // Duplicate type_id on one entity: last occurrence wins.
            components: entity
                .components
                .iter()
                .map(|c| (c.type_id.clone(), c.values.clone()))
                .collect(),
            children,
            relationships,
            kind: NodeKind::default(),
            extension_data: entity.extension_data.clone(),
        }
    }

    let scene_root = match doc.entities.first() {
        Some(root_entity) => {
            let mut visited = HashSet::new();
            build_node(root_entity, doc, &by_id, &mut visited)
        }
        None => BsnIrNode {
            identifier: "empty".to_string(),
            ..Default::default()
        },
    };

    let asset_refs = if doc.logical_path.is_empty() {
        Vec::new()
    } else {
        vec![doc.logical_path.clone()]
    };

    BsnIr {
        scene_root,
        asset_refs,
        patches: Vec::new(),
        extension_data: doc.extension_data.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_classifies_editor_only_and_other() {
        let v = serde_json::json!({});
        assert_eq!(
            project_bsn_component("editor.Visible", &v),
            BsnComponentProjection::EditorOnly
        );
        assert_eq!(
            project_bsn_component("editor.Locked", &v),
            BsnComponentProjection::EditorOnly
        );
        assert_eq!(
            project_bsn_component("game.Enemy", &v),
            BsnComponentProjection::Other("game.Enemy")
        );
        assert_eq!(
            project_bsn_component("editor.Unknown", &v),
            BsnComponentProjection::Other("editor.Unknown")
        );
    }

    #[test]
    fn projection_name_defaults_to_empty() {
        assert_eq!(
            project_bsn_component("editor.Name", &serde_json::json!({"name": "Hero"})),
            BsnComponentProjection::Name("Hero")
        );
        assert_eq!(
            project_bsn_component("editor.Name", &serde_json::json!({})),
            BsnComponentProjection::Name("")
        );
        assert_eq!(
            project_bsn_component("editor.Name", &serde_json::json!({"name": 3})),
            BsnComponentProjection::Name("")
        );
    }

    #[test]
    fn projection_transform_defaults_and_values() {
        // Missing fields keep the historical defaults (0 translation /
        // rotation, 1 scale) both emitters relied on before TASK-705.
        assert_eq!(
            project_bsn_component("editor.Transform2D", &serde_json::json!({})),
            BsnComponentProjection::Transform2D(Transform2DProjection {
                translation_x: 0.0,
                translation_y: 0.0,
                rotation: 0.0,
                scale_x: 1.0,
                scale_y: 1.0,
            })
        );
        assert_eq!(
            project_bsn_component(
                "editor.Transform2D",
                &serde_json::json!({
                    "translation": {"x": 2.5, "y": -1},
                    "rotation": 0.5,
                    "scale": {"x": 2}
                })
            ),
            BsnComponentProjection::Transform2D(Transform2DProjection {
                translation_x: 2.5,
                translation_y: -1.0,
                rotation: 0.5,
                scale_x: 2.0,
                scale_y: 1.0,
            })
        );
    }

    #[test]
    fn projection_sprite_defaults_and_anchor() {
        assert_eq!(
            project_bsn_component("editor.Sprite2D", &serde_json::json!({})),
            BsnComponentProjection::Sprite2D(Sprite2DProjection {
                asset: "",
                color_r: 1.0,
                color_g: 1.0,
                color_b: 1.0,
                color_a: 1.0,
                anchor: "Center",
                anchor_offset: (0.0, 0.0),
            })
        );
        let sprite_values = serde_json::json!({
            "asset": "hero.png",
            "color": {"r": 0.25, "g": 0.5},
            "anchor": "BottomLeft"
        });
        let BsnComponentProjection::Sprite2D(s) =
            project_bsn_component("editor.Sprite2D", &sprite_values)
        else {
            panic!("expected Sprite2D projection");
        };
        assert_eq!(s.asset, "hero.png");
        assert_eq!(
            (s.color_r, s.color_g, s.color_b, s.color_a),
            (0.25, 0.5, 1.0, 1.0)
        );
        assert_eq!(s.anchor_offset, (-0.5, -0.5));
    }
}
