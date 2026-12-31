//! ECS rebuild and entity spawn projection for Preview (TASK-742, R26-b27).
//!
//! Extracted from `preview_runtime` (R26-b27): the materialization
//! zone mixed ECS reconstruction with simulation and UI concerns —
//! `rebuild_preview_world` owns the dirty-gated respawn cycle, the
//! Scene Instance projection consumption and the per-rebuild
//! reconciliation, while `spawn_entity` / `spawn_preview_entity`
//! own the per-entity Commands construction for authored entities
//! and projected instance children.
//!
//! This private submodule — registered by `preview_runtime` via
//! `#[path]` so the crate root stays untouched — owns that
//! materialization; `preview_runtime` keeps registering
//! `rebuild_preview_world` in the same schedule positions, so
//! `preview_runtime::` paths, WASM contracts and system order are
//! unchanged. The World owns the spawned entities through
//! `Commands` (despawn-all-scene-entities first, authored entities
//! in document order, then projected instance children in
//! projection order — hierarchy/tags preserved verbatim).
//!
//! Existing seams are reused, not duplicated (TASK-742 AC3):
//! Scene Instance projection stays in `crate::instance_projection`
//! (`project_instances_with_diagnostics`, consumed here), Sprite2D
//! texture resolution stays in `preview_texture_resolution`
//! (TASK-657, reached through `build_sprite_from_values` in the
//! parent), and clip binding/poster capture stays in
//! `preview_animation` (TASK-738). Hot-reload draining stays in
//! the parent (`process_hot_reload_requests_system`, before this
//! rebuild); sprite-image invalidations are drained here through
//! the same world-owned `SpriteDiagnostics` slot.

use bevy::prelude::*;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

use crate::bevy_anchor::anchor_str_to_bevy_anchor;
use crate::bevy_logic_binding::LogicBinding;
use crate::document::{Entity, SceneDocument, StableId};
use crate::dynamic_scene::is_known_anchor_str;
use crate::instance_projection::PreviewEntity;
use crate::sprite_materials::{
    SpriteDissolveMaterial, SpriteFlashMaterial, attach_sprite_material,
};
use crate::{BevyEntity, SceneDocumentState, SceneEntity, SceneInstanceChild};
use editor_model::animation_clip::AnimationClip;
use editor_model::sprite_material::ParsedSpriteMaterial;
use gameplay_runtime::GameplayComponents;

use super::preview_animation::{
    SceneStableId, apply_clip_poster_frame, build_animation_binding, should_show_clip_poster,
};
use super::preview_texture_resolution::drain_sprite_image_invalidations;
use super::{
    EditorComponent, SpriteDiagnostics, SpriteImageCache, Velocity, build_sprite_from_values,
    live_sprite_image_assets,
};
use crate::document::ComponentInstance;

// ─────────────────────────────────────────────────────────────────────────────
// rebuild_preview_world + helpers (push_preview_inspector_state, spawn_*)
// ─────────────────────────────────────────────────────────────────────────────

/// Respawns scene entities when the SceneDocumentState dirty flag is set.
/// Triggered by `dispatch_command` setting DIRTY_FLAG via mark_dirty().
///
/// Design decision 3: Syncs SceneDocumentState.document from SCENE_DOC on every
/// dirty tick. This fixes both multi-scene switching AND pre-existing preview
/// staleness where entity edits never reached the canvas.
///
/// Design decision 7: Also projects Scene Instances via `project_instances`
/// and spawns them with `SceneEntity` + `SceneInstanceChild` tags.
pub(super) fn rebuild_preview_world(
    mut commands: Commands,
    mut state: ResMut<SceneDocumentState>,
    mut images: ResMut<Assets<Image>>,
    mut sprite_cache: ResMut<SpriteImageCache>,
    mut diagnostics: ResMut<SpriteDiagnostics>,
    // TASK-58: preset material assets. `Option` keeps apps that never
    // registered `SpriteMaterialPresetPlugin` alive (preset then diagnoses
    // instead of applying); the production preview always registers it.
    mut flash_materials: Option<ResMut<Assets<SpriteFlashMaterial>>>,
    mut dissolve_materials: Option<ResMut<Assets<SpriteDissolveMaterial>>>,
    scene_entities: Query<BevyEntity, With<SceneEntity>>,
) {
    // Check both the resource dirty flag and the cross-thread flag
    let external_dirty = crate::scene_session::is_dirty();
    if !state.dirty && !external_dirty {
        return;
    }

    // Sync document from `EditorSession.active_scene` (H2.3 — replaces the
    // SCENE_DOC thread_local). This ensures the preview reflects the
    // currently focused scene after a switch.
    if let Some(doc) = crate::scene_session::snapshot_active_doc() {
        state.document = doc;
    }

    // TASK-57: apply hot-reload sprite invalidations before spawning so
    // re-imported assets re-decode instead of serving stale handles.
    drain_sprite_image_invalidations(&mut images, &mut sprite_cache, &mut diagnostics);

    // TASK-58: material diagnostics describe the world being spawned now;
    // drop the previous rebuild's entries before re-recording.
    diagnostics.clear_material();
    // TASK-435: instance-projection diagnostics describe this rebuild
    // the same way; re-recorded from the projection below.
    diagnostics.clear_instance_projection();

    // Despawn existing scene entities (Camera2d survives)
    for entity in scene_entities.iter() {
        commands.entity(entity).despawn();
    }

    // TASK-59: scene clip definitions for spawn-time animation bindings.
    let clips = state.document.animation_clips();

    // Spawn authored entities from the document
    for (i, entity) in state.document.entities.iter().enumerate() {
        spawn_entity(
            &mut commands,
            entity,
            super::sprite_depth(i, state.document.entities.len()),
            &mut images,
            &mut sprite_cache,
            &mut diagnostics,
            flash_materials.as_deref_mut(),
            dissolve_materials.as_deref_mut(),
            &clips,
        );
    }

    // Project and spawn Scene Instances
    let resolver = |asset_ref: &crate::scene_asset::AssetReference| -> Option<crate::scene_asset::SceneAssetDocument> {
        crate::state::with_asset_body_cache(|cache| cache.get(asset_ref.as_str()).cloned())
    };
    let (projected, projection_diagnostics) =
        crate::instance_projection::project_instances_with_diagnostics(&state.document, &resolver);
    for diagnostic in &projection_diagnostics {
        diagnostics.record_instance_projection(diagnostic);
    }

    for (i, preview) in projected.iter().enumerate() {
        spawn_preview_entity(
            &mut commands,
            preview,
            1.0 + super::sprite_depth(i, projected.len()),
            &mut images,
            &mut sprite_cache,
            &mut diagnostics,
            flash_materials.as_deref_mut(),
            dissolve_materials.as_deref_mut(),
            &clips,
        );
    }

    // TASK-382: reconcile sprite-image diagnostics against the live
    // references of the world just spawned. Assets no longer referenced
    // by any authored/projected Sprite2D or scene clip atlas lose their
    // (phantom) diagnostics; still-referenced missing assets keep theirs.
    // Runs before `push_preview_inspector_state` refreshes warnings.
    let live_assets = live_sprite_image_assets(&state.document, &projected, &clips);
    diagnostics.prune_image(&live_assets);

    // runtime-preview-inspector: push mapping + provenance + bump rebuild_count
    push_preview_inspector_state(&state.document, &projected, &diagnostics);

    state.dirty = false;
    crate::scene_session::clear_dirty();
}

/// Update the runtime preview inspector thread-locals after a rebuild.
/// `projected` is the list returned by `project_instances` for the same doc.
fn push_preview_inspector_state(
    doc: &SceneDocument,
    projected: &[PreviewEntity],
    diagnostics: &SpriteDiagnostics,
) {
    use crate::preview_inspector::{
        PreviewMappingEntry, PreviewProvenance, set_mapping, set_provenance,
    };
    use std::collections::BTreeMap;

    let mut mapping: Vec<PreviewMappingEntry> = Vec::new();
    let mut provenance: BTreeMap<StableId, PreviewProvenance> = BTreeMap::new();

    // Build per-instance mapping/provenance from doc.instances + projected.
    for instance in doc.instances.values() {
        let projected_for_instance: Vec<&PreviewEntity> = projected
            .iter()
            .filter(|p| p.stable_id == instance.instance_id)
            .collect();
        if projected_for_instance.is_empty() {
            continue;
        }
        // For the listing we keep one entry per (instance, root local_id) pair.
        // We expose the asset_ref of the instance plus the local_id of the
        // first projected root for context.
        for preview in projected_for_instance {
            mapping.push(PreviewMappingEntry {
                stable_id: preview.stable_id.clone(),
                local_id: preview.local_id.clone(),
                asset_ref: instance.asset_ref.clone(),
                component_count: preview.component_values.len(),
            });
            provenance.insert(
                preview.stable_id.clone(),
                PreviewProvenance {
                    stable_id: preview.stable_id.clone(),
                    local_id: preview.local_id.clone(),
                    asset_ref: instance.asset_ref.clone(),
                    components: preview
                        .component_values
                        .iter()
                        .map(|c| c.type_id.clone())
                        .collect(),
                    is_from_instance: true,
                    causality_edges: Vec::new(), // §6: stamped by submit_actuator_output
                },
            );
        }
    }

    set_mapping(mapping);
    set_provenance(provenance);
    // §6: Apply any causality edges collected during logic evaluation.
    // Note: full BevyEntity→StableId mapping requires Query iteration;
    // edges stamped by submit_actuator_output are stored by entity bits
    // and converted using the scene_entity query in apply_actuator_outputs.
    crate::preview_inspector::apply_pending_causality_edges();
    crate::preview_inspector::increment_rebuild_count();
    // TASK-124: refresh runtime-facing warnings from the Sprite2D image
    // diagnostics recorded while spawning above (missing/undecodable image
    // assets), so `PreviewMetrics.warnings` reflects this rebuild.
    crate::preview_inspector::set_warnings(diagnostics.warnings());
    // TASK-411: refresh the bridge-published diagnostic snapshot from
    // this world's resource (image + profile + material lists).
    diagnostics.publish_to_session();
}

pub(super) fn spawn_entity(
    commands: &mut Commands,
    entity: &Entity,
    depth: f32,
    images: &mut Assets<Image>,
    sprite_cache: &mut SpriteImageCache,
    diagnostics: &mut SpriteDiagnostics,
    flash_materials: Option<&mut Assets<SpriteFlashMaterial>>,
    dissolve_materials: Option<&mut Assets<SpriteDissolveMaterial>>,
    clips: &[AnimationClip],
) {
    use bevy::prelude::Name as BevyName;
    use bevy::sprite::Anchor;

    let mut name: Option<BevyName> = None;
    let mut transform: Option<Transform> = None;
    let mut sprite: Option<Sprite> = None;
    let mut sprite_values: Option<serde_json::Value> = None;
    let mut anchor_str: Option<String> = None;
    let mut sprite_image: Option<Handle<Image>> = None;
    let mut parsed_material: Option<ParsedSpriteMaterial> = None;
    let mut logic_binding: Option<LogicBinding> = None;

    for component in &entity.components {
        match component.type_id.as_str() {
            "editor.Name" => {
                if let Some(name_val) = component.values.get("name") {
                    if let Some(name_str) = name_val.as_str() {
                        name = Some(BevyName::new(name_str.to_string()));
                    }
                }
            }
            "editor.Transform2D" => {
                let translation = component
                    .values
                    .get("translation")
                    .and_then(|v| v.get("x").zip(v.get("y")))
                    .map(|(x, y)| {
                        Vec3::new(
                            x.as_f64().unwrap_or(0.0) as f32,
                            y.as_f64().unwrap_or(0.0) as f32,
                            0.0,
                        )
                    })
                    .unwrap_or(Vec3::ZERO);

                let rotation = component
                    .values
                    .get("rotation")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0) as f32;

                let scale = component
                    .values
                    .get("scale")
                    .and_then(|v| v.get("x").zip(v.get("y")))
                    .map(|(x, y)| {
                        Vec3::new(
                            x.as_f64().unwrap_or(1.0) as f32,
                            y.as_f64().unwrap_or(1.0) as f32,
                            1.0,
                        )
                    })
                    .unwrap_or(Vec3::new(1.0, 1.0, 1.0));

                transform = Some(
                    Transform::from_translation(translation)
                        .with_rotation(Quat::from_rotation_z(rotation))
                        .with_scale(scale),
                );
            }
            "editor.Sprite2D" => {
                // TASK-57: resolve Sprite2D.asset through the shared rule
                // (real image, color quad when unassigned, magenta fallback
                // + diagnostic when unresolvable).
                // TASK-58: also capture the resolved image + material preset.
                let (built_sprite, built_anchor, built_image, built_material) =
                    build_sprite_from_values(
                        &component.values,
                        &format!("entity {}", entity.id),
                        images,
                        sprite_cache,
                        diagnostics,
                    );
                sprite = Some(built_sprite);
                sprite_image = built_image;
                parsed_material = Some(built_material);
                sprite_values = Some(component.values.clone());

                // Read anchor string. Missing → silent Center default.
                // We track the raw string so we can warn on invalid values after the
                // mapping; the Bevy Anchor Component itself is inserted after Sprite
                // (so it overrides the `#[require(Anchor)]` auto-insert).
                anchor_str = built_anchor;
            }
            // LogicBinding: same parse as spawn_preview_entity (instance
            // children). Authored entities skipped this before, so a logic
            // binding on a clip-bound authored entity could never evaluate
            // in preview; TASK-60 needs it for SetAnimation/marker graphs.
            "editor.LogicBinding" => {
                let asset_id = component
                    .values
                    .get("asset_id")
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .unwrap_or_default();
                let version = component
                    .values
                    .get("version")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32;
                // R1: binding_version starts at 1 (non-zero = evaluated at least once)
                // dirty = true so the first dispatch pass evaluates this binding
                logic_binding = Some(LogicBinding {
                    asset_id,
                    version,
                    dirty: true,
                    binding_version: 1,
                });
            }
            // Skip editorial-only components: editor.Visible, editor.Locked
            _ => {}
        }
    }

    // TASK-161: effective-name fallback — without `editor.Name`, spawn
    // the Bevy `Name` from `Entity.name` so positional sensor matching
    // (`target_tag`) finds authored entities like `Player` (spike §4.1).
    if name.is_none() && !entity.name.trim().is_empty() {
        name = Some(BevyName::new(entity.name.clone()));
    }

    // TASK-190: shared gameplay construction — typed `game.*`
    // components parsed by `gameplay-runtime` (same defaults and
    // marker name rules as the harness loader and export profile),
    // so Play mode runs the production systems over authored
    // entities instead of a preview-only interpretation.
    let gameplay_name = name
        .as_ref()
        .map(|n| n.as_str().to_string())
        .unwrap_or_else(|| entity.name.clone());
    let gameplay = GameplayComponents::from_components(
        &gameplay_name,
        entity
            .components
            .iter()
            .map(|c| (c.type_id.as_str(), &c.values)),
    );

    // Build and spawn the entity
    let mut cmd = commands.spawn_empty();
    cmd.insert(SceneEntity);
    gameplay.apply_to_commands(&mut cmd);

    if let Some(n) = name {
        cmd.insert(n);
    }
    if transform.is_some() || sprite.is_some() {
        let mut t = transform.unwrap_or_default();
        t.translation.z = depth;
        cmd.insert(t);
    }
    if let Some(mut s) = sprite {
        // TASK-59: capture the animation binding before the sprite moves.
        let binding = sprite_values.as_ref().and_then(|values| {
            build_animation_binding(values, &s, clips, &format!("entity {}", entity.id))
        });
        // TASK-150 (F-17): poster the clip's first frame onto the sprite
        // BEFORE it enters the world, so the first rendered frame after a
        // load never shows the whole sheet. The binding above already
        // captured the authored appearance for the no-poster
        // (`clip_auto_play=false`) path.
        if let Some(b) = &binding {
            if should_show_clip_poster(b) {
                apply_clip_poster_frame(
                    &mut s,
                    b,
                    images,
                    sprite_cache,
                    diagnostics,
                    &format!("entity {}", entity.id),
                );
            }
        }
        // Insert Sprite first — Bevy's `#[require(Anchor)]` auto-inserts
        // `Anchor::default()` (= Anchor::CENTER) at this point.
        cmd.insert(s);

        // Insert our Anchor AFTER Sprite so it overrides the auto-required default.
        let raw_anchor = anchor_str.as_deref().unwrap_or("Center");
        if !is_known_anchor_str(raw_anchor) {
            // Use web-sys console.warn directly so the message reaches the browser
            // devtools / Playwright console listeners (Bevy's warn! goes to the
            // logger plugin, which is not configured to forward to the browser
            // console in this WASM build).
            #[cfg(target_arch = "wasm32")]
            {
                let msg = format!(
                    "[editor-bevy] Sprite2D anchor '{}' on entity {} is not recognized; using Center",
                    raw_anchor, entity.id
                );
                web_sys::console::warn_1(&JsValue::from_str(&msg));
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                eprintln!(
                    "[editor-bevy] Sprite2D anchor '{}' on entity {} is not recognized; using Center",
                    raw_anchor, entity.id
                );
            }
        }
        let bevy_anchor = anchor_str_to_bevy_anchor(raw_anchor);
        cmd.insert(Anchor::from(bevy_anchor.0));

        // TASK-58: attach the authored Flash/Dissolve preset, if any.
        // TASK-775: name the texture resource in material diagnostics.
        if let Some(parsed) = &parsed_material {
            let asset = sprite_values
                .as_ref()
                .and_then(|v| v.get("asset"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            attach_sprite_material(
                &mut cmd,
                &format!("entity {}", entity.id),
                &sprite_image,
                parsed,
                flash_materials,
                dissolve_materials,
                diagnostics,
                asset,
            );
        }
        if let Some(binding) = binding {
            cmd.insert(SceneStableId(entity.id.as_str().to_string()));
            cmd.insert(binding);
        }
    }
    if let Some(lb) = logic_binding {
        cmd.insert(lb);
        // Add Velocity component for logic binding preview physics
        // (same pairing as spawn_preview_entity). Grounded at spawn:
        // authored placement is taken as resting (TASK-147) until the
        // integrator's first pass finds no floor under the entity.
        cmd.insert(Velocity {
            grounded: true,
            ..Default::default()
        });
    }
}

/// Spawn a projected entity from a Scene Instance.
///
/// This is similar to `spawn_entity` but uses the `PreviewEntity` structure
/// which carries the stable_id from the instance's id_map and the local_id
/// from the source asset. The entity is tagged with `SceneInstanceChild`
/// so it can be identified and despawned separately from authored entities.
pub(super) fn spawn_preview_entity(
    commands: &mut Commands,
    preview: &PreviewEntity,
    depth: f32,
    images: &mut Assets<Image>,
    sprite_cache: &mut SpriteImageCache,
    diagnostics: &mut SpriteDiagnostics,
    flash_materials: Option<&mut Assets<SpriteFlashMaterial>>,
    dissolve_materials: Option<&mut Assets<SpriteDissolveMaterial>>,
    clips: &[AnimationClip],
) {
    use bevy::prelude::Name as BevyName;
    use bevy::sprite::Anchor;

    let mut name: Option<BevyName> = None;
    let mut transform: Option<Transform> = None;
    let mut sprite: Option<Sprite> = None;
    let mut sprite_values: Option<serde_json::Value> = None;
    let mut anchor_str: Option<String> = None;
    let mut sprite_image: Option<Handle<Image>> = None;
    let mut parsed_material: Option<ParsedSpriteMaterial> = None;
    let mut logic_binding: Option<LogicBinding> = None;

    for component in &preview.component_values {
        match component.type_id.as_str() {
            "editor.Name" => {
                if let Some(name_val) = component.values.get("name") {
                    if let Some(name_str) = name_val.as_str() {
                        name = Some(BevyName::new(name_str.to_string()));
                    }
                }
            }
            "editor.Transform2D" => {
                let translation = component
                    .values
                    .get("translation")
                    .and_then(|v| v.get("x").zip(v.get("y")))
                    .map(|(x, y)| {
                        Vec3::new(
                            x.as_f64().unwrap_or(0.0) as f32,
                            y.as_f64().unwrap_or(0.0) as f32,
                            0.0,
                        )
                    })
                    .unwrap_or(Vec3::ZERO);

                let rotation = component
                    .values
                    .get("rotation")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0) as f32;

                let scale = component
                    .values
                    .get("scale")
                    .and_then(|v| v.get("x").zip(v.get("y")))
                    .map(|(x, y)| {
                        Vec3::new(
                            x.as_f64().unwrap_or(1.0) as f32,
                            y.as_f64().unwrap_or(1.0) as f32,
                            1.0,
                        )
                    })
                    .unwrap_or(Vec3::new(1.0, 1.0, 1.0));

                transform = Some(
                    Transform::from_translation(translation)
                        .with_rotation(Quat::from_rotation_z(rotation))
                        .with_scale(scale),
                );
            }
            "editor.Sprite2D" => {
                // TASK-57: same shared resolution rule as authored entities.
                // TASK-58: same material-preset capture as authored entities.
                let (built_sprite, built_anchor, built_image, built_material) =
                    build_sprite_from_values(
                        &component.values,
                        &format!(
                            "instance {} local {}",
                            preview.stable_id.as_str(),
                            preview.local_id.as_str()
                        ),
                        images,
                        sprite_cache,
                        diagnostics,
                    );
                sprite = Some(built_sprite);
                sprite_image = built_image;
                parsed_material = Some(built_material);
                sprite_values = Some(component.values.clone());
                anchor_str = built_anchor;
            }
            // LogicBinding: deserialize asset_id and version for the dispatch scheduler
            "editor.LogicBinding" => {
                let asset_id = component
                    .values
                    .get("asset_id")
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .unwrap_or_default();
                let version = component
                    .values
                    .get("version")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32;
                // R1: binding_version starts at 1 (non-zero = evaluated at least once)
                // dirty = true so the first dispatch pass evaluates this binding
                logic_binding = Some(LogicBinding {
                    asset_id,
                    version,
                    dirty: true,
                    binding_version: 1,
                });
            }
            // Skip editorial-only components
            _ => {}
        }
    }

    // Build and spawn the entity with SceneInstanceChild tag
    let mut cmd = commands.spawn_empty();
    cmd.insert(SceneEntity);
    cmd.insert(SceneInstanceChild {
        instance_id: preview.stable_id.clone(),
        local_id: preview.local_id.clone(),
    });

    // ADR-0042: Store all component values as JSON so process_play_mode_request
    // can capture tunable baselines at PlayModeEnter without re-running project_instances.
    // Nested structure: { "editor.Transform2D": {"translation": {...}}, ... }
    let mut merged_values = serde_json::Map::new();
    for comp in &preview.component_values {
        if let Some(obj) = comp.values.as_object() {
            let nested: serde_json::Map<String, serde_json::Value> =
                obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            merged_values.insert(
                comp.type_id.as_str().to_string(),
                serde_json::Value::Object(nested),
            );
        }
    }
    let merged = serde_json::Value::Object(merged_values);
    cmd.insert(EditorComponent(ComponentInstance {
        type_id: crate::schema::ComponentTypeId::new(""), // unused — values are self-contained
        values: merged,
    }));

    // TASK-190: shared gameplay construction, same rule as
    // `spawn_entity` (authored entities): typed `game.*` components
    // + markers resolved by `gameplay-runtime` from the projected
    // component values and the resolved entity name.
    let gameplay_name = name
        .as_ref()
        .map(|n| n.as_str().to_string())
        .unwrap_or_default();
    let gameplay = GameplayComponents::from_components(
        &gameplay_name,
        preview
            .component_values
            .iter()
            .map(|c| (c.type_id.as_str(), &c.values)),
    );
    gameplay.apply_to_commands(&mut cmd);

    if let Some(n) = name {
        cmd.insert(n);
    }
    if transform.is_some() || sprite.is_some() {
        let mut t = transform.unwrap_or_default();
        t.translation.z = depth;
        cmd.insert(t);
    }
    if let Some(mut s) = sprite {
        // TASK-59: same binding rule as authored entities; the playback key
        // distinguishes instance children by stable/local pair.
        let binding = sprite_values.as_ref().and_then(|values| {
            build_animation_binding(
                values,
                &s,
                clips,
                &format!(
                    "instance {} local {}",
                    preview.stable_id.as_str(),
                    preview.local_id.as_str()
                ),
            )
        });
        // TASK-150 (F-17): same first-frame poster as `spawn_entity`, keyed
        // by the same stable/local pair the playback system queries.
        let stable_key = format!(
            "{}/{}",
            preview.stable_id.as_str(),
            preview.local_id.as_str()
        );
        if let Some(b) = &binding {
            if should_show_clip_poster(b) {
                apply_clip_poster_frame(
                    &mut s,
                    b,
                    images,
                    sprite_cache,
                    diagnostics,
                    &format!(
                        "instance {} local {}",
                        preview.stable_id.as_str(),
                        preview.local_id.as_str()
                    ),
                );
            }
        }
        cmd.insert(s);
        let raw_anchor = anchor_str.as_deref().unwrap_or("Center");
        let bevy_anchor = anchor_str_to_bevy_anchor(raw_anchor);
        cmd.insert(Anchor::from(bevy_anchor.0));

        // TASK-58: attach the authored Flash/Dissolve preset, if any.
        // TASK-775: name the texture resource in material diagnostics.
        if let Some(parsed) = &parsed_material {
            let asset = sprite_values
                .as_ref()
                .and_then(|v| v.get("asset"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            attach_sprite_material(
                &mut cmd,
                &format!(
                    "instance {} local {}",
                    preview.stable_id.as_str(),
                    preview.local_id.as_str()
                ),
                &sprite_image,
                parsed,
                flash_materials,
                dissolve_materials,
                diagnostics,
                asset,
            );
        }
        if let Some(binding) = binding {
            cmd.insert(SceneStableId(stable_key));
            cmd.insert(binding);
        }
    }
    if let Some(lb) = logic_binding {
        cmd.insert(lb);
        // Add Velocity component for logic binding preview physics
        // (grounded at spawn, as in spawn_entity — TASK-147).
        cmd.insert(Velocity {
            grounded: true,
            ..Default::default()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use std::collections::BTreeMap;

    use crate::document::{ComponentInstance as DocComponent, LocalId as DocLocalId};
    use crate::scene_asset::{LocalId, SceneAssetDocument, SceneAssetEntity, SceneAssetRole};
    use crate::state::with_asset_body_cache_mut;

    fn transform_component(x: f64, y: f64) -> DocComponent {
        DocComponent {
            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
            values: serde_json::json!({
                "translation": {"x": x, "y": y},
                "rotation": 0.0,
                "scale": {"x": 1.0, "y": 1.0}
            }),
        }
    }

    /// TASK-742 AC2 fixture: one authored entity + one Scene Instance
    /// root, rebuilt twice through the real `rebuild_preview_world`
    /// system. The second dirty rebuild must respawn exactly the
    /// historical scene (same count, same transforms, same instance
    /// identity) — no duplicated entities, no lost stable ids — and
    /// a non-dirty frame must not respawn at all (entity ids stable).
    #[test]
    fn double_rebuild_respawns_same_scene_without_duplication() {
        // Same install pattern as the preview_runtime test modules:
        // the asset body cache (and thus the instance resolver) is
        // session-scoped, so a session must be installed first.
        {
            use std::sync::{Arc, Mutex};
            let session = editor_application::EditorSession::new(
                Arc::new(editor_application::InMemoryProjectStore::new()),
                Arc::new(editor_model::time::FakeClock::new()),
            );
            let arc: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
                Arc::new(Mutex::new(session));
            editor_model::ports::install_composition_root(
                editor_model::ports::CompositionRoot::new().with_editor_session(arc),
            );
        }
        // Source asset for the instance, served through the same
        // body cache the production resolver reads.
        let asset = SceneAssetDocument {
            layers: vec![],
            asset_id: "test-asset-742".to_string(),
            logical_path: "assets/t742.bsn".to_string(),
            role: SceneAssetRole::Actor,
            version: 1,
            entities: vec![SceneAssetEntity {
                local_id: LocalId::new("root".to_string()),
                local_path: "root".to_string(),
                name: "root".to_string(),
                components: vec![transform_component(30.0, 40.0)],
                extension_data: BTreeMap::new(),
            }],
            relationships: vec![],
            exposed_properties: vec![],
            metadata: Default::default(),
            extension_data: BTreeMap::new(),
        };
        with_asset_body_cache_mut(|cache| {
            cache.insert("assets/t742".to_string(), asset);
        });
        let cleanup = || {
            with_asset_body_cache_mut(|cache| {
                cache.remove("assets/t742");
            });
        };

        let mut doc = SceneDocument::default();
        doc.entities.push(Entity {
            id: StableId::new("hero"),
            local_id: DocLocalId::new("hero"),
            name: "Hero".to_string(),
            parent: None,
            components: vec![transform_component(10.0, 20.0)],
            extension_data: Default::default(),
        });
        let instance = editor_model::scene_instance::SceneInstance {
            instance_id: StableId::new("inst_742"),
            asset_ref: crate::scene_asset::AssetReference::new("assets/t742".to_string()),
            asset_version_seen: 1,
            id_map: [(
                LocalId::new("root".to_string()),
                StableId::new("stable_root_742"),
            )]
            .into_iter()
            .collect(),
            instance_components: vec![],
            component_overrides: vec![],
            orphaned_component_overrides: vec![],
        };
        doc.instances.insert(instance.instance_id.clone(), instance);

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(bevy::transform::TransformPlugin);
        app.insert_resource(Assets::<Image>::default());
        app.insert_resource(SpriteImageCache::default());
        app.insert_resource(SpriteDiagnostics::default());
        app.insert_resource(SceneDocumentState::new(doc));
        // Systems run via `run_system_once` below (not `app.update()`):
        // the schedule executor would run the rebuild on a task-pool
        // thread, where the thread-local composition root behind the
        // asset body cache (the instance resolver's source) is not
        // installed. Inline execution keeps the test on this thread,
        // like production WASM (single-threaded).

        fn snapshot(app: &mut App) -> Vec<(bevy::prelude::Entity, f32, f32, Option<String>)> {
            let mut rows: Vec<(bevy::prelude::Entity, f32, f32, Option<String>)> = Vec::new();
            let mut query = app.world_mut().query::<(
                bevy::prelude::Entity,
                &Transform,
                Option<&SceneInstanceChild>,
            )>();
            for (entity, transform, tag) in query.iter(app.world()) {
                rows.push((
                    entity,
                    transform.translation.x,
                    transform.translation.y,
                    tag.map(|t| t.instance_id.as_str().to_string()),
                ));
            }
            rows.sort_by(|a, b| a.1.total_cmp(&b.1));
            rows
        }

        app.world_mut()
            .run_system_once(rebuild_preview_world)
            .expect("rebuild system runs");
        let first = snapshot(&mut app);
        assert_eq!(
            first
                .iter()
                .map(|r| (r.1, r.2, r.3.clone()))
                .collect::<Vec<_>>(),
            vec![
                (10.0, 20.0, None),
                (30.0, 40.0, Some("stable_root_742".to_string()))
            ],
            "authored + instance root spawned in projection order"
        );

        // Second dirty rebuild: same historical scene, no duplication.
        app.world_mut()
            .get_resource_mut::<SceneDocumentState>()
            .unwrap()
            .dirty = true;
        app.world_mut()
            .run_system_once(rebuild_preview_world)
            .expect("rebuild system runs");
        let second = snapshot(&mut app);
        assert_eq!(
            second
                .iter()
                .map(|r| (r.1, r.2, r.3.clone()))
                .collect::<Vec<_>>(),
            first
                .iter()
                .map(|r| (r.1, r.2, r.3.clone()))
                .collect::<Vec<_>>(),
            "rebuild/dirty respawns the identical scene (ids, tags, transforms)"
        );
        assert_eq!(second.len(), 2, "no duplicated entities after rebuild");
        assert!(
            !app.world()
                .get_resource::<SceneDocumentState>()
                .unwrap()
                .dirty,
            "rebuild consumes the dirty flag"
        );

        // Non-dirty frame: no respawn — entity identities are stable.
        app.world_mut()
            .run_system_once(rebuild_preview_world)
            .expect("rebuild system runs");
        let third = snapshot(&mut app);
        assert_eq!(
            third.iter().map(|r| r.0).collect::<Vec<_>>(),
            second.iter().map(|r| r.0).collect::<Vec<_>>(),
            "non-dirty frame keeps the same ECS entities"
        );
        cleanup();
    }
}
