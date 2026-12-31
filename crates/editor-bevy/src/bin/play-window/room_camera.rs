//! Frame small, complete textured rooms in both the editor and its player.
//! Do not resize the view as actors move or pickups disappear.
use super::{PlayerController, PrimaryWindow};
use bevy::prelude::*;
use bevy::sprite::Anchor;
use editor_bevy::PlayMode;
use editor_bevy::visual_interpolation::VisualInterpolationState;

#[derive(Resource)]
pub(super) struct RoomBounds(Rect);

pub(super) fn capture(world: &mut World, entities: &[Entity]) {
    let images = world.resource::<Assets<Image>>();
    let mut bounds = Rect::EMPTY;
    let mut textured = false;
    for &id in entities {
        let (Some(transform), Some(sprite)) = (world.get::<Transform>(id), world.get::<Sprite>(id))
        else {
            continue;
        };
        let image = images.get(&sprite.image);
        textured |= sprite.image.id() != bevy::asset::AssetId::default() && image.is_some();
        let size = sprite
            .custom_size
            .or_else(|| sprite.rect.map(|r| r.size()))
            .or_else(|| image.map(|i| i.size().as_vec2()))
            .unwrap_or(Vec2::splat(100.0));
        let anchor = world.get::<Anchor>(id).copied().unwrap_or_default().0;
        for corner in [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE] {
            let local = (corner - Vec2::splat(0.5) - anchor) * size;
            bounds = bounds.union_point(transform.transform_point(local.extend(0.0)).truncate());
        }
    }
    if textured && bounds.size().min_element() > 0.0 {
        world.insert_resource(RoomBounds(bounds));
    } else {
        world.remove_resource::<RoomBounds>();
    }
}

fn fit(bounds: Rect, size: Vec2, edit: bool) -> Option<(Vec2, f32)> {
    let available = size - Vec2::new(24.0, if edit { 176.0 } else { 24.0 });
    if available.min_element() <= 0.0 {
        return None;
    }
    let scale = (bounds.size() / available).max_element();
    (scale <= 1.0).then_some((bounds.center(), scale.max(0.25)))
}

type RoomCameras<'w, 's> = Query<
    'w,
    's,
    (&'static mut Transform, Option<&'static mut Projection>),
    (With<Camera2d>, Without<PlayerController>),
>;
type CameraTargets<'w, 's> =
    Query<'w, 's, (Entity, &'static Transform), (With<PlayerController>, Without<Camera2d>)>;

pub(super) fn follow_player_camera(
    visual: Option<Res<VisualInterpolationState>>,
    bounds: Option<Res<RoomBounds>>,
    mode: Option<Res<PlayMode>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut cameras: RoomCameras,
    players: CameraTargets,
) {
    let edit = mode.is_some_and(|m| *m == PlayMode::Edit);
    let framed = bounds.and_then(|b| fit(b.0, windows.single().ok()?.size(), edit));
    let fallback = if edit {
        Vec2::ZERO
    } else if let Ok((entity, player)) = players.single() {
        visual
            .and_then(|v| v.visual_position(entity))
            .unwrap_or(player.translation)
            .truncate()
    } else {
        Vec2::ZERO
    };
    let (center, scale) = framed.unwrap_or((fallback, 1.0));
    for (mut transform, mut projection) in &mut cameras {
        transform.translation = center.extend(0.0);
        if let Some(Projection::Orthographic(p)) = projection.as_deref_mut()
            && p.scale != scale
        {
            p.scale = scale;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_rooms_are_centered_and_large_maps_still_scroll() {
        let center = Vec2::new(37.0, -20.0);
        let room = Rect::from_center_size(center, Vec2::new(640.0, 384.0));
        let screen = Vec2::new(960.0, 640.0);
        for studio in [true, false] {
            let (target, scale) = fit(room, screen, studio).unwrap();
            assert_eq!(target, center);
            assert!(scale < 1.0);
            assert!(room.height() / scale <= if studio { 464.01 } else { 616.01 });
        }
        let wide = Rect::from_center_size(center, Vec2::new(4096.0, 800.0));
        assert!(fit(wide, screen, false).is_none());
    }
}

#[cfg(test)]
mod native_sprite_tests {
    use super::super::{
        SceneStableId, presentation_fixup, scene_asset_from_editor_scene_json, spawn_window_scene,
    };
    use super::*;
    use base64::Engine;
    use editor_application::adapters::filesystem::FilesystemProjectStore;
    use editor_bevy::preview_runtime::SpriteImageCache;
    use serde_json::json;
    use std::{fs, sync::Arc};

    #[test]
    fn png_and_atlas_survive_reentry_and_duplicate_names_without_affecting_fallback() {
        let path = std::env::temp_dir().join(format!(
            "bevy-native-sprite-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(path.join("resources")).unwrap();
        let png = base64::engine::general_purpose::STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAQAAAACCAYAAAB/qH1jAAAAFUlEQVR4nGP4z8DwHxkzQMB/GIMBAN5DCfe54cERAAAAAElFTkSuQmCC").unwrap();
        fs::write(path.join("resources/tile.png"), png).unwrap();
        editor_model::ports::register_project_store(Arc::new(
            FilesystemProjectStore::new(&path).unwrap(),
        ));
        let mut world = World::new();
        world.init_resource::<Assets<Image>>();
        let actor = |id: &str, asset: &str| {
            json!({
                "id":id,"name":"Twin","components":[
                    {"type_id":"editor.Transform2D","values":{"scale":{"x":2.0,"y":3.0}}},
                    {"type_id":"editor.Sprite2D","values":{"color":{"r":0.5,"g":0.75,"b":1.0,"a":1.0},"asset":asset}}
                ]
            })
        };
        let mut scene = json!({
            "scene_id":"room",
            "entities": [
                actor("frame", "tile.png"),
                actor("image", "tile.png"),
                actor("color", ""),
                actor("missing", "props/lamp.png")
            ],
            "animation_clips":[{"name":"idle","atlas":"tile.png","frames":[{"x":0,"y":0,"w":2,"h":2}],"frame_duration_ms":50,"loop":true}]
        });
        scene["entities"][0]["components"][1]["values"]["clip"] = json!("idle");
        let doc = scene_asset_from_editor_scene_json(&scene, "scenes/room.scene.json");
        for _ in 0..2 {
            spawn_window_scene(&mut world, &doc);
            presentation_fixup(&mut world, Some(&doc));
            let ids = world
                .query::<(Entity, &SceneStableId)>()
                .iter(&world)
                .map(|(id, k)| (k.0.clone(), id))
                .collect::<std::collections::BTreeMap<_, _>>();
            let frame = world.get::<Sprite>(ids["frame"]).unwrap();
            let image = world.get::<Sprite>(ids["image"]).unwrap();
            let color = world.get::<Sprite>(ids["color"]).unwrap();
            assert_eq!(frame.image.id(), image.image.id());
            assert_eq!(frame.rect.unwrap().size(), Vec2::splat(2.0));
            assert_eq!(
                world
                    .resource::<Assets<Image>>()
                    .get(&image.image)
                    .unwrap()
                    .size(),
                UVec2::new(4, 2)
            );
            assert_eq!(image.custom_size, None);
            assert_eq!(image.color, Color::srgba(0.5, 0.75, 1.0, 1.0));
            assert_eq!(
                world.get::<Transform>(ids["image"]).unwrap().scale,
                Vec3::new(2., 3., 1.)
            );
            assert_eq!(color.custom_size, Some(Vec2::new(200., 300.)));
            assert_eq!(world.resource::<SpriteImageCache>().resolved_count(), 1);
            let failures = world
                .resource::<editor_bevy::preview_runtime::SpriteDiagnostics>()
                .image_diagnostics();
            assert_eq!(failures.len(), 1);
            assert_eq!(failures[0].asset, "props/lamp.png");
            assert_eq!(failures[0].entity, "missing");
            assert!(!failures[0].error.is_empty());
            let z = |key: &str| world.get::<Transform>(ids[key]).unwrap().translation.z;
            assert!(z("frame") > z("image") && z("image") > z("color"));
            for id in ids.into_values() {
                world.despawn(id);
            }
        }
        fs::remove_dir_all(path).unwrap();
    }
}
