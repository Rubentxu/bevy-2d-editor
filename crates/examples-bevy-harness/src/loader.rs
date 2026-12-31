//! Translation layer: `editor_model::SceneAssetDocument` → Bevy `World`.
//!
//! Reads the editor's authoring JSON and spawns Bevy entities with
//! the harness's component shells. Translation rules live here so
//! the harness's public API stays small (`spawn_scene_asset`,
//! `spawn_main_scene`).

use bevy::prelude::*;
use editor_model::scene_asset::SceneAssetDocument;
use serde_json::Value;

use crate::components::{
    EditorSpriteAsset, EnemyDirection, EnemyOrigin, EnemyPatrol, Goal, Hazard, Pickup,
    PlayerController, Visible,
};
use gameplay_runtime::components::{
    PlatformBody, PlatformCollider, PlatformProfile, is_enemy_entity_name, is_goal_entity_name,
    is_hazard_entity_name, is_pickup_entity_name, parse_enemy_patrol, parse_platform_collider,
    parse_platform_profile, parse_player_controller,
};

/// Result of translating one scene asset into a Bevy world.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SpawnReport {
    /// Number of entities spawned from `doc.entities`.
    pub entity_count: usize,
    /// Number of components skipped because no harness translation
    /// exists for the `type_id`. Useful for the integration test.
    pub skipped_component_count: usize,
    /// The `type_id` of every skipped component, in encounter order
    /// (TASK-64 AC3 instantiation-side diagnostic: unsupported shapes
    /// are reported explicitly instead of failing silently, without
    /// requiring the whole domain to migrate to the supported subset).
    pub skipped_type_ids: Vec<editor_model::schema::ComponentTypeId>,
}

/// Spawn every entity from `doc` into `world` and return a spawn report.
///
/// Translation rules (per `ComponentInstance.type_id`):
/// - `editor.Name` → Bevy `Name` component.
/// - `editor.Transform2D` → Bevy `Transform` component.
/// - `editor.Sprite2D` → Bevy `Sprite` component + `EditorSpriteAsset`
///   for the image path (the harness does not load image data) +
///   `Anchor` from the authored `anchor` string (TASK-198: mirrors the
///   preview/BSN mapping so loader, preview and export construction
///   place the quad identically; unknown/absent stays the default
///   center anchor).
/// - `editor.Visible` → harness `Visible(bool)` component.
/// - `game.PlayerController` → harness `PlayerController`.
/// - `game.EnemyPatrol` → harness `EnemyPatrol`.
/// - `game.PlatformProfile` → shared `PlatformProfile` +
///   `PlatformBody` (TASK-578 optative gravity/landing profile).
/// - `game.PlatformCollider` → shared `PlatformCollider`
///   (explicit world-unit half extents + anchor offset).
/// - Name-implied runtime markers (TASK-203): `"Pickup"` → `Pickup`,
///   `"Hazard*"` → `Hazard`, `"Goal"` → `Goal`, `"Enemy"` →
///   `EnemyDirection` + `EnemyOrigin(spawn_x)` for the
///   spawn-relative patrol bounds.
/// - Anything else → skipped, counted in `skipped_component_count`
///   and listed in `skipped_type_ids` (explicit diagnostic).
///
/// Note: this JSON route spawns entities flat; `Child` relationships
/// are not traversed here. Nested descendants are instantiated via
/// the generated-BSN route (`bsn_generated`), which emits `Children`.
pub fn spawn_scene_asset(world: &mut World, doc: &SceneAssetDocument) -> SpawnReport {
    spawn_scene_asset_observed(world, doc, |_| {})
}

/// Observe actual ECS identities in document order, without guessing by
/// name and position (both can coincide for multiple sprites).
pub fn spawn_scene_asset_observed(
    world: &mut World,
    doc: &SceneAssetDocument,
    mut spawned: impl FnMut(Entity),
) -> SpawnReport {
    let mut report = SpawnReport::default();
    for entity in &doc.entities {
        let mut bundle = SpawnFromDoc::default();
        for comp in &entity.components {
            match comp.type_id.as_str() {
                "editor.Name" => bundle.name = parse_name(&comp.values),
                "editor.Transform2D" => bundle.transform = parse_transform(&comp.values),
                "editor.Sprite2D" => {
                    bundle.sprite = parse_sprite(&comp.values);
                    bundle.anchor = parse_anchor(&comp.values);
                    if let Some(path) = comp.values.get("asset").and_then(Value::as_str) {
                        bundle.asset = Some(EditorSpriteAsset(path.to_string()));
                    }
                }
                "editor.Visible" => {
                    if let Some(v) = comp.values.get("visible").and_then(Value::as_bool) {
                        bundle.visible = Some(Visible(v));
                    }
                }
                // Field extraction + schema defaults come from the
                // shared runtime (TASK-190): the preview spawners and
                // the export profile parse the same fields the same
                // way, so there is one definition of the translation.
                "game.PlayerController" => {
                    bundle.player = Some(parse_player_controller(&comp.values));
                }
                "game.EnemyPatrol" => {
                    bundle.enemy = Some(parse_enemy_patrol(&comp.values));
                }
                // TASK-578: optative platformer profile — presence
                // opts the actor into the shared gravity/landing
                // integrator; legacy scenes never author these and
                // keep the legacy impulse profile unchanged.
                "game.PlatformProfile" => {
                    bundle.platform_profile = Some(parse_platform_profile(&comp.values));
                }
                "game.PlatformCollider" => {
                    bundle.platform_collider = Some(parse_platform_collider(&comp.values));
                }
                _ => {
                    report.skipped_component_count += 1;
                    report.skipped_type_ids.push(comp.type_id.clone());
                }
            }
        }
        spawned(bundle.spawn_into(world, &entity.name));
        report.entity_count += 1;
    }
    report
}

/// Convert a committed *editor scene* JSON document
/// (`{ "scene_id": ..., "name": ..., "entities": [{ "id", "name",
/// "components": [...] }] }`, the shape `editor-scene-cli` /
/// `build_game.py` write) into the [`SceneAssetDocument`] the loader
/// spawns (TASK-203). This is the flat conversion the SDK server's
/// `runtime.launch` and the `play-scene` binary perform: tile
/// layers are dropped (DEFECTS.md D4 — the loader spawns entities
/// only). Panics on malformed input, like the test-side conversion
/// it replaces as the product path.
pub fn scene_asset_from_editor_scene_json(doc: &Value, logical_path: &str) -> SceneAssetDocument {
    use editor_model::scene_asset::{SceneAssetEntity, SceneAssetRole};
    let entities = doc["entities"]
        .as_array()
        .expect("scene entities array")
        .iter()
        .map(|e| {
            let components = e["components"]
                .as_array()
                .expect("entity components array")
                .iter()
                .map(|c| {
                    serde_json::from_value::<editor_model::component::ComponentInstance>(c.clone())
                        .expect("component instance parses")
                })
                .collect();
            SceneAssetEntity {
                local_id: editor_model::ids::SceneAssetLocalId::new(
                    e["id"].as_str().expect("entity id").to_string(),
                ),
                local_path: e["id"].as_str().expect("entity id").to_string(),
                name: e["name"].as_str().expect("entity name").to_string(),
                components,
                extension_data: Default::default(),
            }
        })
        .collect();
    let mut extension_data = std::collections::BTreeMap::new();
    let key = editor_model::animation_clip::ANIMATION_CLIPS_KEY;
    if let Some(clips) = doc.get(key) {
        extension_data.insert(key.to_string(), clips.clone());
    }
    SceneAssetDocument {
        asset_id: doc["scene_id"].as_str().expect("scene id").to_string(),
        logical_path: logical_path.to_string(),
        role: SceneAssetRole::Level,
        version: 1,
        entities,
        relationships: Vec::new(),
        exposed_properties: Vec::new(),
        metadata: Default::default(),
        layers: Vec::new(),
        extension_data,
    }
}

/// Helper bundle used internally to compose an entity before flushing
/// to the world. `Default::default()` initialises every field with a
/// harmless placeholder so partial JSON can still spawn an entity.
#[derive(Default)]
struct SpawnFromDoc {
    name: Option<Name>,
    transform: Option<Transform>,
    sprite: Option<Sprite>,
    anchor: Option<bevy::sprite::Anchor>,
    asset: Option<EditorSpriteAsset>,
    visible: Option<Visible>,
    player: Option<PlayerController>,
    enemy: Option<EnemyPatrol>,
    platform_profile: Option<PlatformProfile>,
    platform_collider: Option<PlatformCollider>,
}

impl SpawnFromDoc {
    fn spawn_into(self, world: &mut World, fallback_name: &str) -> Entity {
        let name = self
            .name
            .unwrap_or_else(|| Name::new(fallback_name.to_string()));
        let transform = self.transform.unwrap_or_default();
        let spawn_x = transform.translation.x;
        let mut entity = world.spawn((name.clone(), transform));
        if let Some(sprite) = self.sprite {
            entity.insert(sprite);
        }
        if let Some(anchor) = self.anchor {
            entity.insert(anchor);
        }
        if let Some(asset) = self.asset {
            entity.insert(asset);
        }
        if let Some(visible) = self.visible {
            entity.insert(visible);
        }
        if let Some(player) = self.player {
            entity.insert(player);
        }
        if let Some(enemy) = self.enemy {
            entity.insert(enemy);
        }
        if let Some(profile) = self.platform_profile {
            entity.insert(profile);
            entity.insert(PlatformBody {
                grounded: true,
                ..PlatformBody::default()
            });
        }
        if let Some(collider) = self.platform_collider {
            entity.insert(collider);
        }
        // Marker name rules come from the shared runtime (TASK-190):
        // the same predicates seed the preview spawns and the export
        // profile, so every construction attaches the same markers.
        if is_pickup_entity_name(name.as_str()) {
            entity.insert(Pickup);
        }
        if is_hazard_entity_name(name.as_str()) {
            entity.insert(Hazard);
        }
        if is_goal_entity_name(name.as_str()) {
            entity.insert(Goal);
        }
        if is_enemy_entity_name(name.as_str()) {
            entity.insert(EnemyDirection::default());
            // TASK-203: patrol bounds are spawn-relative; seed the
            // origin from this entity's spawn transform.
            entity.insert(EnemyOrigin(spawn_x));
        }
        entity.id()
    }
}

fn parse_name(values: &Value) -> Option<Name> {
    values
        .get("name")
        .and_then(Value::as_str)
        .map(|s| Name::new(s.to_string()))
}

fn parse_transform(values: &Value) -> Option<Transform> {
    let translation = values
        .get("translation")
        .map(|t| {
            let x = t.get("x").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let y = t.get("y").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            Vec3::new(x, y, 0.0)
        })
        .unwrap_or(Vec3::ZERO);
    let rotation_z = values
        .get("rotation")
        .and_then(Value::as_f64)
        .unwrap_or(0.0) as f32;
    let scale = values
        .get("scale")
        .map(|s| {
            let x = s.get("x").and_then(Value::as_f64).unwrap_or(1.0) as f32;
            let y = s.get("y").and_then(Value::as_f64).unwrap_or(1.0) as f32;
            Vec3::new(x, y, 1.0)
        })
        .unwrap_or(Vec3::ONE);
    Some(Transform {
        translation,
        rotation: Quat::from_rotation_z(rotation_z),
        scale,
    })
}

/// Map the authored `anchor` string to Bevy's `Anchor` (TASK-198).
/// Same nine names and normalized offsets as the preview/export
/// mapping (`editor-bevy` `anchor_str_to_normalized_offset`); the
/// harness cannot depend on `editor-bevy`, so the table is mirrored
/// here. Absent/unknown returns `None` (Bevy's required `Anchor`
/// component then defaults to center, as before TASK-198).
fn parse_anchor(values: &Value) -> Option<bevy::sprite::Anchor> {
    let (x, y) = match values.get("anchor").and_then(Value::as_str)? {
        "Center" => (0.0, 0.0),
        "TopLeft" => (-0.5, 0.5),
        "TopCenter" => (0.0, 0.5),
        "TopRight" => (0.5, 0.5),
        "CenterLeft" => (-0.5, 0.0),
        "CenterRight" => (0.5, 0.0),
        "BottomLeft" => (-0.5, -0.5),
        "BottomCenter" => (0.0, -0.5),
        "BottomRight" => (0.5, -0.5),
        _ => return None,
    };
    Some(bevy::sprite::Anchor(Vec2::new(x, y)))
}

fn parse_sprite(values: &Value) -> Option<Sprite> {
    let color = values.get("color").map(|c| {
        let r = c.get("r").and_then(Value::as_f64).unwrap_or(1.0) as f32;
        let g = c.get("g").and_then(Value::as_f64).unwrap_or(1.0) as f32;
        let b = c.get("b").and_then(Value::as_f64).unwrap_or(1.0) as f32;
        let a = c.get("a").and_then(Value::as_f64).unwrap_or(1.0) as f32;
        Color::srgba(r, g, b, a)
    })?;
    Some(Sprite {
        color,
        ..Sprite::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values() -> &'static str {
        r#"{
            "type_id": "editor.Name",
            "values": { "name": "Test" }
        }"#
    }

    #[test]
    fn parse_name_uses_values_field() {
        let ci: editor_model::component::ComponentInstance =
            serde_json::from_str(values()).unwrap();
        let name = parse_name(&ci.values);
        assert_eq!(name.unwrap().as_str(), "Test");
    }

    #[test]
    fn parse_transform_defaults_identity() {
        let v = serde_json::json!({});
        let t = parse_transform(&v).unwrap();
        assert_eq!(t.translation, Vec3::ZERO);
        assert_eq!(t.scale, Vec3::ONE);
    }

    /// TASK-64 AC3 (instantiation side): components without harness
    /// translation are listed by `type_id` in the spawn report.
    #[test]
    fn spawn_report_lists_skipped_type_ids() {
        let doc: SceneAssetDocument = serde_json::from_str(
            r#"{
                "asset_id": "a",
                "logical_path": "x/y",
                "role": "actor",
                "version": 1,
                "metadata": {},
                "entities": [{
                    "local_id": "e1",
                    "local_path": "root",
                    "name": "E",
                    "components": [
                        {"type_id": "editor.Name", "values": {"name": "E"}},
                        {"type_id": "mystery.Bar", "values": {"baz": 1}}
                    ],
                    "extension_data": {}
                }],
                "relationships": [],
                "exposed_properties": [],
                "extension_data": {}
            }"#,
        )
        .unwrap();

        let mut world = World::new();
        let report = spawn_scene_asset(&mut world, &doc);
        assert_eq!(report.entity_count, 1);
        assert_eq!(report.skipped_component_count, 1);
        assert_eq!(report.skipped_type_ids, vec![editor_model::schema::ComponentTypeId::new("mystery.Bar")]);
    }

    /// TASK-198: the authored `anchor` string reaches the spawned
    /// entity as Bevy's `Anchor`, matching the preview/BSN mapping.
    #[test]
    fn spawn_translates_sprite_anchor() {
        let doc: SceneAssetDocument = serde_json::from_str(
            r#"{
                "asset_id": "a",
                "logical_path": "x/y",
                "role": "actor",
                "version": 1,
                "metadata": {},
                "entities": [{
                    "local_id": "e1",
                    "local_path": "root",
                    "name": "E",
                    "components": [
                        {"type_id": "editor.Name", "values": {"name": "E"}},
                        {"type_id": "editor.Sprite2D", "values": {
                            "asset": "",
                            "color": {"r": 1.0, "g": 0.0, "b": 0.0, "a": 1.0},
                            "anchor": "BottomCenter"
                        }}
                    ],
                    "extension_data": {}
                }],
                "relationships": [],
                "exposed_properties": [],
                "extension_data": {}
            }"#,
        )
        .unwrap();

        let mut world = World::new();
        spawn_scene_asset(&mut world, &doc);
        let entity = world
            .iter_entities()
            .find_map(|e| {
                let e = e.id();
                (world.get::<Name>(e).map(|n| n.as_str()) == Some("E")).then_some(e)
            })
            .expect("entity spawned");
        let anchor = world
            .get::<bevy::sprite::Anchor>(entity)
            .expect("authored anchor must spawn an Anchor component");
        assert_eq!((anchor.x, anchor.y), (0.0, -0.5));
    }
}
