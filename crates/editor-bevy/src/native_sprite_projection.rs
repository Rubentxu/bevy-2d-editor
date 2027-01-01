//! Native scene projection. The harness owns gameplay components and anchor
//! parsing; image loading, texture sampling, clip posters and playback are
//! the same functions used by the browser's scene preview.
use bevy::prelude::*;
use editor_model::animation_clip::{ANIMATION_CLIPS_KEY, AnimationClip};
use editor_model::scene_asset::SceneAssetDocument;

use super::preview_animation::{
    advance_animation_clips, apply_clip_poster_frame, build_animation_binding,
    should_show_clip_poster,
};
use super::{
    AnimationPlayback, SceneStableId, SpriteDiagnostics, SpriteImageCache,
    build_sprite_from_values, sprite_depth,
};
use crate::PlayMode;

pub struct NativeSpritePlugin;

impl Plugin for NativeSpritePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SpriteImageCache>()
            .init_resource::<SpriteDiagnostics>()
            .init_resource::<AnimationPlayback>()
            .insert_resource(PlayMode::Playing)
            .add_systems(Update, advance_animation_clips);
    }
}

/// `entities` is the ordered output of the scene loader. Capture identity
/// directly, before archetype changes can reorder identical name/position pairs.
pub fn project_window_sprites(world: &mut World, doc: &SceneAssetDocument, entities: &[Entity]) {
    assert_eq!(doc.entities.len(), entities.len());
    // TASK-822/E3-01 (AC4): parse clips entry by entry so one
    // corrupt definition names its index instead of emptying the
    // whole list; sibling clips keep projecting.
    let clips: Vec<AnimationClip> = doc
        .extension_data
        .get(ANIMATION_CLIPS_KEY)
        .and_then(|value| value.as_array().cloned())
        .map(|entries| {
            entries
                .iter()
                .enumerate()
                .filter_map(|(index, entry)| {
                    match serde_json::from_value::<AnimationClip>(entry.clone()) {
                        Ok(clip) => Some(clip),
                        Err(error) => {
                            eprintln!(
                                "[editor-bevy] animation clip {ANIMATION_CLIPS_KEY}[{index}] ignored: {error}"
                            );
                            None
                        }
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    world.remove_resource::<AnimationPlayback>();
    world.init_resource::<AnimationPlayback>();
    world.init_resource::<SpriteImageCache>();
    world.init_resource::<SpriteDiagnostics>();
    world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
        world.resource_scope(|world, mut cache: Mut<SpriteImageCache>| {
            world.resource_scope(|world, mut diagnostics: Mut<SpriteDiagnostics>| {
                for (i, (source, &id)) in doc.entities.iter().zip(entities).enumerate() {
                    let mut entity = world.entity_mut(id);
                    let label = source.local_id.as_str();
                    entity.insert(SceneStableId(label.to_owned()));
                    let Some(component) = source
                        .components
                        .iter()
                        .find(|c| c.type_id.as_str() == "editor.Sprite2D")
                    else {
                        continue;
                    };
                    if let Some(mut transform) = entity.get_mut::<Transform>() {
                        transform.translation.z = sprite_depth(i, entities.len());
                    }
                    let values = &component.values;
                    // Keep the harness's untextured sizing path: it folds the
                    // 100-unit quad into the physics fallback exactly once.
                    if entity.contains::<Sprite>()
                        && values
                            .get("asset")
                            .and_then(|v| v.as_str())
                            .is_none_or(|a| a.trim().is_empty())
                        && values.get("clip").is_none()
                    {
                        continue;
                    }
                    let (mut sprite, _, _, _) = build_sprite_from_values(
                        values,
                        label,
                        &mut images,
                        &mut cache,
                        &mut diagnostics,
                    );
                    if let Some(binding) = build_animation_binding(values, &sprite, &clips, label) {
                        if should_show_clip_poster(&binding) {
                            apply_clip_poster_frame(
                                &mut sprite,
                                &binding,
                                &mut images,
                                &mut cache,
                                &mut diagnostics,
                                label,
                            );
                        }
                        entity.insert(binding);
                    }
                    entity.insert(sprite);
                }
            });
        });
    });
}
