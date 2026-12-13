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
        Ok(())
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
}
