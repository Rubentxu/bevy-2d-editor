//! Shared actor reading/projection (TASK-741).
//!
//! The read-only halves the play surfaces used to duplicate:
//! `play-window` and `play-scene` each carried their own copy of
//! the player-position read and its text projection, and the
//! Player window seeding and the playtest adapter each carried
//! their own copy of the authored name/translation pair, the
//! sprite-half sizing and the spawned-entity match by that pair.
//! This module is the single home of those reads; every caller
//! keeps its own writing (seeding, traces, exits) — nothing here
//! mutates a `World` or a document.
//!
//! The trace/RESULT line shapes are not here: they are script
//! playback observation and live in [`crate::play_script`]
//! (`format_trace_line`, `format_headless_result_line`). The
//! windowed close line (`play-window`'s `format_result_line`,
//! with campaign suffixes) is a different legitimate format and
//! is deliberately not unified with the headless one (TASK-741
//! AC3).

use std::collections::HashSet;

use bevy::prelude::{Entity, Name, Sprite, Transform, World};
use editor_model::scene_asset::SceneAssetEntity;
use gameplay_runtime::components::PlayerController;

/// Presentation quad edge (world units) behind the loader's
/// scale-only sprites — the same fallback the Player route's
/// seeding derives collider halves from.
pub const SPRITE_QUAD_SIZE: f32 = 100.0;

/// Live position of the player actor: the translation of the
/// first entity carrying `PlayerController`, in iteration
/// order. `None` when no player is spawned or the player has
/// no `Transform`.
pub fn player_position_in_world(world: &World) -> Option<(f32, f32)> {
    for entity in world.iter_entities() {
        let entity = entity.id();
        if world.get::<PlayerController>(entity).is_some() {
            return world
                .get::<Transform>(entity)
                .map(|t| (t.translation.x, t.translation.y));
        }
    }
    None
}

/// Text projection of [`player_position_in_world`]: `(x,y)` when
/// present, `none` when absent — byte-identical to the format
/// both play binaries always printed.
pub fn format_player_position(position: Option<(f32, f32)>) -> String {
    match position {
        Some((x, y)) => format!("({x},{y})"),
        None => "none".to_string(),
    }
}

/// The name and authored translation the harness loader spawns
/// for one document entity: the `editor.Name` value when authored
/// (else the document name, which is also the loader fallback),
/// and the `editor.Transform2D` translation (else origin, the
/// loader default). Both sides parse the same JSON numbers the
/// same way, so the pair matches the spawned entity exactly.
pub fn authored_name_and_pos(doc_entity: &SceneAssetEntity) -> (String, [f32; 2]) {
    let name = doc_entity
        .components
        .iter()
        .find(|c| c.type_id.as_str() == "editor.Name")
        .and_then(|c| c.values.get("name").and_then(|v| v.as_str()))
        .unwrap_or(doc_entity.name.as_str())
        .to_string();
    let mut pos = [0.0f32; 2];
    if let Some(values) = doc_entity
        .components
        .iter()
        .find(|c| c.type_id.as_str() == "editor.Transform2D")
        .map(|c| &c.values)
    {
        if let Some(translation) = values.get("translation") {
            pos[0] = translation.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            pos[1] = translation.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        }
    }
    (name, pos)
}

/// Half extents (world units) of one spawned entity's sprite
/// quad: the authored `custom_size` when present, else the
/// transform scale over the [`SPRITE_QUAD_SIZE`] fallback quad,
/// each axis clamped to at least 1.0.
pub fn seed_sprite_half(world: &World, entity: Entity) -> [f32; 2] {
    let scale = world
        .get::<Transform>(entity)
        .map(|t| t.scale.to_array())
        .unwrap_or([1.0, 1.0, 1.0]);
    let custom = world.get::<Sprite>(entity).and_then(|s| s.custom_size);
    let (w, h) = match custom {
        Some(size) => (size.x.abs(), size.y.abs()),
        None => (
            scale[0].abs() * SPRITE_QUAD_SIZE,
            scale[1].abs() * SPRITE_QUAD_SIZE,
        ),
    };
    [(w / 2.0).max(1.0), (h / 2.0).max(1.0)]
}

/// Find the spawned entity matching an authored identity pair
/// (see [`authored_name_and_pos`]): the first entity in
/// iteration order whose `Name` equals `name` and whose
/// `Transform` translation equals `pos`, skipping entities in
/// `used` (each spawned entity pairs at most once, in document
/// order — actors sharing name *and* position remain
/// indistinguishable in the spawned world).
pub fn find_spawned_entity(
    world: &World,
    name: &str,
    pos: [f32; 2],
    used: &HashSet<Entity>,
) -> Option<Entity> {
    world.iter_entities().find_map(|e| {
        let e = e.id();
        if used.contains(&e) {
            return None;
        }
        let named = world.get::<Name>(e).map(|n| n.as_str()) == Some(name);
        let placed = world
            .get::<Transform>(e)
            .map(|t| t.translation.x == pos[0] && t.translation.y == pos[1])
            .unwrap_or(false);
        (named && placed).then_some(e)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::prelude::Vec3;
    use editor_model::component::ComponentInstance;
    use editor_model::scene_asset::SceneAssetEntity;
    use editor_model::schema::ComponentTypeId;
    use serde_json::json;

    fn doc_entity(name: &str, components: Vec<ComponentInstance>) -> SceneAssetEntity {
        SceneAssetEntity {
            local_id: editor_model::ids::SceneAssetLocalId::new("test-entity"),
            local_path: name.to_string(),
            name: name.to_string(),
            components,
            extension_data: Default::default(),
        }
    }

    fn component(type_id: &str, values: serde_json::Value) -> ComponentInstance {
        ComponentInstance {
            type_id: ComponentTypeId::new(type_id),
            values,
        }
    }

    #[test]
    fn authored_pair_absent_components_fall_back_to_document_name_and_origin() {
        let entity = doc_entity("Ground", vec![]);
        assert_eq!(
            authored_name_and_pos(&entity),
            ("Ground".to_string(), [0.0, 0.0])
        );
    }

    #[test]
    fn authored_pair_custom_name_and_translation_win() {
        let entity = doc_entity(
            "DocName",
            vec![
                component("editor.Name", json!({ "name": "Hero" })),
                component(
                    "editor.Transform2D",
                    json!({ "translation": { "x": 12.5, "y": -40.0 } }),
                ),
            ],
        );
        assert_eq!(
            authored_name_and_pos(&entity),
            ("Hero".to_string(), [12.5, -40.0])
        );
    }

    #[test]
    fn authored_pair_missing_keys_fall_back_per_field() {
        // editor.Name without a `name` key (or a non-string one)
        // reads as the document name; a translation without `y`
        // (or with a non-number `x`) reads that axis as 0.0.
        let entity = doc_entity(
            "DocName",
            vec![
                component("editor.Name", json!({})),
                component("editor.Transform2D", json!({ "translation": { "x": 7.0 } })),
            ],
        );
        assert_eq!(
            authored_name_and_pos(&entity),
            ("DocName".to_string(), [7.0, 0.0])
        );
        let entity = doc_entity(
            "DocName",
            vec![
                component("editor.Name", json!({ "name": 42 })),
                component(
                    "editor.Transform2D",
                    json!({ "translation": { "x": "east", "y": 3.0 } }),
                ),
            ],
        );
        assert_eq!(
            authored_name_and_pos(&entity),
            ("DocName".to_string(), [0.0, 3.0])
        );
    }

    #[test]
    fn authored_pair_without_translation_reads_origin() {
        let entity = doc_entity(
            "DocName",
            vec![component("editor.Transform2D", json!({ "rotation": 1.0 }))],
        );
        assert_eq!(
            authored_name_and_pos(&entity),
            ("DocName".to_string(), [0.0, 0.0])
        );
    }

    #[test]
    fn player_position_projection_formats_present_and_absent() {
        assert_eq!(format_player_position(Some((1.5, -2.0))), "(1.5,-2)");
        assert_eq!(format_player_position(None), "none");
    }

    #[test]
    fn player_position_absent_player_or_transform_reads_none() {
        let mut world = World::new();
        assert_eq!(player_position_in_world(&world), None);
        // Player without a Transform: absent, exactly as before.
        let player = world.spawn(PlayerController::default()).id();
        assert_eq!(player_position_in_world(&world), None);
        world
            .entity_mut(player)
            .insert(Transform::from_translation(bevy::prelude::Vec3::new(
                9.0, -3.0, 0.0,
            )));
        assert_eq!(player_position_in_world(&world), Some((9.0, -3.0)));
    }

    #[test]
    fn seed_sprite_half_custom_size_scale_and_absent_fixtures() {
        let mut world = World::new();
        // Custom size wins over scale (absolutes, halved).
        let custom = world
            .spawn((
                Transform::from_scale(Vec3::new(4.0, 4.0, 1.0)),
                Sprite {
                    custom_size: Some(bevy::prelude::Vec2::new(-10.0, 20.0)),
                    ..Default::default()
                },
            ))
            .id();
        assert_eq!(seed_sprite_half(&world, custom), [5.0, 10.0]);
        // No custom size: scale over the 100-unit fallback quad.
        let scaled = world
            .spawn(Transform::from_scale(Vec3::new(2.0, 3.0, 1.0)))
            .id();
        assert_eq!(seed_sprite_half(&world, scaled), [100.0, 150.0]);
        // Neither Transform nor Sprite: unit defaults, clamped.
        let bare = world.spawn_empty().id();
        assert_eq!(seed_sprite_half(&world, bare), [50.0, 50.0]);
    }

    #[test]
    fn find_spawned_entity_matches_pair_and_consumes_once() {
        let mut world = World::new();
        let at_origin = world
            .spawn((
                Name::new("Twin"),
                Transform::from_translation(Vec3::new(0.0, 0.0, 0.0)),
            ))
            .id();
        let east = world
            .spawn((
                Name::new("Twin"),
                Transform::from_translation(Vec3::new(10.0, 0.0, 0.0)),
            ))
            .id();
        let mut used = HashSet::new();
        assert_eq!(
            find_spawned_entity(&world, "Twin", [10.0, 0.0], &used),
            Some(east)
        );
        assert_eq!(
            find_spawned_entity(&world, "Twin", [0.0, 0.0], &used),
            Some(at_origin)
        );
        // Consumed entities never pair twice.
        used.insert(at_origin);
        assert_eq!(find_spawned_entity(&world, "Twin", [0.0, 0.0], &used), None);
        // Name and placement must both match.
        assert_eq!(
            find_spawned_entity(&world, "Other", [10.0, 0.0], &used),
            None
        );
        assert_eq!(
            find_spawned_entity(&world, "Twin", [10.0, 9.0], &used),
            None
        );
    }
}
