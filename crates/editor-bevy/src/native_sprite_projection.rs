//! Native scene projection. The harness owns gameplay components and anchor
//! parsing; image loading, texture sampling, clip posters and playback are
//! the same functions used by the browser's scene preview.
use bevy::prelude::*;
use bevy::sprite::Anchor;
use editor_model::animation_clip::{
    ANIMATION_CLIPS_KEY, AnimationClip, AnimationMarker, AtlasRect, ClipAssignReport,
};
use editor_model::document::SceneDocument;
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
                    let (mut sprite, anchor_str, _, _) = build_sprite_from_values(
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
                    // TASK-823/E3-02 (AC2 pivot): apply the authored
                    // anchor after the Sprite, mirroring
                    // preview_rebuild. Discarding it silently
                    // re-centered every native actor regardless of
                    // the pivot authored in E2.
                    let raw_anchor = anchor_str.as_deref().unwrap_or("Center");
                    if !crate::dynamic_scene::is_known_anchor_str(raw_anchor) {
                        eprintln!(
                            "[editor-bevy] Sprite2D anchor '{raw_anchor}' on entity \
                             {label} is not recognized; using Center"
                        );
                    }
                    let bevy_anchor = crate::bevy_anchor::anchor_str_to_bevy_anchor(raw_anchor);
                    entity.insert(Anchor::from(bevy_anchor.0));
                }
            });
        });
    });
}

// ── TASK-823 (Studio E3-02): Stanley run clip ↔ atlas ────────
//
// Pure document domain for linking the runner clip "Correr" to
// the Stanley actor over the packed atlas (movimiento.png:
// 8×17 cells of 160×128, 1280×2176). Correr occupies cells
// 24..36 (first cell origin 0,384), 12 frames at 3 ticks per
// frame, looping, with the `paso` marker at elapsed 0 of the
// cycle. On this base `AnimationClip` still carries the common
// `frame_duration_ms`; 3 ticks at 60 ticks/s is exactly 50 ms,
// so tick-indexed evidence (0, 3, 35, 36 → frames 0, 1, 11, 0)
// maps through `tick_elapsed_ms`, and the same clip definition
// stays valid when E3-01's per-frame tick durations land. Every
// mutating operation validates before writing: a rejected link,
// duration change or marker add leaves the source document
// byte-equivalent in `animation_clips` and in the sprite values.

/// Authored sprite asset of the Stanley actor in the starter
/// rooms (static pose, no clip bound until E3-02 links it).
pub const STANLEY_SPRITE_ASSET: &str = "stanley.png";
/// Name of the runner clip defined over the packed atlas.
pub const RUN_CLIP_NAME: &str = "Correr";
/// Marker fired once per loop wrap at cycle elapsed 0.
pub const RUN_STEP_MARKER: &str = "paso";
/// Packed atlas the run frames live in.
pub const RUN_ATLAS_ASSET: &str = "movimiento.png";
/// Atlas grid geometry (UI-T04): 8 columns × 17 rows.
pub const ATLAS_COLUMNS: u32 = 8;
/// Atlas cell size in pixels.
pub const ATLAS_CELL_WIDTH: u32 = 160;
/// Atlas cell size in pixels.
pub const ATLAS_CELL_HEIGHT: u32 = 128;
/// Atlas width in pixels (8 × 160).
pub const ATLAS_WIDTH: u32 = ATLAS_COLUMNS * ATLAS_CELL_WIDTH;
/// Atlas height in pixels (17 × 128).
pub const ATLAS_HEIGHT: u32 = 17 * ATLAS_CELL_HEIGHT;
/// First atlas cell of Correr (row-major, zero-based).
pub const RUN_FIRST_CELL: u32 = 24;
/// Frames of Correr (cells 24..36).
pub const RUN_FRAME_COUNT: usize = 12;
/// Playback ticks per second for tick-indexed evidence.
pub const RUN_TICKS_PER_SECOND: u64 = 60;
/// Ticks each Correr frame stays visible.
pub const RUN_TICKS_PER_FRAME: u64 = 3;
/// Component field the link writes (diagnostics name it).
pub const SPRITE_CLIP_FIELD: &str = "editor.Sprite2D.clip";

/// Common frame duration of Correr in milliseconds:
/// 3 ticks at 60 ticks/s = 50 ms exactly.
pub fn run_frame_duration_ms() -> u32 {
    (RUN_TICKS_PER_FRAME * 1000 / RUN_TICKS_PER_SECOND) as u32
}

/// Elapsed milliseconds at playback `tick` (60 ticks/s).
pub fn tick_elapsed_ms(tick: u64) -> u64 {
    tick * 1000 / RUN_TICKS_PER_SECOND
}

/// Atlas rectangle of row-major `cell` (origin top-left, px).
pub fn atlas_cell_rect(cell: u32) -> AtlasRect {
    AtlasRect {
        x: (cell % ATLAS_COLUMNS) * ATLAS_CELL_WIDTH,
        y: (cell / ATLAS_COLUMNS) * ATLAS_CELL_HEIGHT,
        w: ATLAS_CELL_WIDTH,
        h: ATLAS_CELL_HEIGHT,
    }
}

/// Frame rectangles of Correr, derived from cell identity
/// (24..36) so a repack that re-derives rects from cells keeps
/// the clip bound to the same drawings (REF-TP-10).
pub fn run_frame_rects() -> Vec<AtlasRect> {
    (0..RUN_FRAME_COUNT as u32)
        .map(|offset| atlas_cell_rect(RUN_FIRST_CELL + offset))
        .collect()
}

/// The Correr clip definition over the packed atlas: 12 looped
/// frames at `frame_duration_ms`, `paso` marker at elapsed 0.
pub fn correr_clip(frame_duration_ms: u32) -> AnimationClip {
    AnimationClip {
        name: RUN_CLIP_NAME.to_string(),
        atlas: RUN_ATLAS_ASSET.to_string(),
        frames: run_frame_rects(),
        frame_duration_ms,
        loop_: true,
        markers: vec![AnimationMarker {
            name: RUN_STEP_MARKER.to_string(),
            elapsed_ms: 0,
        }],
        // TASK-823 integration glue (E3-01/TASK-822): Correr is a
        // uniform clip; empty overrides keep legacy timing exactly.
        frame_durations_ms: Vec::new(),
    }
}

/// Why a Stanley clip↔atlas operation was rejected. The
/// `MissingSpriteField` and `Assign` variants name the actor
/// and the `editor.Sprite2D.clip` field (AC3 negative control);
/// `FrameOutsideAtlas` names the clip, frame index and rect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipLinkError {
    /// The clip definition itself is unusable (`validate`).
    InvalidClip(String),
    /// A frame rect falls outside the atlas bounds: the
    /// irregular piece blocks the affected export (AC3).
    FrameOutsideAtlas {
        /// Clip carrying the offending frame.
        clip: String,
        /// Index of the offending frame inside the clip.
        frame_index: usize,
        /// Offending authored rectangle.
        rect: AtlasRect,
        /// Atlas width in pixels.
        atlas_width: u32,
        /// Atlas height in pixels.
        atlas_height: u32,
    },
    /// A duration change would strand a marker outside the new
    /// cycle (REF-SPI-03 policy: markers keep absolute elapsed).
    MarkerOutsideCycle {
        /// Clip carrying the stranded marker.
        clip: String,
        /// Stranded marker name.
        marker: String,
        /// Marker absolute elapsed in milliseconds.
        elapsed_ms: u32,
        /// New cycle duration in milliseconds.
        cycle_ms: u64,
    },
    /// The actor has no editable `editor.Sprite2D` values
    /// object to bind a clip on (or does not exist).
    MissingSpriteField {
        /// Actor entity id the diagnostic signals.
        entity_id: String,
        /// What is missing (entity / component / values shape).
        detail: String,
    },
    /// The shared assign operation rejected after pre-checks.
    Assign(String),
}

impl std::fmt::Display for ClipLinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidClip(message) => write!(f, "{message}"),
            Self::FrameOutsideAtlas {
                clip,
                frame_index,
                rect,
                atlas_width,
                atlas_height,
            } => write!(
                f,
                "animation clip '{clip}' frame {frame_index} rect \
                 ({},{},{},{}) does not fit atlas {}x{}; export of '{clip}' blocked",
                rect.x, rect.y, rect.w, rect.h, atlas_width, atlas_height
            ),
            Self::MarkerOutsideCycle {
                clip,
                marker,
                elapsed_ms,
                cycle_ms,
            } => write!(
                f,
                "animation clip '{clip}' marker '{marker}' at {elapsed_ms} ms \
                 is outside the new cycle ({cycle_ms} ms); duration unchanged"
            ),
            Self::MissingSpriteField { entity_id, detail } => write!(
                f,
                "{entity_id} {SPRITE_CLIP_FIELD}: {detail} (Sin clip vinculado)"
            ),
            Self::Assign(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for ClipLinkError {}

/// One `stanley.png` sprite with no clip bound (UI-S13/AC1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlinkedStanleyRef {
    /// Actor entity id carrying the static sprite.
    pub entity_id: String,
    /// Authored sprite asset (`stanley.png`).
    pub asset: String,
}

impl UnlinkedStanleyRef {
    /// Field the missing link belongs to.
    pub fn field(&self) -> &'static str {
        SPRITE_CLIP_FIELD
    }

    /// Inspector-style warning naming actor, field and asset.
    pub fn diagnostic(&self) -> String {
        format!(
            "{} {}: Sin clip vinculado (asset {})",
            self.entity_id,
            self.field(),
            self.asset
        )
    }
}

/// Every entity whose `editor.Sprite2D` shows `stanley.png`
/// without a clip binding, in document order (AC1 detection).
pub fn find_unlinked_stanley_refs(doc: &SceneDocument) -> Vec<UnlinkedStanleyRef> {
    let mut refs = Vec::new();
    for entity in &doc.entities {
        let Some(sprite) = entity
            .components
            .iter()
            .find(|c| c.type_id.as_str() == "editor.Sprite2D")
        else {
            continue;
        };
        let asset = sprite
            .values
            .get("asset")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("");
        if asset != STANLEY_SPRITE_ASSET {
            continue;
        }
        let bound = sprite
            .values
            .get("clip")
            .and_then(|v| v.as_str())
            .is_some_and(|name| !name.trim().is_empty());
        if !bound {
            refs.push(UnlinkedStanleyRef {
                entity_id: entity.id.as_str().to_owned(),
                asset: asset.to_owned(),
            });
        }
    }
    refs
}

/// Gate: every frame rect must fit inside an atlas of
/// `atlas_width`×`atlas_height` (AC3 irregular-piece control).
/// The first offending frame rejects with its index and rect.
pub fn validate_frames_within_atlas(
    clip: &AnimationClip,
    atlas_width: u32,
    atlas_height: u32,
) -> Result<(), ClipLinkError> {
    for (frame_index, frame) in clip.frames.iter().enumerate() {
        let right = frame.x.checked_add(frame.w);
        let bottom = frame.y.checked_add(frame.h);
        let fits = frame.w > 0
            && frame.h > 0
            && right.is_some_and(|x| x <= atlas_width)
            && bottom.is_some_and(|y| y <= atlas_height);
        if !fits {
            return Err(ClipLinkError::FrameOutsideAtlas {
                clip: clip.name.clone(),
                frame_index,
                rect: *frame,
                atlas_width,
                atlas_height,
            });
        }
    }
    Ok(())
}

/// Pre-check the shared assign can succeed, so a rejected link
/// writes nothing (source preservation, AC3). Names the actor
/// and the `editor.Sprite2D.clip` field on failure.
fn sprite_clip_field_editable(doc: &SceneDocument, entity_id: &str) -> Result<(), ClipLinkError> {
    let missing = |detail: &str| ClipLinkError::MissingSpriteField {
        entity_id: entity_id.to_owned(),
        detail: detail.to_owned(),
    };
    let entity = doc
        .entities
        .iter()
        .find(|e| e.id.as_str() == entity_id)
        .ok_or_else(|| missing("entity not found"))?;
    let sprite = entity
        .components
        .iter()
        .find(|c| c.type_id.as_str() == "editor.Sprite2D")
        .ok_or_else(|| missing("entity has no editor.Sprite2D component"))?;
    if !sprite.values.is_object() {
        return Err(missing(
            "entity editor.Sprite2D values are not a JSON object",
        ));
    }
    Ok(())
}

/// Outcome of [`link_stanley_run_clip`]: the displaced clip
/// definition (if any) and the assignment report — the undo
/// payload pair (AC2 undo restores the previous sequence).
#[derive(Debug, Clone, PartialEq)]
pub struct StanleyLinkOutcome {
    /// `Correr` definition before the link (`None` = absent).
    pub previous_clip: Option<AnimationClip>,
    /// Binding written by the shared assign operation.
    pub assignment: ClipAssignReport,
}

fn assign_error(
    entity_id: &str,
    error: editor_model::animation_clip::ClipAssignError,
) -> ClipLinkError {
    ClipLinkError::Assign(format!("{entity_id} {SPRITE_CLIP_FIELD}: {error}"))
}

/// Link `entity_id` to the atlas-backed `Correr` clip: upsert
/// the definition (cells 24..36 of `movimiento.png`, `paso` at
/// 0) and bind it with auto-play through the shared assign.
/// Validates before writing; on rejection the document keeps
/// its previous clips and sprite values exactly (AC1/AC3).
pub fn link_stanley_run_clip(
    doc: &mut SceneDocument,
    entity_id: &str,
) -> Result<StanleyLinkOutcome, ClipLinkError> {
    sprite_clip_field_editable(doc, entity_id)?;
    let clip = correr_clip(run_frame_duration_ms());
    clip.validate().map_err(ClipLinkError::InvalidClip)?;
    validate_frames_within_atlas(&clip, ATLAS_WIDTH, ATLAS_HEIGHT)?;
    let previous_clip = doc.animation_clip(RUN_CLIP_NAME);
    doc.upsert_animation_clip(clip);
    match doc.assign_animation_clip(entity_id, Some(RUN_CLIP_NAME), true) {
        Ok(assignment) => Ok(StanleyLinkOutcome {
            previous_clip,
            assignment,
        }),
        Err(error) => {
            restore_run_clip_definition(doc, &previous_clip);
            Err(assign_error(entity_id, error))
        }
    }
}

/// Disconnect the clip bound to `entity_id` (AC3): clears
/// `editor.Sprite2D.clip`/`clip_auto_play` through the shared
/// assign. The definition stays; undo re-assigns the report.
pub fn unlink_stanley_clip(
    doc: &mut SceneDocument,
    entity_id: &str,
) -> Result<ClipAssignReport, ClipLinkError> {
    sprite_clip_field_editable(doc, entity_id)?;
    doc.assign_animation_clip(entity_id, None, false)
        .map_err(|error| assign_error(entity_id, error))
}

/// Undo half for the `Correr` definition: re-upsert the
/// previous definition, or remove it when none existed.
pub fn restore_run_clip_definition(doc: &mut SceneDocument, previous: &Option<AnimationClip>) {
    match previous {
        Some(clip) => doc.upsert_animation_clip(clip.clone()),
        None => {
            doc.remove_animation_clip(RUN_CLIP_NAME);
        }
    }
}

/// Undo half for a binding: re-assign the clip the report
/// captured before the operation (or clear when there was
/// none). Returns the assignment the restore itself wrote.
pub fn restore_clip_assignment(
    doc: &mut SceneDocument,
    entity_id: &str,
    previous: &ClipAssignReport,
) -> Result<ClipAssignReport, ClipLinkError> {
    sprite_clip_field_editable(doc, entity_id)?;
    match &previous.previous_clip {
        Some(name) => doc
            .assign_animation_clip(
                entity_id,
                Some(name),
                previous.previous_auto_play.unwrap_or(true),
            )
            .map_err(|error| assign_error(entity_id, error)),
        None => doc
            .assign_animation_clip(entity_id, None, false)
            .map_err(|error| assign_error(entity_id, error)),
    }
}

/// Change the common frame duration of `Correr` (AC2).
/// Marker policy (REF-SPI-03): markers keep their ABSOLUTE
/// `elapsed_ms`; a marker that would fall outside the new
/// cycle rejects with [`ClipLinkError::MarkerOutsideCycle`]
/// and the definition stays unchanged — never silently moved
/// or dropped. Returns the previous definition (undo payload).
pub fn set_run_frame_duration(
    doc: &mut SceneDocument,
    new_frame_duration_ms: u32,
) -> Result<Option<AnimationClip>, ClipLinkError> {
    let mut clip = doc.animation_clip(RUN_CLIP_NAME).ok_or_else(|| {
        ClipLinkError::InvalidClip(format!("animation clip '{RUN_CLIP_NAME}' is not defined"))
    })?;
    let previous = clip.clone();
    clip.frame_duration_ms = new_frame_duration_ms;
    let cycle_ms = clip.cycle_duration_ms();
    for marker in &clip.markers {
        if u64::from(marker.elapsed_ms) >= cycle_ms {
            return Err(ClipLinkError::MarkerOutsideCycle {
                clip: RUN_CLIP_NAME.to_string(),
                marker: marker.name.clone(),
                elapsed_ms: marker.elapsed_ms,
                cycle_ms,
            });
        }
    }
    clip.validate().map_err(ClipLinkError::InvalidClip)?;
    doc.upsert_animation_clip(clip);
    Ok(Some(previous))
}

/// Add (or replace) a marker at the START of frame
/// `frame_index` of `Correr` (AC2 second-frame marker):
/// `elapsed_ms = frame_index * frame_duration_ms`. Validates
/// before writing; returns the previous definition.
pub fn add_run_marker_at_frame(
    doc: &mut SceneDocument,
    name: &str,
    frame_index: usize,
) -> Result<Option<AnimationClip>, ClipLinkError> {
    let mut clip = doc.animation_clip(RUN_CLIP_NAME).ok_or_else(|| {
        ClipLinkError::InvalidClip(format!("animation clip '{RUN_CLIP_NAME}' is not defined"))
    })?;
    if frame_index >= clip.frames.len() {
        return Err(ClipLinkError::InvalidClip(format!(
            "animation clip '{RUN_CLIP_NAME}' has no frame {frame_index} ({} frames)",
            clip.frames.len()
        )));
    }
    let previous = clip.clone();
    let elapsed_ms =
        (frame_index as u64 * u64::from(clip.frame_duration_ms)).min(u64::from(u32::MAX)) as u32;
    clip.markers.retain(|marker| marker.name != name);
    clip.markers.push(AnimationMarker {
        name: name.to_string(),
        elapsed_ms,
    });
    clip.validate().map_err(ClipLinkError::InvalidClip)?;
    doc.upsert_animation_clip(clip);
    Ok(Some(previous))
}

/// Export gate (AC3): every clip in the document must validate,
/// and clips over the packed atlas must fit its bounds. Each
/// blocker names its clip (and frame for irregular pieces);
/// the gate is read-only — the source document is preserved
/// whatever it returns, so an exporter can refuse the affected
/// clips without losing the authored source.
pub fn run_clip_export_blockers(doc: &SceneDocument) -> Vec<ClipLinkError> {
    let mut blockers = Vec::new();
    for clip in doc.animation_clips() {
        if let Err(reason) = clip.validate() {
            blockers.push(ClipLinkError::InvalidClip(format!(
                "animation clip '{}': {reason}",
                clip.name
            )));
            continue;
        }
        if clip.atlas == RUN_ATLAS_ASSET
            && let Err(blocker) = validate_frames_within_atlas(&clip, ATLAS_WIDTH, ATLAS_HEIGHT)
        {
            blockers.push(blocker);
        }
    }
    blockers
}

#[cfg(test)]
mod tests {
    use super::super::preview_animation::{AnimPlaybackState, AnimRequest, AnimationBinding};
    use super::*;
    use std::path::PathBuf;

    /// Starter room copy (muelle shape): Stanley shows the
    /// static `stanley.png` with no clip bound (AC1 start).
    fn room_doc(scene_id: &str) -> SceneDocument {
        let value = serde_json::json!({
            "version": "0.1", "scene_id": scene_id, "name": "El muelle",
            "entities": [
                {"id": "player", "name": "Stanley", "components": [
                    {"type_id": "editor.Transform2D", "values": {"translation": {"x": -270.0, "y": -116.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
                    {"type_id": "editor.Sprite2D", "values": {"asset": "stanley.png", "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}, "anchor": "Center"}},
                    {"type_id": "editor.Visible", "values": {"visible": true}}
                ]},
                {"id": "goal", "name": "Puerta", "components": [
                    {"type_id": "editor.Sprite2D", "values": {"asset": "puerta.png", "anchor": "Center"}}
                ]}
            ]
        });
        serde_json::from_value(value).expect("room fixture parses as SceneDocument")
    }

    fn player_clip_value(doc: &SceneDocument) -> Option<String> {
        doc.entities
            .iter()
            .find(|e| e.id.as_str() == "player")?
            .components
            .iter()
            .find(|c| c.type_id.as_str() == "editor.Sprite2D")?
            .values
            .get("clip")?
            .as_str()
            .map(str::to_owned)
    }

    fn scratch_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mcode-823-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    // AC1 / INT-E3-02: the four starter rooms referencing
    // stanley.png without a clip are detected, linked, saved
    // and reopened with the binding and definition intact.
    #[test]
    fn e302_detects_four_unlinked_rooms_links_and_reopens() {
        let dir = scratch_dir("four-rooms");
        let mut paths = Vec::new();
        for room in ["sala-1", "sala-2", "sala-3", "sala-4"] {
            let doc = room_doc(room);
            let refs = find_unlinked_stanley_refs(&doc);
            assert_eq!(refs.len(), 1, "{room}: {refs:?}");
            assert_eq!(refs[0].entity_id, "player");
            assert_eq!(refs[0].asset, "stanley.png");
            assert_eq!(refs[0].field(), "editor.Sprite2D.clip");
            assert!(refs[0].diagnostic().contains("Sin clip vinculado"));
            // The goal sprite (puerta.png) is never flagged.
            assert!(refs.iter().all(|r| r.entity_id == "player"));
            let path = dir.join(format!("{room}.scene.json"));
            std::fs::write(&path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
            paths.push(path);
        }
        for path in &paths {
            let mut doc: SceneDocument =
                serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            let outcome = link_stanley_run_clip(&mut doc, "player").unwrap();
            assert_eq!(outcome.previous_clip, None);
            assert_eq!(outcome.assignment.clip.as_deref(), Some("Correr"));
            assert_eq!(outcome.assignment.auto_play, Some(true));
            std::fs::write(path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
        }
        for path in &paths {
            let reopened: SceneDocument =
                serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            assert!(find_unlinked_stanley_refs(&reopened).is_empty());
            assert_eq!(player_clip_value(&reopened).as_deref(), Some("Correr"));
            let clip = reopened.animation_clip("Correr").expect("Correr persisted");
            assert_eq!(clip.frames, run_frame_rects());
            assert_eq!(clip.atlas, "movimiento.png");
            assert_eq!(clip.frame_duration_ms, 50);
            assert!(clip.loop_);
            assert_eq!(
                clip.markers,
                vec![AnimationMarker {
                    name: "paso".to_string(),
                    elapsed_ms: 0
                }]
            );
            assert!(run_clip_export_blockers(&reopened).is_empty());
        }
        println!("e302-trace AC1 four rooms detected+linked+reopened ok");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // AC4 / INT-E3-02 (pure domain): Correr original indices
    // 0, 1, 11, 0 at ticks 0, 3, 35, 36; the zero marker fires
    // once per loop wrap, never at load (0→0) or seek (same ms).
    #[test]
    fn e302_correr_ticks_indices_and_zero_marker() {
        let clip = correr_clip(run_frame_duration_ms());
        clip.validate().unwrap();
        for (tick, expected) in [(0_u64, 0_usize), (3, 1), (35, 11), (36, 0)] {
            assert_eq!(
                clip.frame_index_at(tick_elapsed_ms(tick)),
                Some(expected),
                "tick {tick}"
            );
        }
        // Rects follow cell identity 24, 25, 35, 24.
        assert_eq!(clip.frame_at(tick_elapsed_ms(0)), Some(atlas_cell_rect(24)));
        assert_eq!(clip.frame_at(tick_elapsed_ms(3)), Some(atlas_cell_rect(25)));
        assert_eq!(
            clip.frame_at(tick_elapsed_ms(35)),
            Some(atlas_cell_rect(35))
        );
        assert_eq!(
            clip.frame_at(tick_elapsed_ms(36)),
            Some(atlas_cell_rect(24))
        );
        assert_eq!(
            atlas_cell_rect(24),
            AtlasRect {
                x: 0,
                y: 384,
                w: 160,
                h: 128
            }
        );
        // Load: no advance, no crossing. Seek: prev == new, none.
        assert!(clip.marker_crossings(0, 0).is_empty());
        assert!(clip.marker_crossings(583, 583).is_empty());
        // Crossing the wrap fires `paso` exactly once per lap.
        assert_eq!(clip.marker_crossings(583, 600), vec!["paso".to_string()]);
        assert_eq!(clip.marker_crossings(600, 1200), vec!["paso".to_string()]);
        assert_eq!(clip.cycle_duration_ms(), 600);
        println!("e302-trace AC4 ticks 0/3/35/36 -> 0/1/11/0, paso once per lap ok");
    }

    // AC2 + REF-SPI-03: marker at the second frame keeps its
    // absolute time across a common-duration change; a change
    // stranding it outside the cycle rejects and writes
    // nothing (source preserved).
    #[test]
    fn e302_second_frame_marker_and_duration_policy() {
        let mut doc = room_doc("muelle");
        link_stanley_run_clip(&mut doc, "player").unwrap();
        let previous = add_run_marker_at_frame(&mut doc, "huella", 1).unwrap();
        assert_eq!(previous.unwrap().markers.len(), 1, "only paso before");
        let clip = doc.animation_clip("Correr").unwrap();
        assert_eq!(
            clip.markers
                .iter()
                .find(|m| m.name == "huella")
                .unwrap()
                .elapsed_ms,
            50,
            "second frame starts at 50 ms"
        );
        // Common duration 50 -> 100 ms: absolute 50 ms kept.
        set_run_frame_duration(&mut doc, 100).unwrap();
        let clip = doc.animation_clip("Correr").unwrap();
        assert_eq!(clip.frame_duration_ms, 100);
        assert_eq!(clip.cycle_duration_ms(), 1200);
        assert_eq!(
            clip.markers
                .iter()
                .find(|m| m.name == "huella")
                .unwrap()
                .elapsed_ms,
            50
        );
        assert_eq!(clip.marker_crossings(0, 100), vec!["huella".to_string()]);
        // 4 ms frames: cycle 48 ms < marker 50 ms -> rejected,
        // definition untouched (still 100 ms, marker intact).
        let err = set_run_frame_duration(&mut doc, 4).unwrap_err();
        assert_eq!(
            err,
            ClipLinkError::MarkerOutsideCycle {
                clip: "Correr".to_string(),
                marker: "huella".to_string(),
                elapsed_ms: 50,
                cycle_ms: 48,
            }
        );
        let clip = doc.animation_clip("Correr").unwrap();
        assert_eq!(clip.frame_duration_ms, 100);
        assert!(clip.markers.iter().any(|m| m.name == "huella"));
        // Unknown frame rejects without writing either.
        let err = add_run_marker_at_frame(&mut doc, "x", 12).unwrap_err();
        assert!(matches!(err, ClipLinkError::InvalidClip(_)), "{err}");
        println!("e302-trace AC2/REF-SPI-03 marker absolute policy ok");
    }

    // AC2 undo: restoring the previous definition and binding
    // brings back the exact previous sequence.
    #[test]
    fn e302_undo_restores_previous_sequence() {
        let mut doc = room_doc("muelle");
        link_stanley_run_clip(&mut doc, "player").unwrap();
        let before_clip = doc.animation_clip("Correr").unwrap();
        let before_values = serde_json::to_value(&doc).unwrap();
        let prev_marker = add_run_marker_at_frame(&mut doc, "huella", 1).unwrap();
        let prev_duration = set_run_frame_duration(&mut doc, 100).unwrap();
        let changed = doc.animation_clip("Correr").unwrap();
        // Sequences differ: at 100 ms before=frame2, after=frame1.
        assert_eq!(before_clip.frame_index_at(100), Some(2));
        assert_eq!(changed.frame_index_at(100), Some(1));
        restore_run_clip_definition(&mut doc, &prev_duration);
        restore_run_clip_definition(&mut doc, &prev_marker);
        assert_eq!(doc.animation_clip("Correr").unwrap(), before_clip);
        assert_eq!(serde_json::to_value(&doc).unwrap(), before_values);
        println!("e302-trace AC2 undo restores previous sequence ok");
    }

    // AC3 negative controls: unlinking signals actor and field
    // (and undo re-links); linking a missing actor names both
    // and writes nothing; an irregular atlas piece blocks the
    // export gate without dropping the authored source.
    #[test]
    fn e302_unlink_and_irregular_piece_negative_controls() {
        let mut doc = room_doc("muelle");
        link_stanley_run_clip(&mut doc, "player").unwrap();
        let report = unlink_stanley_clip(&mut doc, "player").unwrap();
        assert_eq!(report.previous_clip.as_deref(), Some("Correr"));
        assert_eq!(player_clip_value(&doc), None);
        let refs = find_unlinked_stanley_refs(&doc);
        assert_eq!(refs.len(), 1);
        let diagnostic = refs[0].diagnostic();
        assert!(diagnostic.contains("player"), "{diagnostic}");
        assert!(diagnostic.contains("editor.Sprite2D.clip"), "{diagnostic}");
        assert!(diagnostic.contains("Sin clip vinculado"), "{diagnostic}");
        // Definition survives the disconnect; undo re-links.
        assert!(doc.animation_clip("Correr").is_some());
        restore_clip_assignment(&mut doc, "player", &report).unwrap();
        assert_eq!(player_clip_value(&doc).as_deref(), Some("Correr"));

        let clips_before = doc.animation_clips();
        let err = link_stanley_run_clip(&mut doc, "ghost").unwrap_err();
        let message = err.to_string();
        assert!(
            matches!(err, ClipLinkError::MissingSpriteField { .. }),
            "{err:?}"
        );
        assert!(message.contains("ghost"), "{message}");
        assert!(message.contains("editor.Sprite2D.clip"), "{message}");
        assert_eq!(doc.animation_clips(), clips_before, "nothing written");

        // Irregular piece: frame 3 overflows the atlas width.
        let mut bad = correr_clip(run_frame_duration_ms());
        bad.frames[3] = AtlasRect {
            x: 1200,
            y: 384,
            w: 160,
            h: 128,
        };
        doc.upsert_animation_clip(bad);
        let blockers = run_clip_export_blockers(&doc);
        assert_eq!(blockers.len(), 1, "{blockers:?}");
        assert!(
            matches!(&blockers[0], ClipLinkError::FrameOutsideAtlas { clip, frame_index: 3, .. } if clip == "Correr"),
            "{:?}",
            blockers[0]
        );
        // Source preserved: the authored (bad) definition is
        // still intact for repair; nothing was dropped.
        assert_eq!(doc.animation_clip("Correr").unwrap().frames[3].x, 1200);

        // Zero-size piece blocks through clip validation.
        let mut doc2 = room_doc("muelle");
        link_stanley_run_clip(&mut doc2, "player").unwrap();
        let mut bad2 = correr_clip(run_frame_duration_ms());
        bad2.frames[0].w = 0;
        doc2.upsert_animation_clip(bad2);
        let blockers = run_clip_export_blockers(&doc2);
        assert_eq!(blockers.len(), 1, "{blockers:?}");
        assert!(matches!(&blockers[0], ClipLinkError::InvalidClip(m) if m.contains("zero size")));
        println!("e302-trace AC3 unlink signal + irregular piece blocked ok");
    }

    #[derive(Debug, Hash, PartialEq, Eq, Clone)]
    struct E302Chain;

    impl bevy::ecs::schedule::ScheduleLabel for E302Chain {
        fn dyn_clone(&self) -> Box<dyn bevy::ecs::schedule::ScheduleLabel + 'static> {
            Box::new(self.clone())
        }
    }

    fn e302_app() -> (App, bevy::prelude::Entity) {
        let mut app = App::new();
        app.init_resource::<Assets<Image>>();
        app.init_resource::<SpriteImageCache>();
        app.init_resource::<SpriteDiagnostics>();
        app.init_resource::<AnimationPlayback>();
        app.init_resource::<PlayMode>();
        app.world_mut().insert_resource(Time::<Virtual>::default());
        app.world_mut().insert_resource(Time::<()>::default());
        app.edit_schedule(E302Chain, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        app.add_systems(E302Chain, advance_animation_clips);
        let binding = AnimationBinding {
            clip_name: "Correr".to_string(),
            auto_play: true,
            authored_asset: "stanley.png".to_string(),
            authored_image: Handle::default(),
            authored_color: Color::WHITE,
            authored_custom_size: None,
            clips: vec![correr_clip(run_frame_duration_ms())],
        };
        let entity = app
            .world_mut()
            .spawn((
                SceneStableId("player".to_string()),
                binding,
                Sprite::default(),
            ))
            .id();
        (app, entity)
    }

    fn e302_frame(app: &mut App, millis: u64) {
        use std::time::Duration;
        app.world_mut()
            .get_resource_mut::<Time<Virtual>>()
            .unwrap()
            .advance_by(Duration::from_millis(millis));
        app.world_mut()
            .get_resource_mut::<Time<()>>()
            .unwrap()
            .advance_by(Duration::from_millis(millis));
        app.world_mut().run_schedule(E302Chain);
    }

    fn e302_queue(app: &mut App, request: AnimRequest) {
        app.world_mut()
            .resource_mut::<AnimationPlayback>()
            .queue(request);
    }

    fn e302_rect(app: &App, entity: bevy::prelude::Entity) -> Option<Rect> {
        app.world().get::<Sprite>(entity).unwrap().rect
    }

    fn e302_state(app: &App) -> Option<AnimPlaybackState> {
        app.world()
            .resource::<AnimationPlayback>()
            .states
            .get("player")
            .cloned()
    }

    // AC2 (Play system vs player pure functions) + AC4 at the
    // playback system + UI-S14 isolated preview + UI-S13 temp
    // preview keeps the saved-doc warning. The schedule holds
    // ONLY the animation system: no physics, no document write.
    #[test]
    fn e302_preview_matches_player_sequence_without_touching_doc() {
        // UI-S13: previewing a temporary (unlinked) clip does
        // not clear the saved warning — the doc stays unlinked.
        let mut doc = room_doc("muelle");
        let doc_before = serde_json::to_value(&doc).unwrap();
        assert_eq!(find_unlinked_stanley_refs(&doc).len(), 1);

        let (mut app, entity) = e302_app();
        // No state yet: auto-play binding posters frame 0.
        e302_frame(&mut app, 0);
        assert_eq!(
            e302_rect(&app, entity),
            Some(Rect::new(0.0, 384.0, 160.0, 512.0))
        );
        assert!(e302_state(&app).is_none());

        e302_queue(
            &mut app,
            AnimRequest::Start {
                entity: "player".into(),
            },
        );
        e302_frame(&mut app, 0);
        let state = e302_state(&app).expect("playing after Start");
        assert_eq!(state.marker_fires, 0, "never fires at load");
        assert_eq!(
            e302_rect(&app, entity),
            Some(Rect::new(0.0, 384.0, 160.0, 512.0))
        );

        // Tick 3 (50 ms): frame 1 = cell 25.
        e302_frame(&mut app, 50);
        assert_eq!(
            e302_rect(&app, entity),
            Some(Rect::new(160.0, 384.0, 320.0, 512.0))
        );

        // Tick 35 (583 ms): frame 11 = cell 35.
        e302_frame(&mut app, 533);
        assert_eq!(
            e302_rect(&app, entity),
            Some(Rect::new(480.0, 512.0, 640.0, 640.0))
        );
        assert_eq!(e302_state(&app).unwrap().marker_fires, 0);

        // Seek to the same instant: rebased, still silent.
        e302_queue(
            &mut app,
            AnimRequest::Seek {
                entity: "player".into(),
                elapsed_ms: 583.0,
            },
        );
        e302_frame(&mut app, 0);
        assert_eq!(
            e302_state(&app).unwrap().marker_fires,
            0,
            "never fires at seek"
        );
        assert_eq!(
            e302_rect(&app, entity),
            Some(Rect::new(480.0, 512.0, 640.0, 640.0))
        );

        // Tick 36 (600 ms): wrap fires `paso` exactly once.
        e302_frame(&mut app, 17);
        let state = e302_state(&app).unwrap();
        assert_eq!(state.marker_fires, 1);
        assert_eq!(state.last_marker.as_deref(), Some("paso"));
        assert_eq!(
            e302_rect(&app, entity),
            Some(Rect::new(0.0, 384.0, 160.0, 512.0))
        );

        // Paused: frozen clock, no duplicate firing.
        e302_queue(
            &mut app,
            AnimRequest::Pause {
                entity: "player".into(),
            },
        );
        e302_frame(&mut app, 100);
        assert_eq!(e302_state(&app).unwrap().marker_fires, 1);
        assert_eq!(
            e302_rect(&app, entity),
            Some(Rect::new(0.0, 384.0, 160.0, 512.0))
        );

        // Stop: state dropped, poster (frame 0) remains.
        e302_queue(
            &mut app,
            AnimRequest::Stop {
                entity: "player".into(),
            },
        );
        e302_frame(&mut app, 0);
        assert!(e302_state(&app).is_none());
        assert_eq!(
            e302_rect(&app, entity),
            Some(Rect::new(0.0, 384.0, 160.0, 512.0))
        );

        // Player path (pure functions over the same definition)
        // agrees at every tick of AC4.
        let clip = correr_clip(run_frame_duration_ms());
        for (tick, expected) in [
            (0_u64, Rect::new(0.0, 384.0, 160.0, 512.0)),
            (3, Rect::new(160.0, 384.0, 320.0, 512.0)),
            (35, Rect::new(480.0, 512.0, 640.0, 640.0)),
            (36, Rect::new(0.0, 384.0, 160.0, 512.0)),
        ] {
            let frame = clip.frame_at(tick_elapsed_ms(tick)).unwrap();
            assert_eq!(
                Rect::new(
                    frame.x as f32,
                    frame.y as f32,
                    (frame.x + frame.w) as f32,
                    (frame.y + frame.h) as f32
                ),
                expected,
                "tick {tick}"
            );
        }

        // UI-S14 isolation: the preview never wrote the doc.
        assert_eq!(serde_json::to_value(&doc).unwrap(), doc_before);
        assert_eq!(
            find_unlinked_stanley_refs(&doc).len(),
            1,
            "saved warning kept"
        );
        link_stanley_run_clip(&mut doc, "player").unwrap();
        assert!(find_unlinked_stanley_refs(&doc).is_empty());
        println!("e302-trace AC2/AC4/UI-S13/UI-S14 preview==player, doc untouched ok");
    }

    // REF-TP-10 + AC2 (pixel & pivot in the room): native
    // projection of the linked actor posters atlas cell 24 and
    // applies the authored pivot as the Anchor component.
    #[test]
    fn e302_projection_posters_cell24_with_authored_pivot() {
        use editor_model::component::ComponentInstance;
        use editor_model::ids::SceneAssetLocalId;
        use editor_model::scene_asset::{SceneAssetEntity, SceneAssetRole};
        use editor_model::schema::ComponentTypeId;

        let clip = correr_clip(run_frame_duration_ms());
        let mut extension = std::collections::BTreeMap::new();
        extension.insert(
            ANIMATION_CLIPS_KEY.to_string(),
            serde_json::to_value(vec![clip]).unwrap(),
        );
        let asset_doc = SceneAssetDocument {
            asset_id: "main".to_string(),
            logical_path: "scenes/main.scene.json".to_string(),
            role: SceneAssetRole::Level,
            version: 1,
            entities: vec![SceneAssetEntity {
                local_id: SceneAssetLocalId::new("player"),
                local_path: "player".to_string(),
                name: "Stanley".to_string(),
                components: vec![
                    ComponentInstance {
                        type_id: ComponentTypeId::new("editor.Transform2D"),
                        values: serde_json::json!({"translation": {"x": -270.0, "y": -116.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}),
                    },
                    ComponentInstance {
                        type_id: ComponentTypeId::new("editor.Sprite2D"),
                        values: serde_json::json!({"asset": "stanley.png", "clip": "Correr", "clip_auto_play": true, "anchor": "BottomCenter", "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}}),
                    },
                ],
                extension_data: Default::default(),
            }],
            relationships: Vec::new(),
            layers: Vec::new(),
            exposed_properties: Vec::new(),
            metadata: Default::default(),
            extension_data: extension,
        };
        let mut world = World::new();
        world.insert_resource(Assets::<Image>::default());
        let entity = world.spawn_empty().id();
        project_window_sprites(&mut world, &asset_doc, &[entity]);
        let sprite = world.get::<Sprite>(entity).expect("projected sprite");
        assert_eq!(
            sprite.rect,
            Some(Rect::new(0.0, 384.0, 160.0, 512.0)),
            "cell 24 poster"
        );
        let binding = world.get::<AnimationBinding>(entity).expect("clip binding");
        assert_eq!(binding.clip_name, "Correr");
        let anchor = world.get::<Anchor>(entity).expect("authored pivot applied");
        assert_eq!(
            anchor.0,
            Vec2::new(0.0, -0.5),
            "BottomCenter pivot preserved"
        );
        println!("e302-trace REF-TP-10/AC2 projection cell24 + pivot ok");
    }
}
