//! Animation clip definitions over a regular atlas (TASK-59, B20-04).
//!
//! A clip is a named, scene-level definition: an atlas image reference, an
//! ordered list of frame rectangles inside that atlas, a per-frame duration
//! and a loop flag. Clips are pure data — playback state is ephemeral preview
//! state and never persisted (see `preview_runtime` in `editor-bevy`).
//!
//! Persistence: clips ride inside `SceneDocument.extension_data` under the
//! optional `animation_clips` key. Scenes without the key load as having no
//! clips, and the key is omitted from serialization when the list is empty,
//! so the scene format is unchanged for documents that never use clips
//! (ADR-0046 rule 2: unknown fields are preserved, never stripped).

use serde::{Deserialize, Serialize};

use crate::document::SceneDocument;
use crate::error_code::ErrorCode;

/// Extension-bag key under which the scene-level clip list is stored.
pub const ANIMATION_CLIPS_KEY: &str = "animation_clips";

/// One frame rectangle inside an atlas image, authored from the top-left
/// corner in pixels (same convention as `TilesetMetadata` tile grids).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtlasRect {
    /// X coordinate of the frame origin in the atlas image.
    pub x: u32,
    /// Y coordinate of the frame origin in the atlas image.
    pub y: u32,
    /// Frame width in pixels.
    pub w: u32,
    /// Frame height in pixels.
    pub h: u32,
}

/// A timed marker inside a clip (TASK-60): when playback naturally advances
/// across `elapsed_ms`, the marker crosses and an event becomes available to
/// logic (`sensor.animation_marker`). Markers are pure authored data;
/// scenes written before TASK-60 simply have none (serde default).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationMarker {
    /// Marker name referenced by logic sensors (unique within the clip).
    pub name: String,
    /// Playback time of the crossing, in milliseconds from clip start.
    /// Must be inside the clip cycle (`validate` enforces it).
    pub elapsed_ms: u32,
}

/// A named animation over a regular atlas image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationClip {
    /// Clip name referenced by entities (e.g. `"idle"`, `"walk"`).
    pub name: String,
    /// Atlas asset reference (same id space as `editor.Sprite2D.asset`).
    /// Empty means "use the sprite's own asset image".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub atlas: String,
    /// Ordered frame rectangles inside the atlas.
    pub frames: Vec<AtlasRect>,
    /// Duration every frame stays visible, in milliseconds.
    pub frame_duration_ms: u32,
    /// Whether playback wraps to the first frame after the last one.
    #[serde(rename = "loop", default)]
    pub loop_: bool,
    /// Timed markers crossed during natural playback (TASK-60). Absent in
    /// scenes written before; the key is omitted from serialization when
    /// empty so inherited scenes keep their exact previous shape.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<AnimationMarker>,
}

impl AnimationClip {
    /// Build a clip whose frames tile a regular grid row-major, mirroring
    /// `TilesetMetadata` (`tile_width`/`tile_height`/`columns`/`spacing`):
    /// frame `i` sits at column `i % columns`, row `i / columns`, offset by
    /// `(tile + spacing)` per cell.
    #[allow(clippy::too_many_arguments)]
    pub fn regular_grid(
        name: impl Into<String>,
        atlas: impl Into<String>,
        tile_width: u32,
        tile_height: u32,
        columns: u32,
        spacing: u32,
        frame_count: u32,
        frame_duration_ms: u32,
        loop_: bool,
    ) -> Self {
        let columns = columns.max(1);
        let frames = (0..frame_count)
            .map(|i| AtlasRect {
                x: (i % columns) * (tile_width + spacing),
                y: (i / columns) * (tile_height + spacing),
                w: tile_width,
                h: tile_height,
            })
            .collect();
        Self {
            name: name.into(),
            atlas: atlas.into(),
            frames,
            frame_duration_ms,
            loop_,
            markers: Vec::new(),
        }
    }

    /// Validate the clip for authoring/persistence. Returns a human-readable
    /// reason on the first problem found.
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("animation clip name must not be empty".to_string());
        }
        if self.frames.is_empty() {
            return Err(format!(
                "animation clip '{}' must define at least one frame",
                self.name
            ));
        }
        if self.frame_duration_ms == 0 {
            return Err(format!(
                "animation clip '{}' frame duration must be greater than zero",
                self.name
            ));
        }
        for (i, frame) in self.frames.iter().enumerate() {
            if frame.w == 0 || frame.h == 0 {
                return Err(format!(
                    "animation clip '{}' frame {} has zero size",
                    self.name, i
                ));
            }
        }
        let cycle_ms = self.cycle_duration_ms();
        let mut seen: Vec<&str> = Vec::new();
        for marker in &self.markers {
            let marker_name = marker.name.trim();
            if marker_name.is_empty() {
                return Err(format!(
                    "animation clip '{}' has a marker with an empty name",
                    self.name
                ));
            }
            if seen.contains(&marker_name) {
                return Err(format!(
                    "animation clip '{}' has duplicate marker '{}'",
                    self.name, marker_name
                ));
            }
            seen.push(marker_name);
            if u64::from(marker.elapsed_ms) >= cycle_ms {
                return Err(format!(
                    "animation clip '{}' marker '{}' at {} ms is outside the clip cycle ({} ms)",
                    self.name, marker_name, marker.elapsed_ms, cycle_ms
                ));
            }
        }
        Ok(())
    }

    /// Duration of one full playback cycle in milliseconds (sum of every
    /// frame). Zero for empty clips or a zero frame duration, mirroring
    /// `frame_index_at`'s total-function treatment of unusable clips.
    pub fn cycle_duration_ms(&self) -> u64 {
        u64::from(self.frame_duration_ms) * self.frames.len() as u64
    }

    /// Marker names crossed while playback advances naturally from
    /// `prev_ms` to `new_ms` (both since clip start, TASK-60 semantics):
    ///
    /// - The interval is half-open `(prev, new]`: a marker exactly at
    ///   `prev` does not refire; a marker exactly at `new` fires.
    /// - Looping clips fire once per lap: event times are
    ///   `k * cycle + elapsed_ms` for every lap `k`, so an advance spanning
    ///   several laps fires once per lap per marker, in crossing order.
    ///   A marker at 0 therefore fires at each wrap, never at start
    ///   (`prev == 0` excludes the `t == 0` event).
    /// - Non-looping clips fire at most once per marker, at its single
    ///   event time.
    /// - Seek is NOT this function's concern: callers that teleport the
    ///   clock (scrubbing) must not route the jump through the interval;
    ///   they rebase `prev` to the seek target so jumped-over markers
    ///   never fire (see the TASK-60 spec doc).
    pub fn marker_crossings(&self, prev_ms: u64, new_ms: u64) -> Vec<String> {
        if new_ms <= prev_ms || self.markers.is_empty() {
            return Vec::new();
        }
        let cycle_ms = self.cycle_duration_ms();
        if cycle_ms == 0 {
            return Vec::new();
        }
        let mut events: Vec<(u64, &str)> = Vec::new();
        for marker in &self.markers {
            let at = u64::from(marker.elapsed_ms);
            if self.loop_ {
                // Smallest lap k >= 0 with k*cycle + at > prev_ms.
                let mut t = if at > prev_ms {
                    at
                } else {
                    at + ((prev_ms - at) / cycle_ms + 1) * cycle_ms
                };
                while t <= new_ms {
                    events.push((t, marker.name.as_str()));
                    t += cycle_ms;
                }
            } else if at > prev_ms && at <= new_ms {
                events.push((at, marker.name.as_str()));
            }
        }
        events.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
        events
            .into_iter()
            .map(|(_, name)| name.to_string())
            .collect()
    }

    /// Frame index visible at `elapsed_ms` since playback started.
    ///
    /// Looping clips wrap with modulo; non-looping clips clamp to the last
    /// frame. An empty clip has no visible frame; a zero duration is treated
    /// as "hold the first frame" (such clips fail `validate` — this keeps
    /// the pure function total for preview code paths).
    pub fn frame_index_at(&self, elapsed_ms: u64) -> Option<usize> {
        if self.frames.is_empty() {
            return None;
        }
        if self.frame_duration_ms == 0 {
            return Some(0);
        }
        let raw = (elapsed_ms / u64::from(self.frame_duration_ms)) as usize;
        if self.loop_ {
            Some(raw % self.frames.len())
        } else {
            Some(raw.min(self.frames.len() - 1))
        }
    }

    /// Frame rectangle visible at `elapsed_ms` since playback started.
    pub fn frame_at(&self, elapsed_ms: u64) -> Option<AtlasRect> {
        self.frame_index_at(elapsed_ms).map(|idx| self.frames[idx])
    }

    /// True when a non-looping clip has run past its last frame. Looping
    /// clips never finish.
    pub fn is_finished(&self, elapsed_ms: u64) -> bool {
        if self.loop_ || self.frames.is_empty() || self.frame_duration_ms == 0 {
            return false;
        }
        elapsed_ms >= u64::from(self.frame_duration_ms) * self.frames.len() as u64
    }
}

/// Outcome of [`SceneDocument::rename_animation_clip_cascade`] (TASK-412).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipRenameReport {
    /// Whether the clip definition was actually renamed (`false` for the
    /// same-name no-op, which leaves the document untouched).
    pub renamed: bool,
    /// Canonical (trimmed) name after the operation; the old name on a no-op.
    pub new_name: String,
    /// Entities whose `editor.Sprite2D` `clip` binding named the old clip
    /// and now name the new one (each entity listed once, document order).
    pub linked_entities: Vec<String>,
    /// Placed Scene Instances touched in the same mutation (instance
    /// components or `editor.Sprite2D.clip` overrides, document order).
    pub linked_instances: Vec<String>,
}

/// Why a clip rename was rejected. Display strings are the model's
/// long-standing rename messages, preserved verbatim for the GUI bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipRenameError {
    /// The new name is empty after trimming.
    EmptyName,
    /// No clip carries the old name.
    NotFound(String),
    /// Another clip already carries the (trimmed) new name.
    AlreadyExists(String),
}

impl std::fmt::Display for ClipRenameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClipRenameError::EmptyName => {
                write!(f, "animation clip name must not be empty")
            }
            ClipRenameError::NotFound(name) => {
                write!(f, "animation clip '{name}' not found")
            }
            ClipRenameError::AlreadyExists(name) => {
                write!(f, "animation clip '{name}' already exists")
            }
        }
    }
}

impl std::error::Error for ClipRenameError {}

/// Outcome of [`SceneDocument::remove_animation_clip_cascade`] (TASK-419).
#[derive(Debug, Clone, PartialEq)]
pub struct ClipDeleteReport {
    /// The definition that was removed (undo payload: re-upsert it).
    pub removed_clip: AnimationClip,
    /// Entities whose `editor.Sprite2D` `clip` binding named the removed
    /// clip and were unbound in the same mutation (each entity listed
    /// once, document order).
    pub linked_entities: Vec<String>,
    /// Placed Scene Instances unbound in the same mutation (instance
    /// components or `editor.Sprite2D.clip` overrides, document order).
    pub linked_instances: Vec<String>,
    /// Per linked entity, keyed by entity id: the `clip_auto_play` of
    /// its first bound Sprite2D component before deletion (`None` =
    /// key absent or non-bool). Undo payload component: re-upsert
    /// `removed_clip`, then re-assign each linked entity this clip
    /// with this auto-play value to restore its binding exactly.
    pub previous_autoplays: std::collections::BTreeMap<String, Option<bool>>,
}

/// Why a clip delete was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipDeleteError {
    /// No clip carries the name.
    NotFound(String),
}

impl std::fmt::Display for ClipDeleteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClipDeleteError::NotFound(name) => {
                write!(f, "animation clip '{name}' not found")
            }
        }
    }
}

impl std::error::Error for ClipDeleteError {}

/// Outcome of [`SceneDocument::assign_animation_clip`] (TASK-419).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipAssignReport {
    /// `clip` value before the operation (`None` = was unassigned).
    pub previous_clip: Option<String>,
    /// `clip_auto_play` before the operation (`None` = key absent or
    /// non-bool). Together with `previous_clip` this is the undo
    /// payload: re-assign it (or clear) to restore.
    pub previous_auto_play: Option<bool>,
    /// Canonical (trimmed) clip assigned by the operation; `None` on
    /// clear.
    pub clip: Option<String>,
    /// Auto-play written by the operation (`Some` on assign, `None`
    /// on clear, which removes both keys).
    pub auto_play: Option<bool>,
}

/// Why a clip assignment was rejected. Validation order is the
/// model's: clip defined, then entity exists, then the entity has a
/// Sprite2D component whose values are a JSON object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipAssignError {
    /// The (trimmed) clip name is not defined in this document.
    ClipNotFound(String),
    /// No entity carries the id.
    EntityNotFound(String),
    /// The entity has no `editor.Sprite2D` component.
    NoSprite2d(String),
    /// The Sprite2D component's values are not a JSON object.
    ValuesNotObject(String),
}

impl std::fmt::Display for ClipAssignError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClipAssignError::ClipNotFound(name) => {
                write!(f, "animation clip '{name}' not found")
            }
            ClipAssignError::EntityNotFound(id) => write!(f, "entity '{id}' not found"),
            ClipAssignError::NoSprite2d(id) => {
                write!(f, "entity '{id}' has no editor.Sprite2D component")
            }
            ClipAssignError::ValuesNotObject(id) => {
                write!(f, "entity '{id}' Sprite2D values are not a JSON object")
            }
        }
    }
}

impl std::error::Error for ClipAssignError {}

/// Shared public projection of an animation-clip rejection
/// (TASK-795).
///
/// The single mapping from a model-level clip rejection onto the
/// public `{code, message}` vocabulary every surface exposes: the
/// native `SceneService` (the `SemanticError` objects CLI/MCP/SDK
/// wrap) and the graphic-session animation lane in the WASM bridge
/// (`preview_animation` TASK-795 lane), following the TASK-796
/// `AssetCommandPublicError` pattern. Keeping the projection here
/// (the root crate, cross-target) lets both surfaces share it
/// instead of maintaining two match arms that could drift.
///
/// `message` is byte-identical to the `SemanticError` message the
/// native service produces for the same rejection: `not_found`
/// carries `scene not found: {id}` and `invalid_input` carries the
/// domain cause verbatim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnimClipPublicError {
    /// Target clip/entity/marker does not exist aligned with the
    /// native `not_found` id.
    NotFound(String),
    /// Caller/state rejection (`invalid_input`); carries the domain
    /// cause verbatim.
    InvalidInput(String),
}

impl AnimClipPublicError {
    /// `not_found` rejection naming the missing clip/entity/marker.
    pub fn not_found(id: impl Into<String>) -> Self {
        Self::NotFound(id.into())
    }

    /// `invalid_input` rejection carrying the domain cause verbatim.
    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::InvalidInput(message.into())
    }

    /// Map a model [`ClipAssignError`] onto the public projection,
    /// in the native service's order (clip/entity existence first,
    /// then shape rejections as `invalid_input`).
    pub fn from_clip_assign_error(error: &ClipAssignError) -> Self {
        match error {
            ClipAssignError::ClipNotFound(id) | ClipAssignError::EntityNotFound(id) => {
                Self::NotFound(id.clone())
            }
            other => Self::InvalidInput(other.to_string()),
        }
    }

    /// Stable machine-readable code.
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::NotFound(_) => ErrorCode::NotFound,
            Self::InvalidInput(_) => ErrorCode::InvalidInput,
        }
    }

    /// Human-readable message, identical to the native
    /// `SemanticError` message for the same rejection.
    pub fn message(&self) -> String {
        match self {
            Self::NotFound(id) => format!("scene not found: {id}"),
            Self::InvalidInput(message) => message.clone(),
        }
    }

    /// Public `{code, message}` error object for surface envelopes.
    pub fn error_object(&self) -> serde_json::Value {
        serde_json::json!({ "code": self.code().as_str(), "message": self.message() })
    }
}

impl SceneDocument {
    /// All animation clips stored with this scene (empty when the optional
    /// key is absent or malformed — malformed data never breaks loading).
    pub fn animation_clips(&self) -> Vec<AnimationClip> {
        match self.extension_data.get(ANIMATION_CLIPS_KEY) {
            Some(value) => serde_json::from_value(value.clone()).unwrap_or_default(),
            None => Vec::new(),
        }
    }

    /// The clip named `name`, if the scene defines one.
    pub fn animation_clip(&self, name: &str) -> Option<AnimationClip> {
        self.animation_clips()
            .into_iter()
            .find(|clip| clip.name == name)
    }

    /// Replace the whole clip list. An empty list removes the key so scenes
    /// that never use clips serialize exactly as before.
    pub fn set_animation_clips(&mut self, clips: Vec<AnimationClip>) {
        if clips.is_empty() {
            self.extension_data.remove(ANIMATION_CLIPS_KEY);
        } else if let Ok(value) = serde_json::to_value(&clips) {
            self.extension_data
                .insert(ANIMATION_CLIPS_KEY.to_string(), value);
        }
    }

    /// Insert `clip`, replacing any clip with the same name (authoring edit
    /// semantics: redefining a name redefines the clip for every user).
    pub fn upsert_animation_clip(&mut self, clip: AnimationClip) {
        let mut clips = self.animation_clips();
        match clips.iter_mut().find(|c| c.name == clip.name) {
            Some(existing) => *existing = clip,
            None => clips.push(clip),
        }
        self.set_animation_clips(clips);
    }

    /// Rename the clip named `old_name` to `new_name` (TASK-94), preserving
    /// the definition (frames, atlas, duration, loop and markers) and its
    /// position in the list — only the `name` field changes. The new name
    /// is trimmed before use. Returns `Ok(true)` when a rename happened,
    /// `Ok(false)` when `new_name` is already the clip's name (no-op), and
    /// an `Err` when the old clip does not exist, the new name is empty,
    /// or another clip already uses it; on `Err` the list is untouched.
    /// Bindings that reference clips by name (entity Sprite2D `clip`
    /// values, instance overrides) are NOT updated here; callers that
    /// rename a definition in a live document should use
    /// [`Self::rename_animation_clip_cascade`], the shared semantics
    /// both adapters delegate to (TASK-412).
    pub fn rename_animation_clip(
        &mut self,
        old_name: &str,
        new_name: &str,
    ) -> Result<bool, String> {
        let new_name = new_name.trim();
        if new_name.is_empty() {
            return Err("animation clip name must not be empty".to_string());
        }
        let mut clips = self.animation_clips();
        let Some(index) = clips.iter().position(|clip| clip.name == old_name) else {
            return Err(format!("animation clip '{old_name}' not found"));
        };
        if new_name == old_name {
            return Ok(false);
        }
        if clips.iter().any(|clip| clip.name == new_name) {
            return Err(format!("animation clip '{new_name}' already exists"));
        }
        clips[index].name = new_name.to_string();
        self.set_animation_clips(clips);
        Ok(true)
    }

    /// Rename a clip and every by-name binding inside this document in
    /// one mutation (TASK-412): the definition via
    /// [`Self::rename_animation_clip`], entity `editor.Sprite2D` `clip`
    /// values, Scene Instance `editor.Sprite2D` instance components and
    /// `editor.Sprite2D.clip` component overrides (live and orphaned).
    /// This is the single shared rename semantics: the GUI WASM bridge
    /// and the native `SceneService` both delegate here, so neither
    /// adapter re-implements the propagation rules (TASK-94 propagation
    /// moved down from `preview_runtime`). Logic-graph assets are
    /// separate documents and are never rewritten here.
    ///
    /// Validation order is the model's: empty (trimmed) new name, then
    /// missing old name, then the same-name no-op (`renamed == false`,
    /// document untouched), then a name already taken by another clip.
    /// On error the document is untouched. Renaming back with the
    /// inverse pair restores the document exactly (undo payload).
    pub fn rename_animation_clip_cascade(
        &mut self,
        old_name: &str,
        new_name: &str,
    ) -> Result<ClipRenameReport, ClipRenameError> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err(ClipRenameError::EmptyName);
        }
        if self.animation_clip(old_name).is_none() {
            return Err(ClipRenameError::NotFound(old_name.to_string()));
        }
        if trimmed == old_name {
            return Ok(ClipRenameReport {
                renamed: false,
                new_name: old_name.to_string(),
                linked_entities: Vec::new(),
                linked_instances: Vec::new(),
            });
        }
        if self.animation_clip(trimmed).is_some() {
            return Err(ClipRenameError::AlreadyExists(trimmed.to_string()));
        }
        // Pre-validation mirrors `rename_animation_clip`'s checks in the
        // same order, so the definition rename cannot fail here.
        let renamed = self
            .rename_animation_clip(old_name, trimmed)
            .expect("cascade pre-validation mirrors rename_animation_clip");
        debug_assert!(renamed);

        let mut linked_entities: Vec<String> = Vec::new();
        for entity in self.entities.iter_mut() {
            for component in entity.components.iter_mut() {
                if component.type_id != "editor.Sprite2D" {
                    continue;
                }
                let bound = component
                    .values
                    .get("clip")
                    .and_then(|v| v.as_str())
                    .map(|v| v == old_name)
                    .unwrap_or(false);
                if bound {
                    let id = entity.id.as_str().to_string();
                    if !linked_entities.contains(&id) {
                        linked_entities.push(id);
                    }
                    if let Some(obj) = component.values.as_object_mut() {
                        obj.insert(
                            "clip".to_string(),
                            serde_json::Value::String(trimmed.to_string()),
                        );
                    }
                }
            }
        }

        let mut linked_instances: Vec<String> = Vec::new();
        for instance in self.instances.values_mut() {
            let mut touched = false;
            for component in instance.instance_components.iter_mut() {
                if component.type_id != "editor.Sprite2D" {
                    continue;
                }
                if component
                    .values
                    .get("clip")
                    .and_then(|v| v.as_str())
                    .map(|v| v == old_name)
                    .unwrap_or(false)
                {
                    if let Some(obj) = component.values.as_object_mut() {
                        obj.insert(
                            "clip".to_string(),
                            serde_json::Value::String(trimmed.to_string()),
                        );
                        touched = true;
                    }
                }
            }
            for overrides in [
                &mut instance.component_overrides,
                &mut instance.orphaned_component_overrides,
            ] {
                for patch in overrides.iter_mut() {
                    if patch.component_type_id.as_str() == "editor.Sprite2D"
                        && patch.field_path == ["clip"]
                        && patch.value.as_str() == Some(old_name)
                    {
                        patch.value = serde_json::Value::String(trimmed.to_string());
                        touched = true;
                    }
                }
            }
            if touched {
                linked_instances.push(instance.instance_id.as_str().to_string());
            }
        }

        Ok(ClipRenameReport {
            renamed: true,
            new_name: trimmed.to_string(),
            linked_entities,
            linked_instances,
        })
    }

    /// Delete a clip and every by-name binding inside this document in
    /// one mutation (TASK-419): the definition via
    /// [`Self::remove_animation_clip`], plus unbinding — entity
    /// `editor.Sprite2D` `clip` values (together with their
    /// `clip_auto_play` key, which is meaningless without a clip),
    /// Scene Instance `editor.Sprite2D` instance components (same key
    /// removal) and `editor.Sprite2D.clip` component overrides (live
    /// and orphaned; the patch is removed, so the instance falls back
    /// to the asset binding instead of asserting a deleted clip).
    /// This is the single shared delete semantics: the GUI WASM bridge
    /// and the native `SceneService` both delegate here, so neither
    /// adapter re-implements the unlinking rules (TASK-412 pattern).
    /// Logic-graph assets are separate documents and are never
    /// rewritten here.
    ///
    /// An unknown name is [`ClipDeleteError::NotFound`] and leaves the
    /// document untouched. Sibling clips and bindings to other clips
    /// are untouched. Live playback state is ephemeral preview state
    /// owned by the GUI adapter, which drops it for the report's
    /// `linked_entities`.
    pub fn remove_animation_clip_cascade(
        &mut self,
        name: &str,
    ) -> Result<ClipDeleteReport, ClipDeleteError> {
        let removed_clip = self
            .animation_clip(name)
            .ok_or_else(|| ClipDeleteError::NotFound(name.to_string()))?;
        self.remove_animation_clip(name);

        let mut linked_entities: Vec<String> = Vec::new();
        let mut previous_autoplays: std::collections::BTreeMap<String, Option<bool>> =
            std::collections::BTreeMap::new();
        for entity in self.entities.iter_mut() {
            let entity_id = entity.id.as_str().to_string();
            let mut recorded = false;
            for component in entity.components.iter_mut() {
                if component.type_id != "editor.Sprite2D" {
                    continue;
                }
                let bound = component
                    .values
                    .get("clip")
                    .and_then(|v| v.as_str())
                    .map(|v| v == name)
                    .unwrap_or(false);
                if bound {
                    if !recorded {
                        previous_autoplays.insert(
                            entity_id.clone(),
                            component
                                .values
                                .get("clip_auto_play")
                                .and_then(|v| v.as_bool()),
                        );
                        recorded = true;
                    }
                    if let Some(obj) = component.values.as_object_mut() {
                        obj.remove("clip");
                        obj.remove("clip_auto_play");
                    }
                }
            }
            if recorded {
                linked_entities.push(entity_id);
            }
        }

        let mut linked_instances: Vec<String> = Vec::new();
        for instance in self.instances.values_mut() {
            let mut touched = false;
            for component in instance.instance_components.iter_mut() {
                if component.type_id != "editor.Sprite2D" {
                    continue;
                }
                if component
                    .values
                    .get("clip")
                    .and_then(|v| v.as_str())
                    .map(|v| v == name)
                    .unwrap_or(false)
                    && let Some(obj) = component.values.as_object_mut()
                {
                    obj.remove("clip");
                    obj.remove("clip_auto_play");
                    touched = true;
                }
            }
            for overrides in [
                &mut instance.component_overrides,
                &mut instance.orphaned_component_overrides,
            ] {
                let before = overrides.len();
                overrides.retain(|patch| {
                    !(patch.component_type_id.as_str() == "editor.Sprite2D"
                        && patch.field_path == ["clip"]
                        && patch.value.as_str() == Some(name))
                });
                if overrides.len() != before {
                    touched = true;
                }
            }
            if touched {
                linked_instances.push(instance.instance_id.as_str().to_string());
            }
        }

        Ok(ClipDeleteReport {
            removed_clip,
            linked_entities,
            linked_instances,
            previous_autoplays,
        })
    }

    /// Assign a clip to one entity's first `editor.Sprite2D`
    /// component, or clear the assignment (TASK-419). Assigning writes
    /// both binding keys — `clip` (the trimmed name) and
    /// `clip_auto_play` (`auto_play`) — because they are one binding;
    /// clearing removes both keys, so no residual `clip_auto_play`
    /// survives without a clip. A `clip_name` that is blank after
    /// trimming (or `None`) clears. This is the single shared assign
    /// semantics: the GUI WASM bridge and the native `SceneService`
    /// both delegate here.
    ///
    /// Validation order is the model's: the (trimmed) clip must be
    /// defined in this document ([`ClipAssignError::ClipNotFound`]),
    /// then the entity must exist
    /// ([`ClipAssignError::EntityNotFound`]), then it must carry a
    /// Sprite2D component ([`ClipAssignError::NoSprite2d`]) whose
    /// values are a JSON object
    /// ([`ClipAssignError::ValuesNotObject`]). On error the document
    /// is untouched. Only the first Sprite2D component is assigned,
    /// matching both adapters' long-standing binding target; the
    /// rename/delete cascades still propagate to every component.
    pub fn assign_animation_clip(
        &mut self,
        entity_id: &str,
        clip_name: Option<&str>,
        auto_play: bool,
    ) -> Result<ClipAssignReport, ClipAssignError> {
        let target = clip_name.map(str::trim).filter(|name| !name.is_empty());
        if let Some(name) = target
            && self.animation_clip(name).is_none()
        {
            return Err(ClipAssignError::ClipNotFound(name.to_string()));
        }
        let entity = self
            .entities
            .iter_mut()
            .find(|e| e.id.as_str() == entity_id)
            .ok_or_else(|| ClipAssignError::EntityNotFound(entity_id.to_string()))?;
        let sprite = entity
            .components
            .iter_mut()
            .find(|c| c.type_id == "editor.Sprite2D")
            .ok_or_else(|| ClipAssignError::NoSprite2d(entity_id.to_string()))?;
        let values = sprite
            .values
            .as_object_mut()
            .ok_or_else(|| ClipAssignError::ValuesNotObject(entity_id.to_string()))?;
        let previous_clip = values
            .get("clip")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let previous_auto_play = values.get("clip_auto_play").and_then(|v| v.as_bool());
        match target {
            Some(name) => {
                values.insert(
                    "clip".to_string(),
                    serde_json::Value::String(name.to_string()),
                );
                values.insert(
                    "clip_auto_play".to_string(),
                    serde_json::Value::Bool(auto_play),
                );
            }
            None => {
                values.remove("clip");
                values.remove("clip_auto_play");
            }
        }
        Ok(ClipAssignReport {
            previous_clip,
            previous_auto_play,
            clip: target.map(str::to_string),
            auto_play: target.map(|_| auto_play),
        })
    }

    /// Remove the clip named `name` (TASK-82 delete semantics, mirroring
    /// `upsert_animation_clip`'s replace-by-name authoring channel).
    /// Returns `true` when a definition was actually removed; removing the
    /// last clip drops the `animation_clips` key entirely. Entity bindings
    /// are NOT updated here; callers that delete a definition in a live
    /// document should use [`Self::remove_animation_clip_cascade`], the
    /// shared semantics both adapters delegate to (TASK-419).
    pub fn remove_animation_clip(&mut self, name: &str) -> bool {
        let mut clips = self.animation_clips();
        let before = clips.len();
        clips.retain(|clip| clip.name != name);
        let removed = clips.len() != before;
        if removed {
            self.set_animation_clips(clips);
        }
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::SceneDocument;

    fn sample_clip() -> AnimationClip {
        AnimationClip::regular_grid("walk", "hero.png", 64, 64, 3, 0, 4, 200, true)
    }

    #[test]
    fn regular_grid_tiles_row_major() {
        let clip = sample_clip();
        assert_eq!(clip.name, "walk");
        assert_eq!(clip.atlas, "hero.png");
        assert_eq!(
            clip.frames,
            vec![
                AtlasRect {
                    x: 0,
                    y: 0,
                    w: 64,
                    h: 64
                },
                AtlasRect {
                    x: 64,
                    y: 0,
                    w: 64,
                    h: 64
                },
                AtlasRect {
                    x: 128,
                    y: 0,
                    w: 64,
                    h: 64
                },
                AtlasRect {
                    x: 0,
                    y: 64,
                    w: 64,
                    h: 64
                },
            ]
        );
        assert_eq!(clip.frame_duration_ms, 200);
        assert!(clip.loop_);
    }

    #[test]
    fn regular_grid_applies_spacing() {
        let clip = AnimationClip::regular_grid("idle", "a.png", 16, 32, 2, 4, 3, 100, false);
        assert_eq!(
            clip.frames,
            vec![
                AtlasRect {
                    x: 0,
                    y: 0,
                    w: 16,
                    h: 32
                },
                AtlasRect {
                    x: 20,
                    y: 0,
                    w: 16,
                    h: 32
                },
                AtlasRect {
                    x: 0,
                    y: 36,
                    w: 16,
                    h: 32
                },
            ]
        );
        assert!(!clip.loop_);
    }

    #[test]
    fn frame_index_advances_by_duration_and_loops() {
        let clip = sample_clip(); // 4 frames, 200 ms each, looping
        assert_eq!(clip.frame_index_at(0), Some(0));
        assert_eq!(clip.frame_index_at(199), Some(0));
        assert_eq!(clip.frame_index_at(200), Some(1));
        assert_eq!(clip.frame_index_at(799), Some(3));
        assert_eq!(clip.frame_index_at(800), Some(0), "loop wraps to frame 0");
        assert_eq!(clip.frame_index_at(1000), Some(1));
        assert!(!clip.is_finished(10_000), "looping clips never finish");
        assert_eq!(
            clip.frame_at(200),
            Some(AtlasRect {
                x: 64,
                y: 0,
                w: 64,
                h: 64
            })
        );
    }

    #[test]
    fn frame_index_clamps_for_non_looping() {
        let mut clip = sample_clip();
        clip.loop_ = false;
        assert_eq!(clip.frame_index_at(0), Some(0));
        assert_eq!(clip.frame_index_at(600), Some(3));
        assert_eq!(clip.frame_index_at(800), Some(3), "holds the last frame");
        assert_eq!(clip.frame_index_at(99_999), Some(3));
        assert!(!clip.is_finished(799));
        assert!(clip.is_finished(800));
    }

    #[test]
    fn frame_index_handles_empty_and_zero_duration() {
        let empty = AnimationClip {
            name: "empty".into(),
            atlas: String::new(),
            frames: vec![],
            frame_duration_ms: 100,
            loop_: true,
            markers: vec![],
        };
        assert_eq!(empty.frame_index_at(500), None);
        assert_eq!(empty.frame_at(500), None);
        assert!(!empty.is_finished(500));

        let mut zero = sample_clip();
        zero.frame_duration_ms = 0;
        assert_eq!(zero.frame_index_at(500), Some(0));
    }

    #[test]
    fn validate_rejects_unusable_clips() {
        assert!(sample_clip().validate().is_ok());

        let mut clip = sample_clip();
        clip.name = "  ".into();
        assert!(clip.validate().unwrap_err().contains("name"));

        let mut clip = sample_clip();
        clip.frames.clear();
        assert!(clip.validate().unwrap_err().contains("at least one frame"));

        let mut clip = sample_clip();
        clip.frame_duration_ms = 0;
        assert!(clip.validate().unwrap_err().contains("duration"));

        let mut clip = sample_clip();
        clip.frames[1].w = 0;
        assert!(clip.validate().unwrap_err().contains("zero size"));
    }

    #[test]
    fn clip_json_roundtrip_uses_loop_key() {
        let clip = sample_clip();
        let json = serde_json::to_string(&clip).unwrap();
        assert!(json.contains("\"loop\":true"), "got: {json}");
        let back: AnimationClip = serde_json::from_str(&json).unwrap();
        assert_eq!(back, clip);
    }

    #[test]
    fn scene_roundtrip_preserves_clips() {
        let mut doc = SceneDocument::default();
        doc.scene_id = "clip-scene".into();
        doc.upsert_animation_clip(sample_clip());
        let mut second = sample_clip();
        second.name = "idle".into();
        second.loop_ = false;
        second.frame_duration_ms = 120;
        doc.upsert_animation_clip(second);

        let json = serde_json::to_string(&doc).unwrap();
        assert!(json.contains("\"animation_clips\""), "got: {json}");
        let back: SceneDocument = serde_json::from_str(&json).unwrap();
        let clips = back.animation_clips();
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0], sample_clip());
        assert_eq!(clips[1].name, "idle");
        assert!(!clips[1].loop_);
        assert_eq!(clips[1].frame_duration_ms, 120);
        assert_eq!(back.animation_clip("walk"), Some(sample_clip()));
        assert_eq!(back.animation_clip("nope"), None);
    }

    #[test]
    fn scene_without_clips_stays_clean() {
        let doc = SceneDocument::default();
        let json = serde_json::to_string(&doc).unwrap();
        assert!(!json.contains("animation_clips"), "got: {json}");
        let back: SceneDocument = serde_json::from_str(&json).unwrap();
        assert!(back.animation_clips().is_empty());

        // Legacy JSON without the key still loads.
        let legacy = r#"{"version":"0.1","scene_id":"s","name":"S","entities":[]}"#;
        let doc: SceneDocument = serde_json::from_str(legacy).unwrap();
        assert!(doc.animation_clips().is_empty());
    }

    fn marked_clip() -> AnimationClip {
        // 4 frames x 200 ms: cycle 800 ms. Markers at 200 and 600.
        let mut clip = sample_clip();
        clip.markers = vec![
            AnimationMarker {
                name: "step".into(),
                elapsed_ms: 600,
            },
            AnimationMarker {
                name: "beat".into(),
                elapsed_ms: 200,
            },
        ];
        clip
    }

    #[test]
    fn cycle_duration_is_frames_times_frame_duration() {
        assert_eq!(sample_clip().cycle_duration_ms(), 800);
        let mut clip = sample_clip();
        clip.frame_duration_ms = 0;
        assert_eq!(clip.cycle_duration_ms(), 0);
    }

    #[test]
    fn marker_crossings_fire_in_order_and_respect_half_open_interval() {
        let clip = marked_clip();
        assert_eq!(clip.marker_crossings(0, 0), Vec::<String>::new());
        assert_eq!(clip.marker_crossings(0, 199), Vec::<String>::new());
        assert_eq!(clip.marker_crossings(0, 200), vec!["beat".to_string()]);
        // Marker exactly at prev does not refire.
        assert_eq!(clip.marker_crossings(200, 599), Vec::<String>::new());
        assert_eq!(
            clip.marker_crossings(199, 600),
            vec!["beat".to_string(), "step".to_string()]
        );
        // Backwards/equal intervals never fire (pause, rebase after seek).
        assert_eq!(clip.marker_crossings(600, 600), Vec::<String>::new());
        assert_eq!(clip.marker_crossings(600, 100), Vec::<String>::new());
    }

    #[test]
    fn marker_crossings_loop_once_per_lap_including_multi_lap_advances() {
        let clip = marked_clip(); // cycle 800, markers 200/600, looping
        // One wrap: beat at 1000, step at 1400.
        assert_eq!(
            clip.marker_crossings(700, 1500),
            vec!["beat".to_string(), "step".to_string()]
        );
        // A single advance spanning more than two laps fires per lap.
        assert_eq!(
            clip.marker_crossings(0, 2000),
            vec![
                "beat".to_string(),
                "step".to_string(),
                "beat".to_string(),
                "step".to_string(),
                "beat".to_string(),
            ]
        );
    }

    #[test]
    fn marker_at_zero_fires_on_wrap_never_at_start() {
        let mut clip = marked_clip();
        clip.markers = vec![AnimationMarker {
            name: "top".into(),
            elapsed_ms: 0,
        }];
        assert_eq!(clip.marker_crossings(0, 799), Vec::<String>::new());
        assert_eq!(clip.marker_crossings(0, 800), vec!["top".to_string()]);
        assert_eq!(clip.marker_crossings(800, 1600), vec!["top".to_string()]);
    }

    #[test]
    fn marker_crossings_non_looping_fire_once() {
        let mut clip = marked_clip();
        clip.loop_ = false;
        assert_eq!(
            clip.marker_crossings(0, 10_000),
            vec!["beat".to_string(), "step".to_string()]
        );
        assert_eq!(clip.marker_crossings(600, 10_000), Vec::<String>::new());
        assert_eq!(clip.marker_crossings(0, 10_000).len(), 2, "never per lap");
    }

    #[test]
    fn validate_rejects_bad_markers() {
        assert!(marked_clip().validate().is_ok());

        let mut clip = marked_clip();
        clip.markers.push(AnimationMarker {
            name: "step".into(),
            elapsed_ms: 100,
        });
        assert!(
            clip.validate().unwrap_err().contains("duplicate"),
            "duplicate marker names rejected"
        );

        let mut clip = marked_clip();
        clip.markers[0].name = "  ".into();
        assert!(clip.validate().unwrap_err().contains("empty name"));

        let mut clip = marked_clip();
        clip.markers[0].elapsed_ms = 800; // == cycle: outside
        assert!(clip.validate().unwrap_err().contains("outside"));

        let mut clip = marked_clip();
        clip.markers[0].elapsed_ms = 799; // last valid instant
        assert!(clip.validate().is_ok());
    }

    #[test]
    fn markers_roundtrip_and_legacy_scenes_stay_markerless() {
        let clip = marked_clip();
        let json = serde_json::to_string(&clip).unwrap();
        assert!(json.contains("\"markers\""), "got: {json}");
        let back: AnimationClip = serde_json::from_str(&json).unwrap();
        assert_eq!(back, clip);

        // Pre-TASK-60 clip JSON without the key loads with no markers and
        // serializes back without it (exact previous shape).
        let legacy = r#"{"name":"walk","atlas":"hero.png","frames":[{"x":0,"y":0,"w":64,"h":64}],"frame_duration_ms":200,"loop":true}"#;
        let parsed: AnimationClip = serde_json::from_str(legacy).unwrap();
        assert!(parsed.markers.is_empty());
        let reserialized = serde_json::to_string(&parsed).unwrap();
        assert!(!reserialized.contains("markers"), "got: {reserialized}");
    }

    #[test]
    fn upsert_replaces_by_name_and_empty_list_removes_key() {
        let mut doc = SceneDocument::default();
        doc.upsert_animation_clip(sample_clip());
        let mut edited = sample_clip();
        edited.frame_duration_ms = 50;
        doc.upsert_animation_clip(edited);
        let clips = doc.animation_clips();
        assert_eq!(clips.len(), 1, "same name replaces, never duplicates");
        assert_eq!(clips[0].frame_duration_ms, 50);

        doc.set_animation_clips(vec![]);
        assert!(doc.animation_clips().is_empty());
        assert!(!doc.extension_data.contains_key(ANIMATION_CLIPS_KEY));
    }

    #[test]
    fn remove_animation_clip_removes_by_name_and_reports_missing() {
        let mut doc = SceneDocument::default();
        doc.upsert_animation_clip(sample_clip());
        let mut other = sample_clip();
        other.name = "idle".into();
        doc.upsert_animation_clip(other);

        assert!(doc.remove_animation_clip("walk"));
        assert_eq!(doc.animation_clip("walk"), None);
        let clips = doc.animation_clips();
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0].name, "idle", "sibling clips stay untouched");

        assert!(!doc.remove_animation_clip("walk"), "already gone");
        assert!(!doc.remove_animation_clip("nope"), "unknown name");

        assert!(doc.remove_animation_clip("idle"));
        assert!(doc.animation_clips().is_empty());
        assert!(
            !doc.extension_data.contains_key(ANIMATION_CLIPS_KEY),
            "removing the last clip restores the clip-less scene shape"
        );
    }

    #[test]
    fn rename_animation_clip_preserves_definition_and_position() {
        let mut doc = SceneDocument::default();
        doc.upsert_animation_clip(marked_clip()); // "walk", markers intact
        let mut other = sample_clip();
        other.name = "idle".into();
        other.loop_ = false;
        doc.upsert_animation_clip(other.clone());

        assert_eq!(doc.rename_animation_clip("walk", " run "), Ok(true));

        let clips = doc.animation_clips();
        assert_eq!(clips.len(), 2, "rename never adds or drops clips");
        let mut expected = marked_clip();
        expected.name = "run".into();
        assert_eq!(
            clips[0], expected,
            "only the name changes: frames, markers and settings preserved"
        );
        assert_eq!(clips[1], other, "sibling clips stay untouched");
        assert_eq!(doc.animation_clip("walk"), None);
        assert_eq!(doc.animation_clip("run"), Some(expected));
    }

    #[test]
    fn rename_animation_clip_rejects_duplicate_empty_and_missing() {
        let mut doc = SceneDocument::default();
        doc.upsert_animation_clip(sample_clip());
        let mut other = sample_clip();
        other.name = "idle".into();
        doc.upsert_animation_clip(other);
        let before = doc.animation_clips();

        let dup = doc.rename_animation_clip("walk", "idle").unwrap_err();
        assert!(dup.contains("already exists"), "got: {dup}");
        let empty = doc.rename_animation_clip("walk", "  ").unwrap_err();
        assert!(empty.contains("must not be empty"), "got: {empty}");
        let missing = doc.rename_animation_clip("nope", "run").unwrap_err();
        assert!(missing.contains("not found"), "got: {missing}");

        assert_eq!(
            doc.animation_clips(),
            before,
            "every rejection leaves the list untouched"
        );
    }

    #[test]
    fn rename_animation_clip_same_name_is_a_noop() {
        let mut doc = SceneDocument::default();
        doc.upsert_animation_clip(sample_clip());
        assert_eq!(doc.rename_animation_clip("walk", "walk"), Ok(false));
        assert_eq!(doc.rename_animation_clip("walk", " walk "), Ok(false));
        assert_eq!(doc.animation_clips(), vec![sample_clip()]);
    }

    // TASK-412: the shared rename cascade both adapters delegate to.
    fn cascade_doc() -> SceneDocument {
        use std::collections::BTreeMap;

        use crate::component::ComponentInstance;
        use crate::document::Entity;
        use crate::ids::{LocalId, StableId};
        use crate::scene_asset::AssetReference;
        use crate::scene_instance::{ComponentOverride, ComponentOverrideStatus, SceneInstance};
        use crate::schema::ComponentTypeId;

        let component =
            |type_id: &str, values: serde_json::Value| ComponentInstance {
                type_id: ComponentTypeId::new(type_id),
                values,
            };
        let entity = |id: &str, components: Vec<ComponentInstance>| Entity {
            id: StableId::new(id),
            local_id: LocalId::new(id),
            name: id.to_string(),
            parent: None,
            components,
            extension_data: BTreeMap::new(),
        };
        let patch =
            |type_id: &str, field_path: &[&str], value: serde_json::Value| ComponentOverride {
                target_local_id: crate::ids::SceneAssetLocalId::new("local-1"),
                component_type_id: ComponentTypeId::new(type_id),
                field_path: field_path.iter().map(|s| s.to_string()).collect(),
                value,
                status: ComponentOverrideStatus::Active,
            };

        let mut doc = SceneDocument::default();
        doc.upsert_animation_clip(marked_clip()); // "walk", markers intact
        doc.upsert_animation_clip(AnimationClip::regular_grid(
            "idle", "hero.png", 64, 64, 2, 0, 2, 100, false,
        ));
        doc.entities = vec![
            // Two Sprite2D bindings to "walk": both follow, entity listed once.
            entity(
                "hero",
                vec![
                    component(
                        "editor.Sprite2D",
                        serde_json::json!({ "asset": "hero.png", "clip": "walk", "clip_auto_play": false }),
                    ),
                    component(
                        "editor.Sprite2D",
                        serde_json::json!({ "asset": "hero.png", "clip": "walk" }),
                    ),
                ],
            ),
            entity(
                "cape",
                vec![component(
                    "editor.Sprite2D",
                    serde_json::json!({ "asset": "cape.png", "clip": "idle" }),
                )],
            ),
            // A non-Sprite2D component carrying a "clip" field never follows.
            entity(
                "sign",
                vec![component(
                    "editor.Transform2D",
                    serde_json::json!({ "clip": "walk" }),
                )],
            ),
        ];
        let inst1 = SceneInstance {
            instance_id: StableId::new("inst-1"),
            asset_ref: AssetReference::new("enemies/goblin"),
            asset_version_seen: 1,
            id_map: BTreeMap::new(),
            instance_components: vec![component(
                "editor.Sprite2D",
                serde_json::json!({ "asset": "g.png", "clip": "walk" }),
            )],
            component_overrides: vec![
                patch("editor.Sprite2D", &["clip"], serde_json::json!("walk")),
                patch("editor.Sprite2D", &["asset"], serde_json::json!("walk")),
                patch("editor.Transform2D", &["clip"], serde_json::json!("walk")),
            ],
            orphaned_component_overrides: vec![patch(
                "editor.Sprite2D",
                &["clip"],
                serde_json::json!("walk"),
            )],
        };
        let inst2 = SceneInstance {
            instance_id: StableId::new("inst-2"),
            asset_ref: AssetReference::new("enemies/goblin"),
            asset_version_seen: 1,
            id_map: BTreeMap::new(),
            instance_components: vec![component(
                "editor.Sprite2D",
                serde_json::json!({ "asset": "g.png", "clip": "idle" }),
            )],
            component_overrides: vec![],
            orphaned_component_overrides: vec![],
        };
        doc.instances.insert(StableId::new("inst-1"), inst1);
        doc.instances.insert(StableId::new("inst-2"), inst2);
        doc
    }

    #[test]
    fn rename_cascade_propagates_entities_and_instances() {
        let mut doc = cascade_doc();
        let inst2_before = doc.instances[&crate::ids::StableId::new("inst-2")].clone();

        let report = doc
            .rename_animation_clip_cascade("walk", " run ")
            .expect("rename succeeds");
        assert_eq!(
            report,
            ClipRenameReport {
                renamed: true,
                new_name: "run".to_string(),
                linked_entities: vec!["hero".to_string()],
                linked_instances: vec!["inst-1".to_string()],
            }
        );

        // Definition: position and content preserved, only the name changed.
        let clips = doc.animation_clips();
        assert_eq!(clips.len(), 2);
        let mut expected_run = marked_clip();
        expected_run.name = "run".to_string();
        assert_eq!(clips[0], expected_run);
        assert_eq!(clips[1].name, "idle");

        // Entities: hero's Sprite2D bindings follow (autoplay untouched),
        // other clips and non-Sprite2D "clip" fields do not.
        let hero = &doc.entities[0];
        assert_eq!(hero.components[0].values["clip"], serde_json::json!("run"));
        assert_eq!(
            hero.components[0].values["clip_auto_play"],
            serde_json::json!(false)
        );
        assert_eq!(hero.components[1].values["clip"], serde_json::json!("run"));
        assert_eq!(
            doc.entities[1].components[0].values["clip"],
            serde_json::json!("idle")
        );
        assert_eq!(
            doc.entities[2].components[0].values["clip"],
            serde_json::json!("walk")
        );

        // Instances: components and both override lists follow selectively.
        let inst1 = &doc.instances[&crate::ids::StableId::new("inst-1")];
        assert_eq!(
            inst1.instance_components[0].values["clip"],
            serde_json::json!("run")
        );
        assert_eq!(inst1.component_overrides[0].value, serde_json::json!("run"));
        assert_eq!(
            inst1.component_overrides[1].value,
            serde_json::json!("walk")
        );
        assert_eq!(
            inst1.component_overrides[2].value,
            serde_json::json!("walk")
        );
        assert_eq!(
            inst1.orphaned_component_overrides[0].value,
            serde_json::json!("run")
        );
        assert_eq!(
            doc.instances[&crate::ids::StableId::new("inst-2")],
            inst2_before
        );
    }

    #[test]
    fn rename_cascade_inverse_restores_document() {
        let mut doc = cascade_doc();
        let original = doc.clone();
        doc.rename_animation_clip_cascade("walk", "run")
            .expect("rename succeeds");
        let back = doc
            .rename_animation_clip_cascade("run", "walk")
            .expect("inverse rename succeeds");
        assert_eq!(back.linked_entities, vec!["hero".to_string()]);
        assert_eq!(back.linked_instances, vec!["inst-1".to_string()]);
        assert_eq!(
            doc, original,
            "inverse rename restores the document exactly"
        );
    }

    #[test]
    fn rename_cascade_errors_and_noop_leave_document_untouched() {
        let mut doc = cascade_doc();
        let original = doc.clone();
        assert_eq!(
            doc.rename_animation_clip_cascade("walk", "  "),
            Err(ClipRenameError::EmptyName)
        );
        assert_eq!(
            doc.rename_animation_clip_cascade("ghost", "run"),
            Err(ClipRenameError::NotFound("ghost".to_string()))
        );
        assert_eq!(
            doc.rename_animation_clip_cascade("walk", "idle"),
            Err(ClipRenameError::AlreadyExists("idle".to_string()))
        );
        // Empty beats missing (the model's validation order).
        assert_eq!(
            doc.rename_animation_clip_cascade("ghost", ""),
            Err(ClipRenameError::EmptyName)
        );
        let noop = doc
            .rename_animation_clip_cascade("walk", " walk ")
            .expect("same-name rename is a no-op");
        assert_eq!(
            noop,
            ClipRenameReport {
                renamed: false,
                new_name: "walk".to_string(),
                linked_entities: Vec::new(),
                linked_instances: Vec::new(),
            }
        );
        assert_eq!(doc, original);
        assert_eq!(
            ClipRenameError::AlreadyExists("idle".to_string()).to_string(),
            "animation clip 'idle' already exists"
        );
    }

    // TASK-419: the shared delete cascade both adapters delegate to.
    #[test]
    fn delete_cascade_unbinds_entities_and_instances() {
        let mut doc = cascade_doc();
        let inst2_before = doc.instances[&crate::ids::StableId::new("inst-2")].clone();

        let report = doc
            .remove_animation_clip_cascade("walk")
            .expect("delete succeeds");
        assert_eq!(report.removed_clip, marked_clip());
        assert_eq!(report.linked_entities, vec!["hero".to_string()]);
        assert_eq!(report.linked_instances, vec!["inst-1".to_string()]);
        // hero's first bound Sprite2D had clip_auto_play=false.
        assert_eq!(
            report.previous_autoplays,
            std::collections::BTreeMap::from([("hero".to_string(), Some(false))])
        );

        // Definition gone; sibling stays.
        assert_eq!(doc.animation_clip("walk"), None);
        let clips = doc.animation_clips();
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0].name, "idle");

        // Entities: every hero Sprite2D binding (clip + autoplay) is
        // gone; other clips and non-Sprite2D "clip" fields stay.
        let hero = &doc.entities[0];
        assert!(hero.components[0].values.get("clip").is_none());
        assert!(hero.components[0].values.get("clip_auto_play").is_none());
        assert!(hero.components[1].values.get("clip").is_none());
        assert_eq!(
            doc.entities[1].components[0].values["clip"],
            serde_json::json!("idle")
        );
        assert_eq!(
            doc.entities[2].components[0].values["clip"],
            serde_json::json!("walk")
        );

        // Instances: component keys removed; clip patches removed
        // from both override lists; other patches stay.
        let inst1 = &doc.instances[&crate::ids::StableId::new("inst-1")];
        assert!(inst1.instance_components[0].values.get("clip").is_none());
        assert_eq!(inst1.component_overrides.len(), 2);
        assert_eq!(
            inst1.component_overrides[0].value,
            serde_json::json!("walk"),
            "the asset-field patch is not a clip binding"
        );
        assert_eq!(
            inst1.component_overrides[1].value,
            serde_json::json!("walk"),
            "the non-Sprite2D clip patch stays"
        );
        assert!(inst1.orphaned_component_overrides.is_empty());
        assert_eq!(
            doc.instances[&crate::ids::StableId::new("inst-2")],
            inst2_before
        );
    }

    #[test]
    fn delete_cascade_missing_clip_leaves_document_untouched() {
        let mut doc = cascade_doc();
        let original = doc.clone();
        assert_eq!(
            doc.remove_animation_clip_cascade("ghost"),
            Err(ClipDeleteError::NotFound("ghost".to_string()))
        );
        assert_eq!(doc, original);
        assert_eq!(
            ClipDeleteError::NotFound("ghost".to_string()).to_string(),
            "animation clip 'ghost' not found"
        );
    }

    #[test]
    fn delete_cascade_undo_restores_entities_exactly() {
        // Entity-only fixture: the documented undo (re-upsert the
        // removed clip, re-assign each linked entity with its
        // previous auto-play) restores the document byte-for-byte at
        // the value level.
        let mut doc = cascade_doc();
        doc.instances.clear();
        let original = doc.clone();
        let report = doc
            .remove_animation_clip_cascade("walk")
            .expect("delete succeeds");
        doc.upsert_animation_clip(report.removed_clip.clone());
        // Re-upsert appends at the end; the original order had walk
        // first, so restore position by rebuilding the list.
        let mut clips = doc.animation_clips();
        clips.rotate_right(1);
        doc.set_animation_clips(clips);
        for entity_id in &report.linked_entities {
            let auto_play = report.previous_autoplays[entity_id].unwrap_or(true);
            doc.assign_animation_clip(entity_id, Some("walk"), auto_play)
                .expect("undo assign succeeds");
        }
        // hero's second Sprite2D is not the assign target, so only
        // the first component binding is restored by design; compare
        // that binding and everything else.
        let hero = &doc.entities[0];
        assert_eq!(hero.components[0].values["clip"], serde_json::json!("walk"));
        assert_eq!(
            hero.components[0].values["clip_auto_play"],
            serde_json::json!(false)
        );
        let mut expected = original;
        expected.entities[0].components[1]
            .values
            .as_object_mut()
            .unwrap()
            .remove("clip");
        assert_eq!(doc, expected);
    }

    // TASK-419: the shared assign both adapters delegate to.
    #[test]
    fn assign_writes_clip_and_autoplay_and_clear_removes_both() {
        let mut doc = cascade_doc();

        let report = doc
            .assign_animation_clip("cape", Some(" walk "), false)
            .expect("assign succeeds");
        assert_eq!(
            report,
            ClipAssignReport {
                previous_clip: Some("idle".to_string()),
                previous_auto_play: None,
                clip: Some("walk".to_string()),
                auto_play: Some(false),
            }
        );
        let cape = &doc.entities[1];
        assert_eq!(cape.components[0].values["clip"], serde_json::json!("walk"));
        assert_eq!(
            cape.components[0].values["clip_auto_play"],
            serde_json::json!(false)
        );

        // Only the FIRST Sprite2D is the assign target: hero's second
        // component keeps its existing binding.
        let report = doc
            .assign_animation_clip("hero", Some("idle"), true)
            .expect("assign succeeds");
        assert_eq!(report.previous_clip.as_deref(), Some("walk"));
        assert_eq!(report.previous_auto_play, Some(false));
        let hero = &doc.entities[0];
        assert_eq!(hero.components[0].values["clip"], serde_json::json!("idle"));
        assert_eq!(
            hero.components[0].values["clip_auto_play"],
            serde_json::json!(true)
        );
        assert_eq!(hero.components[1].values["clip"], serde_json::json!("walk"));

        // Clear (None and blank both clear) removes BOTH keys: no
        // residual clip_auto_play survives without a clip.
        let cleared = doc
            .assign_animation_clip("hero", None, true)
            .expect("clear succeeds");
        assert_eq!(cleared.previous_clip.as_deref(), Some("idle"));
        assert_eq!(cleared.clip, None);
        assert_eq!(cleared.auto_play, None);
        let hero = &doc.entities[0];
        assert!(hero.components[0].values.get("clip").is_none());
        assert!(hero.components[0].values.get("clip_auto_play").is_none());

        let blank = doc
            .assign_animation_clip("cape", Some("  "), true)
            .expect("blank clears");
        assert_eq!(blank.clip, None);
        let cape = &doc.entities[1];
        assert!(cape.components[0].values.get("clip").is_none());
        assert!(cape.components[0].values.get("clip_auto_play").is_none());
    }

    #[test]
    fn assign_rejects_undefined_clip_missing_entity_and_sprite_less_entity() {
        let mut doc = cascade_doc();
        let original = doc.clone();

        // Clip validation comes first (the model's order): an
        // undefined clip is rejected even for a missing entity.
        assert_eq!(
            doc.assign_animation_clip("hero", Some("ghost"), true),
            Err(ClipAssignError::ClipNotFound("ghost".to_string()))
        );
        assert_eq!(
            doc.assign_animation_clip("nope", Some("ghost"), true),
            Err(ClipAssignError::ClipNotFound("ghost".to_string()))
        );
        assert_eq!(
            doc.assign_animation_clip("nope", Some("walk"), true),
            Err(ClipAssignError::EntityNotFound("nope".to_string()))
        );
        // "sign" carries only a Transform2D component.
        assert_eq!(
            doc.assign_animation_clip("sign", Some("walk"), true),
            Err(ClipAssignError::NoSprite2d("sign".to_string()))
        );
        assert_eq!(doc, original, "every rejection leaves the doc untouched");
        assert_eq!(
            ClipAssignError::NoSprite2d("sign".to_string()).to_string(),
            "entity 'sign' has no editor.Sprite2D component"
        );
    }

    #[test]
    fn public_projection_matches_native_service_messages() {
        // TASK-795: the shared projection the graphic-session lane
        // and the native SceneService both emit. Messages are
        // byte-identical to `SemanticError::NotFound` /
        // `InvalidInput` for the same rejection.
        let missing = AnimClipPublicError::from_clip_assign_error(&ClipAssignError::ClipNotFound(
            "ghost".to_string(),
        ));
        assert_eq!(missing.code(), ErrorCode::NotFound);
        assert_eq!(missing.message(), "scene not found: ghost");
        assert_eq!(
            missing.error_object(),
            serde_json::json!({ "code": "not_found", "message": "scene not found: ghost" })
        );
        let missing_entity = AnimClipPublicError::from_clip_assign_error(
            &ClipAssignError::EntityNotFound("nope".to_string()),
        );
        assert_eq!(missing_entity.message(), "scene not found: nope");
        let shape = AnimClipPublicError::from_clip_assign_error(&ClipAssignError::NoSprite2d(
            "sign".to_string(),
        ));
        assert_eq!(shape.code(), ErrorCode::InvalidInput);
        assert_eq!(
            shape.message(),
            "entity 'sign' has no editor.Sprite2D component"
        );
        let invalid = AnimClipPublicError::invalid_input("bad clip");
        assert_eq!(invalid.code(), ErrorCode::InvalidInput);
        assert_eq!(invalid.message(), "bad clip");
    }
}
