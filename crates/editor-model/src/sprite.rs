//! Sprite Studio document + editing core (TASK-222, composable-studio C16).
//!
//! A Sprite Aseprite/LibreSprite/Pixelorama-style raster document as
//! pure serde data: a canvas of `width`×`height` pixels, an ordered
//! frame list (each frame a bottom-first layer stack), a palette,
//! per-frame durations (with a document `fps` default), named tags
//! (frame ranges) and slices (nine-slice metadata, C15). Pixels are
//! the model's own RGBA8 buffers (`Vec<[u8; 4]>`, row-major) — no
//! `image` crate dependency here; PNG conversion lives in
//! `editor-application` (native-only), exactly like the atlas CLI.
//!
//! ## Editing: typed ops with exact inverses
//!
//! All mutations go through [`SpriteOp`] + [`apply_op`], which returns
//! the mechanical inverse (same pattern as `AssetCommand`): paint /
//! erase capture overwritten pixels into a `SetPixels` restore op,
//! flood fill likewise, layer/frame removal captures the removed
//! subtree (`InsertLayer` / `InsertFrame` restore ops), flips are
//! self-inverse and quarter-turns invert by the opposite turn.
//! [`SpriteSession`] layers a cursor history (undo/redo), an optional
//! pixel selection (paint/fill are restricted to it), mirror symmetry
//! (a paint dab also lands mirrored — H, V or both), and an optimistic
//! revision counter (`expected_revision`, C01 pattern): a mismatched
//! expected revision rejects the op untouched.
//!
//! Declared semantics (no silent clamping):
//! - Brush footprints are clipped at canvas edges and at the
//!   selection; the dab *center* may be out of bounds only if at
//!   least the footprint logic yields no pixels (a fully-outside dab
//!   is a valid no-change op, still recorded with an empty restore).
//! - Flood fill is 4-connected, tolerance is the max per-channel
//!   absolute difference against the seed pixel (alpha included),
//!   and the seed must be inside the canvas and the selection.
//! - Layer index 0 is the BOTTOM of the stack; [`SpriteDocument::flatten_frame`]
//!   composites visible layers bottom→top (source-over, layer opacity
//!   and per-pixel mask multiply the source alpha). Hidden layers
//!   contribute nothing.
//! - Canvas transforms (flip/rotate of the whole canvas) also
//!   transform slice rects and nine-slice borders; they clear the
//!   session selection (selection is not part of undo history).
//! - Removing the last frame of a document or the last layer of a
//!   frame is an error: both lists are always non-empty.
//!
//! ## Composition, onion skin, playback
//!
//! [`SpriteDocument::flatten_frame`] is the pure composition contract
//! (what tests assert pixel-exactly). [`onion_composite`] composites
//! neighbouring frames as ghosts with alpha scaled by `strength^k`
//! for distance `k` (strongest neighbours first underneath, current
//! frame fully opaque on top; declared falloff, no wrap-around).
//! [`SpriteDocument::frame_index_at`] mirrors `AnimationClip`
//! semantics (loop wraps, non-loop clamps) over per-frame durations,
//! optionally inside a tag range — the parity contract with C08
//! clips (see `from_animation_clip` for importing an existing clip's
//! frames into a sprite).
//!
//! ## Export / import without metadata loss
//!
//! Two artifacts: a sheet (flattened frames in a strict row-major
//! grid, `cols = ceil(sqrt(n))`) and a sidecar JSON (the whole
//! [`SpriteDocument`] verbatim, [`SPRITE_FORMAT_VERSION`]). Importing
//! the PAIR recovers the document exactly (layers, palette, tags,
//! slices, durations); importing a sheet alone (via the C15 splitter
//! geometry) yields a single-layer sprite with declared defaults
//! ([`DEFAULT_SPRITE_FPS`], layer name `"Sheet"`, no tags/slices).
//! Sheet width/height must divide evenly by cols/rows on import.
//!
//! ## Persistence (GUI) and NOT_RUN
//!
//! [`SpriteStudioState`] persists under [`SPRITE_STUDIO_KEY`] and
//! mutates only through `Command::SetSpriteStudioState` (C12/C14
//! pattern), so GUI undo/redo ride the document operation log.
//! NOT_RUN in this slice: SDK/MCP/WebMCP/Code Mode/DSL dispatch
//! wiring (C14/C15 precedent — the Rust `SpriteSession` API, the
//! native CLI batch surface and the GUI panel are the exercised
//! surfaces; all types are serde so adapters can carry them once
//! wired), GPU texture formats (C15 evaluation stands: PNG is the
//! interchange), and tile consumption by a World Studio (C18 will
//! read `import_sheet` frames / flattened frames as tiles).

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::animation_clip::AnimationClip;
use crate::composition::QuarterTurn;
use crate::texture_set::{NineSlice, SplitSpec, split_sources};

/// Serialized format version of [`SpriteDocument`] / sidecar JSON.
pub const SPRITE_FORMAT_VERSION: u32 = 1;
/// `extension_data` key the sprite studio state persists under.
pub const SPRITE_STUDIO_KEY: &str = "sprite_studio";
/// Declared default frames-per-second for sheet-only imports and
/// new documents that do not state one.
pub const DEFAULT_SPRITE_FPS: u32 = 12;

/// Content revision (canonical JSON SHA-256 hex) of a sprite
/// document (TASK-765): the single token atlas provenance compares
/// against to identify a stale source, identical on every surface.
pub fn sprite_revision(document: &SpriteDocument) -> String {
    crate::revision::revision_of_json(document)
}
/// Duration (ms) of a frame with no explicit duration at `fps`.
pub fn default_frame_duration_ms(fps: u32) -> u32 {
    if fps == 0 {
        1000 / DEFAULT_SPRITE_FPS
    } else {
        (1000.0 / fps as f32).round().max(1.0) as u32
    }
}

/// One RGBA8 pixel, row-major channel order R,G,B,A.
pub type RgbaPixel = [u8; 4];
/// One palette entry (opaque RGB; alpha is a paint-time choice).
pub type RgbPixel = [u8; 3];

/// Errors returned by sprite validation, ops, composition and
/// import/export. Every variant is loud: a rejected op leaves the
/// document untouched.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum SpriteError {
    /// Document invariant broken (sizes, buffer lengths, tags...).
    #[error("invalid sprite document: {0}")]
    InvalidDocument(String),
    /// Unsupported serialized sprite format version.
    #[error("unsupported sprite format version: {0} (expected {SPRITE_FORMAT_VERSION})")]
    UnsupportedVersion(u32),
    /// Frame index outside the document.
    #[error("frame index {index} out of range (len {len})")]
    FrameOutOfRange {
        /// Offending index.
        index: usize,
        /// Frame count.
        len: usize,
    },
    /// Layer index outside its frame.
    #[error("layer index {layer} out of range in frame {frame} (len {len})")]
    LayerOutOfRange {
        /// Frame owning the layer.
        frame: usize,
        /// Offending layer index.
        layer: usize,
        /// Layer count in the frame.
        len: usize,
    },
    /// A pixel coordinate outside the canvas.
    #[error("pixel ({x}, {y}) outside canvas {width}x{height}")]
    PixelOutOfRange {
        /// Offending x (may be negative).
        x: i32,
        /// Offending y (may be negative).
        y: i32,
        /// Canvas width.
        width: u32,
        /// Canvas height.
        height: u32,
    },
    /// Brush specification inconsistent (zero size).
    #[error("invalid brush: {0}")]
    InvalidBrush(String),
    /// Selection operation inconsistent (size mismatch...).
    #[error("invalid selection: {0}")]
    InvalidSelection(String),
    /// Fill seed lies outside the active selection.
    #[error("fill seed ({x}, {y}) is outside the active selection")]
    OutsideSelection {
        /// Seed x.
        x: u32,
        /// Seed y.
        y: u32,
    },
    /// Named tag not defined in the document.
    #[error("sprite tag not found: {name}")]
    TagNotFound {
        /// Missing tag name.
        name: String,
    },
    /// Tag range invalid (empty, reversed or past the last frame).
    #[error("invalid tag range {name:?}: {from}..={to} (frames {len})")]
    InvalidTagRange {
        /// Tag name.
        name: String,
        /// First frame (inclusive).
        from: usize,
        /// Last frame (inclusive).
        to: usize,
        /// Frame count.
        len: usize,
    },
    /// Frame duration must be at least 1 ms.
    #[error("frame duration must be at least 1 ms, got {0}")]
    InvalidDuration(u32),
    /// Undo requested with an empty backward history.
    #[error("nothing to undo")]
    NothingToUndo,
    /// Redo requested with an empty forward history.
    #[error("nothing to redo")]
    NothingToRedo,
    /// Optimistic-concurrency rejection (C01 pattern).
    #[error("revision conflict: expected {expected}, actual {actual}")]
    RevisionConflict {
        /// Revision the caller expected.
        expected: u64,
        /// Session's current revision.
        actual: u64,
    },
    /// Sheet/clip import geometry inconsistent (uneven cells...).
    #[error("invalid sprite sheet import: {0}")]
    InvalidSheet(String),
    /// Sidecar JSON malformed or version-mismatched.
    #[error("invalid sprite sidecar: {0}")]
    InvalidSidecar(String),
    /// Onion-skin parameters out of declared range.
    #[error("invalid onion skin: {0}")]
    InvalidOnion(String),
}

// ─────────────────────────────────────────────────────────────────────────
// Document types
// ─────────────────────────────────────────────────────────────────────────

/// One layer of a frame: a named RGBA8 buffer with visibility,
/// opacity (0..=255 multiplier) and an optional per-pixel mask
/// (0..=255 multiplier, canvas-sized when present). Index 0 in a
/// frame's layer list is the BOTTOM of the stack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpriteLayer {
    /// Layer name (not required unique).
    pub name: String,
    /// Hidden layers contribute nothing to composition.
    #[serde(default = "default_visible")]
    pub visible: bool,
    /// Opacity multiplier 0..=255 applied to every pixel alpha.
    #[serde(default = "default_opacity")]
    pub opacity: u8,
    /// Row-major RGBA8 pixels, exactly `width*height` entries.
    pub pixels: Vec<RgbaPixel>,
    /// Optional per-pixel alpha multiplier (0..=255), canvas-sized.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<Vec<u8>>,
}

fn default_visible() -> bool {
    true
}

fn default_opacity() -> u8 {
    255
}

impl SpriteLayer {
    /// A fully transparent layer of the given canvas size.
    pub fn new(name: impl Into<String>, width: u32, height: u32) -> Self {
        Self {
            name: name.into(),
            visible: true,
            opacity: 255,
            pixels: vec![[0, 0, 0, 0]; (width as usize) * (height as usize)],
            mask: None,
        }
    }

    /// Pixel at `(x, y)`; `None` outside the canvas.
    pub fn pixel(&self, width: u32, x: u32, y: u32) -> Option<RgbaPixel> {
        self.pixels
            .get((y as usize) * (width as usize) + (x as usize))
            .copied()
    }

    /// Validate buffer lengths against the canvas size.
    pub fn validate(&self, width: u32, height: u32) -> Result<(), SpriteError> {
        let expected = (width as usize) * (height as usize);
        if self.pixels.len() != expected {
            return Err(SpriteError::InvalidDocument(format!(
                "layer {:?} has {} pixels, expected {expected} for {width}x{height}",
                self.name,
                self.pixels.len()
            )));
        }
        if let Some(mask) = &self.mask {
            if mask.len() != expected {
                return Err(SpriteError::InvalidDocument(format!(
                    "layer {:?} mask has {} entries, expected {expected}",
                    self.name,
                    mask.len()
                )));
            }
        }
        Ok(())
    }
}

/// One animation frame: how long it stays visible plus its layer
/// stack (index 0 = bottom).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpriteFrame {
    /// Visibility duration in ms (≥ 1, validated).
    pub duration_ms: u32,
    /// Layer stack, bottom first; always non-empty.
    pub layers: Vec<SpriteLayer>,
}

impl SpriteFrame {
    /// One transparent `"Layer 1"` layer frame.
    pub fn new(duration_ms: u32, width: u32, height: u32) -> Self {
        Self {
            duration_ms,
            layers: vec![SpriteLayer::new("Layer 1", width, height)],
        }
    }
}

/// A named inclusive frame range `[from, to]` (Aseprite tag).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpriteTag {
    /// Tag name (playback/batch lookup key).
    pub name: String,
    /// First frame index (inclusive).
    pub from: usize,
    /// Last frame index (inclusive).
    pub to: usize,
}

/// A named canvas rect with optional nine-slice borders (C15
/// [`NineSlice`] metadata, in canvas pixels).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpriteSlice {
    /// Slice name.
    pub name: String,
    /// Left edge in canvas px.
    pub x: u32,
    /// Top edge in canvas px.
    pub y: u32,
    /// Width in px (≥ 1).
    pub w: u32,
    /// Height in px (≥ 1).
    pub h: u32,
    /// Nine-slice borders in slice pixels, when declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nine_slice: Option<NineSlice>,
}

/// The whole sprite document: canvas size, palette, frames, tags
/// and slices. Pure serde data — the pixel buffers are the model's
/// own, convertible to/from `image` PNGs at the application layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpriteDocument {
    /// Serialized format version ([`SPRITE_FORMAT_VERSION`]).
    #[serde(default = "default_sprite_version")]
    pub format_version: u32,
    /// Canvas width in px (≥ 1).
    pub width: u32,
    /// Canvas height in px (≥ 1).
    pub height: u32,
    /// Document default fps (per-frame durations are authoritative
    /// once set; new frames start from this).
    #[serde(default = "default_sprite_fps")]
    pub fps: u32,
    /// Authoring palette (RGB entries; paint colors are free RGBA).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub palette: Vec<RgbPixel>,
    /// Frames in playback order; always non-empty.
    pub frames: Vec<SpriteFrame>,
    /// Named frame ranges for batch ops and tag playback.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<SpriteTag>,
    /// Named canvas slices (nine-slice metadata).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slices: Vec<SpriteSlice>,
    /// True when this document came from a bare sheet PNG without
    /// a sidecar ([`SpriteDocument::import_sheet`], TASK-820): a
    /// flattened derivative, never an authored multilayer source.
    /// Default false and skipped when false, so pre-existing
    /// sidecars serialize byte-identically (their content
    /// revision is unchanged).
    #[serde(default, skip_serializing_if = "is_false")]
    pub derived_only: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn default_sprite_version() -> u32 {
    SPRITE_FORMAT_VERSION
}

fn default_sprite_fps() -> u32 {
    DEFAULT_SPRITE_FPS
}

impl SpriteDocument {
    /// A blank document: one frame, one transparent layer.
    pub fn new(width: u32, height: u32, fps: u32) -> Self {
        let fps = if fps == 0 { DEFAULT_SPRITE_FPS } else { fps };
        Self {
            format_version: SPRITE_FORMAT_VERSION,
            width,
            height,
            fps,
            palette: Vec::new(),
            frames: vec![SpriteFrame::new(
                default_frame_duration_ms(fps),
                width,
                height,
            )],
            tags: Vec::new(),
            slices: Vec::new(),
            derived_only: false,
        }
    }

    /// Validate every document invariant. Malformed persisted data
    /// fails here instead of composing garbage.
    pub fn validate(&self) -> Result<(), SpriteError> {
        if self.format_version != SPRITE_FORMAT_VERSION {
            return Err(SpriteError::UnsupportedVersion(self.format_version));
        }
        if self.width == 0 || self.height == 0 {
            return Err(SpriteError::InvalidDocument(format!(
                "canvas size must be positive, got {}x{}",
                self.width, self.height
            )));
        }
        if self.fps == 0 {
            return Err(SpriteError::InvalidDocument(
                "fps must be at least 1".to_string(),
            ));
        }
        if self.frames.is_empty() {
            return Err(SpriteError::InvalidDocument(
                "document must define at least one frame".to_string(),
            ));
        }
        for (fi, frame) in self.frames.iter().enumerate() {
            if frame.duration_ms == 0 {
                return Err(SpriteError::InvalidDuration(0));
            }
            if frame.layers.is_empty() {
                return Err(SpriteError::InvalidDocument(format!(
                    "frame {fi} must define at least one layer"
                )));
            }
            for layer in &frame.layers {
                layer.validate(self.width, self.height)?;
            }
        }
        for tag in &self.tags {
            self.validate_tag(tag)?;
        }
        for slice in &self.slices {
            self.validate_slice(slice)?;
        }
        Ok(())
    }

    /// Validate one tag's range against the frame list.
    pub fn validate_tag(&self, tag: &SpriteTag) -> Result<(), SpriteError> {
        if tag.from > tag.to || tag.to >= self.frames.len() {
            return Err(SpriteError::InvalidTagRange {
                name: tag.name.clone(),
                from: tag.from,
                to: tag.to,
                len: self.frames.len(),
            });
        }
        Ok(())
    }

    /// The tag named `name`, when defined.
    pub fn tag(&self, name: &str) -> Option<&SpriteTag> {
        self.tags.iter().find(|t| t.name == name)
    }

    /// Absolute frame indices covered by a tag (inclusive range).
    pub fn tag_frames(&self, name: &str) -> Result<Vec<usize>, SpriteError> {
        let tag = self.tag(name).ok_or_else(|| SpriteError::TagNotFound {
            name: name.to_string(),
        })?;
        self.validate_tag(tag)?;
        Ok((tag.from..=tag.to).collect())
    }

    /// Validate one slice (in bounds, nine-slice not crossing).
    pub fn validate_slice(&self, slice: &SpriteSlice) -> Result<(), SpriteError> {
        let bad = |reason: String| {
            SpriteError::InvalidDocument(format!("slice {:?}: {reason}", slice.name))
        };
        if slice.w == 0 || slice.h == 0 {
            return Err(bad("slice size must be positive".to_string()));
        }
        if slice.x as u64 + slice.w as u64 > self.width as u64
            || slice.y as u64 + slice.h as u64 > self.height as u64
        {
            return Err(bad(format!(
                "rect {}..{}x{}..{} exceeds canvas {}x{}",
                slice.x,
                slice.x + slice.w,
                slice.y,
                slice.y + slice.h,
                self.width,
                self.height
            )));
        }
        if let Some(ns) = &slice.nine_slice {
            ns.validate_for(
                &crate::ids::StableId::new(slice.name.clone()),
                slice.w,
                slice.h,
            )
            .map_err(|e| bad(e.to_string()))?;
        }
        Ok(())
    }

    /// Frame at `index`, or the typed out-of-range error.
    pub fn frame(&self, index: usize) -> Result<&SpriteFrame, SpriteError> {
        self.frames.get(index).ok_or(SpriteError::FrameOutOfRange {
            index,
            len: self.frames.len(),
        })
    }

    /// Layer at `(frame, layer)`, or the typed out-of-range error.
    pub fn layer(&self, frame: usize, layer: usize) -> Result<&SpriteLayer, SpriteError> {
        let frame_ref = self.frame(frame)?;
        frame_ref
            .layers
            .get(layer)
            .ok_or(SpriteError::LayerOutOfRange {
                frame,
                layer,
                len: frame_ref.layers.len(),
            })
    }

    /// Mutable layer at `(frame, layer)` (internal apply path).
    fn layer_mut(&mut self, frame: usize, layer: usize) -> Result<&mut SpriteLayer, SpriteError> {
        let len = self.frames.len();
        let frame_ref = self
            .frames
            .get_mut(frame)
            .ok_or(SpriteError::FrameOutOfRange { index: frame, len })?;
        let llen = frame_ref.layers.len();
        frame_ref
            .layers
            .get_mut(layer)
            .ok_or(SpriteError::LayerOutOfRange {
                frame,
                layer,
                len: llen,
            })
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Composition + onion skin (pure pixel contracts)
// ─────────────────────────────────────────────────────────────────────────

/// Source-over composite `src` onto `dst` with an extra alpha
/// multiplier (`0.0..=1.0`, clamped). Straight-alpha f32 math with
/// round-to-nearest per channel; a fully transparent result keeps
/// RGB = 0 (canonical transparent black).
pub fn composite_over(dst: &mut RgbaPixel, src: RgbaPixel, alpha_scale: f32) {
    let scale = alpha_scale.clamp(0.0, 1.0);
    let sa = (src[3] as f32 / 255.0) * scale;
    if sa <= 0.0 {
        return;
    }
    let da = dst[3] as f32 / 255.0;
    let oa = sa + da * (1.0 - sa);
    if oa <= 0.0 {
        *dst = [0, 0, 0, 0];
        return;
    }
    let mut out = [0u8; 4];
    for c in 0..3 {
        let sc = src[c] as f32 / 255.0;
        let dc = dst[c] as f32 / 255.0;
        let oc = (sc * sa + dc * da * (1.0 - sa)) / oa;
        out[c] = (oc.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    out[3] = (oa.clamp(0.0, 1.0) * 255.0).round() as u8;
    *dst = out;
}

impl SpriteDocument {
    /// Flatten one frame: visible layers bottom→top, source-over,
    /// each layer's opacity and per-pixel mask multiplying its
    /// alpha. This is THE composition contract (tests assert exact
    /// pixel values; hidden layers contribute nothing).
    pub fn flatten_frame(&self, frame: usize) -> Result<Vec<RgbaPixel>, SpriteError> {
        let frame = self.frame(frame)?;
        let mut out = vec![[0, 0, 0, 0]; (self.width as usize) * (self.height as usize)];
        for layer in &frame.layers {
            if !layer.visible || layer.opacity == 0 {
                continue;
            }
            let opacity_scale = layer.opacity as f32 / 255.0;
            for (i, px) in layer.pixels.iter().enumerate() {
                let mask_scale = match &layer.mask {
                    Some(mask) => mask[i] as f32 / 255.0,
                    None => 1.0,
                };
                composite_over(&mut out[i], *px, opacity_scale * mask_scale);
            }
        }
        Ok(out)
    }

    /// Flatten every frame, in order.
    pub fn flatten_all(&self) -> Result<Vec<Vec<RgbaPixel>>, SpriteError> {
        (0..self.frames.len())
            .map(|i| self.flatten_frame(i))
            .collect()
    }

    /// Frame index visible at `elapsed_ms` since playback start,
    /// mirroring `AnimationClip::frame_index_at`: looping wraps over
    /// the cycle, non-looping clamps to the last frame. With
    /// `tag = Some(name)` playback is confined to the tag's inclusive
    /// range and loops/clamps inside it; the returned index is
    /// absolute. Returns `None` for an empty frame list (invalid
    /// documents only — `validate` rejects those).
    pub fn frame_index_at(
        &self,
        elapsed_ms: u64,
        tag: Option<&str>,
        loop_: bool,
    ) -> Result<Option<usize>, SpriteError> {
        let (from, to) = match tag {
            Some(name) => {
                let t = self.tag(name).ok_or_else(|| SpriteError::TagNotFound {
                    name: name.to_string(),
                })?;
                self.validate_tag(t)?;
                (t.from, t.to)
            }
            None => {
                if self.frames.is_empty() {
                    return Ok(None);
                }
                (0, self.frames.len() - 1)
            }
        };
        let mut acc: u64 = 0;
        for i in from..=to {
            let dur = self.frames[i].duration_ms as u64;
            if elapsed_ms < acc + dur {
                return Ok(Some(i));
            }
            acc += dur;
        }
        if loop_ && acc > 0 {
            let wrapped = elapsed_ms % acc;
            return self.frame_index_at(wrapped, tag, loop_);
        }
        Ok(Some(to))
    }
}

/// Onion-skin composite: the flattened `current` frame on top,
/// neighbouring frames underneath as ghosts. Ghost at distance
/// `k` (1 = adjacent) has its alpha scaled by `strength^k`
/// (declared exponential falloff). Both previous (`current-k`) and
/// next (`current+k`) frames ghost; missing neighbours are skipped
/// (no wrap). Farthest ghosts composite first. `strength` must be
/// in `(0.0, 1.0]`; `depth = 0` returns the plain flattened frame.
pub fn onion_composite(
    doc: &SpriteDocument,
    current: usize,
    depth: usize,
    strength: f32,
) -> Result<Vec<RgbaPixel>, SpriteError> {
    doc.frame(current)?;
    if !strength.is_finite() || strength <= 0.0 || strength > 1.0 {
        return Err(SpriteError::InvalidOnion(format!(
            "strength must be in (0, 1], got {strength}"
        )));
    }
    let mut out = vec![[0, 0, 0, 0]; (doc.width as usize) * (doc.height as usize)];
    // Farthest first so nearer ghosts paint over them.
    for k in (1..=depth).rev() {
        let scale = strength.powi(k as i32);
        for neighbour in [
            (current as i64).checked_sub(k as i64),
            (current as i64).checked_add(k as i64),
        ] {
            let Some(idx) = neighbour else { continue };
            if idx < 0 || idx as usize >= doc.frames.len() {
                continue;
            }
            let flat = doc.flatten_frame(idx as usize)?;
            for (i, px) in flat.iter().enumerate() {
                composite_over(&mut out[i], *px, scale);
            }
        }
    }
    let flat = doc.flatten_frame(current)?;
    for (i, px) in flat.iter().enumerate() {
        composite_over(&mut out[i], *px, 1.0);
    }
    Ok(out)
}

// ─────────────────────────────────────────────────────────────────────────
// Brushes, selections, symmetry
// ─────────────────────────────────────────────────────────────────────────

/// Brush footprint shape (both symmetric, so a mirrored dab is the
/// footprint at the mirrored center).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrushShape {
    /// `size`×`size` square centered on the dab.
    Square,
    /// Disc of diameter `size` centered on the dab.
    Circle,
}

/// Declared brush: footprint size in px (≥ 1) and shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrushSpec {
    /// Footprint diameter in px (≥ 1).
    pub size: u32,
    /// Footprint shape.
    pub shape: BrushShape,
}

impl Default for BrushSpec {
    fn default() -> Self {
        Self {
            size: 1,
            shape: BrushShape::Square,
        }
    }
}

impl BrushSpec {
    /// Validate the spec (size ≥ 1).
    pub fn validate(&self) -> Result<(), SpriteError> {
        if self.size == 0 {
            return Err(SpriteError::InvalidBrush(
                "brush size must be at least 1".to_string(),
            ));
        }
        Ok(())
    }

    /// Footprint offsets `(dx, dy)` around the dab center, in
    /// deterministic row-major order. For `size = n` the offsets
    /// span `-(n/2)..=(n-1-n/2)` (integer division), so a size-1
    /// brush is exactly the center pixel and even sizes extend
    /// up-left. Circle keeps offsets with `dx²+dy² ≤ (n/2)²` in
    /// f32 (size 1 → just the center).
    pub fn footprint(&self) -> Vec<(i32, i32)> {
        let n = self.size as i32;
        let lo = -(n / 2);
        let hi = lo + n - 1;
        let radius = self.size as f32 / 2.0;
        let mut out = Vec::new();
        for dy in lo..=hi {
            for dx in lo..=hi {
                let inside = match self.shape {
                    BrushShape::Square => true,
                    BrushShape::Circle => {
                        let d2 = (dx * dx + dy * dy) as f32;
                        // size 1: radius 0.5 keeps only (0,0).
                        d2 <= radius * radius || (self.size == 1 && dx == 0 && dy == 0)
                    }
                };
                if inside {
                    out.push((dx, dy));
                }
            }
        }
        out
    }
}

/// A canvas-sized boolean pixel selection (rect algebra:
/// replace / union / subtract / intersect). Owned by
/// [`SpriteSession`], not persisted in the document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelSelection {
    /// Canvas width the mask was built for.
    pub width: u32,
    /// Canvas height the mask was built for.
    pub height: u32,
    /// Row-major selected flags, `width*height` entries.
    pub mask: Vec<bool>,
}

/// How a rect combines into an existing selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionCombine {
    /// Discard the old selection, keep only the rect.
    Replace,
    /// Rect pixels become selected (old selection kept).
    Union,
    /// Rect pixels become unselected.
    Subtract,
    /// Keep only pixels selected before AND inside the rect.
    Intersect,
}

impl PixelSelection {
    /// Empty selection over a canvas.
    pub fn empty(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            mask: vec![false; (width as usize) * (height as usize)],
        }
    }

    /// Selection holding exactly the rect (clipped to the canvas;
    /// a fully-outside rect yields an empty selection).
    pub fn from_rect(width: u32, height: u32, x: i32, y: i32, w: u32, h: u32) -> Self {
        let mut sel = Self::empty(width, height);
        // Direct clipped-rect fill (no recursion through combine).
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x as i64 + w as i64).min(width as i64);
        let y1 = (y as i64 + h as i64).min(height as i64);
        if x1 > x0 as i64 && y1 > y0 as i64 {
            for yy in y0..(y1 as i32) {
                for xx in x0..(x1 as i32) {
                    let i = (yy as usize) * (width as usize) + (xx as usize);
                    sel.mask[i] = true;
                }
            }
        }
        sel
    }

    /// Combine a rect (clipped to the canvas) into the mask.
    /// Canvas size mismatch is a typed error.
    pub fn combine_rect(
        &mut self,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        mode: SelectionCombine,
    ) -> Result<(), SpriteError> {
        self.combine_mask(&Self::from_rect(self.width, self.height, x, y, w, h), mode)
    }

    /// Combine another same-canvas selection into this one.
    pub fn combine_mask(
        &mut self,
        other: &PixelSelection,
        mode: SelectionCombine,
    ) -> Result<(), SpriteError> {
        if other.width != self.width || other.height != self.height {
            return Err(SpriteError::InvalidSelection(format!(
                "selection canvas {}x{} mismatches {}x{}",
                other.width, other.height, self.width, self.height
            )));
        }
        for (m, o) in self.mask.iter_mut().zip(&other.mask) {
            *m = match mode {
                SelectionCombine::Replace => *o,
                SelectionCombine::Union => *m || *o,
                SelectionCombine::Subtract => *m && !*o,
                SelectionCombine::Intersect => *m && *o,
            };
        }
        Ok(())
    }

    /// Clear every pixel.
    pub fn clear(&mut self) {
        self.mask.iter_mut().for_each(|m| *m = false);
    }

    /// Whether `(x, y)` is selected (false outside the canvas).
    pub fn contains(&self, x: u32, y: u32) -> bool {
        self.mask
            .get((y as usize) * (self.width as usize) + (x as usize))
            .copied()
            .unwrap_or(false)
    }

    /// Whether no pixel is selected.
    pub fn is_empty(&self) -> bool {
        self.mask.iter().all(|m| !*m)
    }

    /// Whether the mask covers the whole canvas.
    pub fn is_full(&self) -> bool {
        self.mask.iter().all(|m| *m)
    }
}

/// Mirror symmetry for paint/erase dabs: the dab also lands at the
/// horizontally and/or vertically mirrored center (both = four
/// quadrants). Applied by [`SpriteSession`], which expands one
/// paint op into a `Batch` of mirrored dabs under one history entry.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Symmetry {
    /// Mirror across the vertical canvas axis (left ↔ right).
    #[serde(default)]
    pub mirror_h: bool,
    /// Mirror across the horizontal canvas axis (top ↔ bottom).
    #[serde(default)]
    pub mirror_v: bool,
}

impl Symmetry {
    /// The dab centers produced by `(x, y)` under this symmetry on
    /// a `width`×`height` canvas, deduplicated, primary first.
    pub fn centers(&self, width: u32, height: u32, x: i32, y: i32) -> Vec<(i32, i32)> {
        let mut out = vec![(x, y)];
        let mx = width as i32 - 1 - x;
        let my = height as i32 - 1 - y;
        if self.mirror_h && (mx, y) != (x, y) {
            out.push((mx, y));
        }
        if self.mirror_v && !out.contains(&(x, my)) {
            out.push((x, my));
        }
        if self.mirror_h && self.mirror_v && !out.contains(&(mx, my)) {
            out.push((mx, my));
        }
        out
    }

    /// True when no mirroring is active.
    pub fn is_off(&self) -> bool {
        !self.mirror_h && !self.mirror_v
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Typed operations with exact inverses
// ─────────────────────────────────────────────────────────────────────────

/// One typed sprite edit. [`apply_op`] returns the mechanical
/// inverse; [`SpriteSession`] records forward+inverse pairs for
/// cursor undo/redo. `SetPixels`, `InsertLayer`, `RestoreFrame` and
/// `RemoveFrameWithTags` are restore primitives (normally only
/// produced as inverses; they ignore the selection so undo always
/// restores exactly).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SpriteOp {
    /// Paint a brush dab of `color` centered at `(x, y)` (may be
    /// partially off-canvas; clipped). Inverse captures old pixels.
    Paint {
        /// Frame index.
        frame: usize,
        /// Layer index.
        layer: usize,
        /// Dab center x (may be negative / off-canvas).
        x: i32,
        /// Dab center y (may be negative / off-canvas).
        y: i32,
        /// Paint color.
        color: RgbaPixel,
        /// Brush footprint.
        brush: BrushSpec,
    },
    /// Erase a brush dab (paints transparent black).
    Erase {
        /// Frame index.
        frame: usize,
        /// Layer index.
        layer: usize,
        /// Dab center x.
        x: i32,
        /// Dab center y.
        y: i32,
        /// Brush footprint.
        brush: BrushSpec,
    },
    /// Flood-fill from `(x, y)` (4-connected; neighbor qualifies when
    /// its max per-channel |diff| from the seed pixel ≤ `tolerance`).
    Fill {
        /// Frame index.
        frame: usize,
        /// Layer index.
        layer: usize,
        /// Seed x (must be inside the canvas).
        x: u32,
        /// Seed y (must be inside the canvas).
        y: u32,
        /// Fill color.
        color: RgbaPixel,
        /// Per-channel tolerance against the seed color.
        tolerance: u8,
    },
    /// Restore primitive: write exact pixels (inverse of
    /// Paint/Erase/Fill). Ignores the selection.
    SetPixels {
        /// Frame index.
        frame: usize,
        /// Layer index.
        layer: usize,
        /// `(x, y, color)` triples (all must be in bounds).
        pixels: Vec<(u32, u32, RgbaPixel)>,
    },
    /// Add a transparent layer (`index = None` → top of stack).
    AddLayer {
        /// Frame index.
        frame: usize,
        /// Insertion index, or `None` for top.
        index: Option<usize>,
        /// New layer name.
        name: String,
    },
    /// Restore primitive: insert a captured layer (inverse of
    /// `RemoveLayer`).
    InsertLayer {
        /// Frame index.
        frame: usize,
        /// Insertion index (0..=len).
        index: usize,
        /// Captured layer (validated against the canvas).
        layer: SpriteLayer,
    },
    /// Remove a layer (never the frame's last layer).
    RemoveLayer {
        /// Frame index.
        frame: usize,
        /// Layer index.
        layer: usize,
    },
    /// Duplicate a layer directly above the original, named
    /// `"<name> copy"`.
    DuplicateLayer {
        /// Frame index.
        frame: usize,
        /// Source layer index.
        layer: usize,
    },
    /// Rename a layer.
    RenameLayer {
        /// Frame index.
        frame: usize,
        /// Layer index.
        layer: usize,
        /// New name.
        name: String,
    },
    /// Show/hide a layer (hidden layers skip composition).
    SetLayerVisible {
        /// Frame index.
        frame: usize,
        /// Layer index.
        layer: usize,
        /// New visibility.
        visible: bool,
    },
    /// Set a layer's opacity multiplier (0..=255).
    SetLayerOpacity {
        /// Frame index.
        frame: usize,
        /// Layer index.
        layer: usize,
        /// New opacity.
        opacity: u8,
    },
    /// Set or clear a layer's per-pixel mask (`None` clears; a
    /// present mask must be canvas-sized).
    SetLayerMask {
        /// Frame index.
        frame: usize,
        /// Layer index.
        layer: usize,
        /// New mask.
        mask: Option<Vec<u8>>,
    },
    /// Move a layer: remove at `from`, insert at `to`.
    MoveLayer {
        /// Frame index.
        frame: usize,
        /// Source index.
        from: usize,
        /// Destination index (0..len).
        to: usize,
    },
    /// Add a blank frame (`index = None` → append). Tags starting
    /// after the insertion point shift; a tag containing the point
    /// expands to cover the new frame.
    AddFrame {
        /// Insertion index, or `None` to append.
        index: Option<usize>,
        /// New frame duration in ms (≥ 1).
        duration_ms: u32,
    },
    /// Duplicate a frame (tags unchanged — the copy joins no tag).
    DuplicateFrame {
        /// Source frame index.
        frame: usize,
    },
    /// Remove a frame (never the document's last frame). Tags are
    /// adjusted: ranges after it shift down, a containing range
    /// shrinks, a single-frame tag on it is dropped.
    RemoveFrame {
        /// Frame index.
        frame: usize,
    },
    /// Restore primitive with exact tag snapshot (inverse of
    /// `RemoveFrame`).
    RestoreFrame {
        /// Insertion index (0..=len).
        index: usize,
        /// Captured frame.
        frame: SpriteFrame,
        /// Tag list to restore verbatim.
        tags: Vec<SpriteTag>,
    },
    /// Remove a frame and install an exact tag snapshot (inverse
    /// of `RestoreFrame`).
    RemoveFrameWithTags {
        /// Frame index.
        frame: usize,
        /// Tag list to install verbatim.
        tags: Vec<SpriteTag>,
    },
    /// Remove a frame without touching tags (inverse of
    /// `DuplicateFrame`).
    RemoveFrameExact {
        /// Frame index.
        frame: usize,
    },
    /// Set a frame's duration (≥ 1 ms).
    SetFrameDuration {
        /// Frame index.
        frame: usize,
        /// New duration in ms.
        duration_ms: u32,
    },
    /// Flip every layer of a frame horizontally (self-inverse).
    FlipFrameH {
        /// Frame index.
        frame: usize,
    },
    /// Flip every layer of a frame vertically (self-inverse).
    FlipFrameV {
        /// Frame index.
        frame: usize,
    },
    /// Flip one layer horizontally (self-inverse).
    FlipLayerH {
        /// Frame index.
        frame: usize,
        /// Layer index.
        layer: usize,
    },
    /// Flip one layer vertically (self-inverse).
    FlipLayerV {
        /// Frame index.
        frame: usize,
        /// Layer index.
        layer: usize,
    },
    /// Flip the whole canvas horizontally — every frame/layer plus
    /// slice rects and nine-slice borders (self-inverse).
    FlipCanvasH,
    /// Flip the whole canvas vertically (self-inverse).
    FlipCanvasV,
    /// Rotate every layer of a frame by quarter turns (lossless).
    RotateFrame {
        /// Frame index.
        frame: usize,
        /// Turn to apply.
        turn: QuarterTurn,
    },
    /// Rotate one layer by quarter turns (lossless).
    RotateLayer {
        /// Frame index.
        frame: usize,
        /// Layer index.
        layer: usize,
        /// Turn to apply.
        turn: QuarterTurn,
    },
    /// Rotate the whole canvas (dimensions swap on 90° turns;
    /// slices/nine-slice borders transform along).
    RotateCanvas {
        /// Turn to apply.
        turn: QuarterTurn,
    },
    /// Replace the palette.
    SetPalette {
        /// New palette.
        palette: Vec<RgbPixel>,
    },
    /// Append one palette color.
    AddPaletteColor {
        /// Color to append.
        color: RgbPixel,
    },
    /// Atomic group: applied in order; on any failure the already
    /// applied prefix is rolled back via the collected inverses and
    /// the error propagates. Inverse = reversed inverses.
    Batch {
        /// Human label (history display).
        label: String,
        /// Child ops in application order.
        ops: Vec<SpriteOp>,
    },
}

/// Batch-applicable transform kinds for [`batch_transform_op`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchTransform {
    /// Flip each frame horizontally.
    FlipH,
    /// Flip each frame vertically.
    FlipV,
    /// Rotate each frame 90° clockwise.
    RotateCw90,
    /// Rotate each frame 90° counter-clockwise.
    RotateCcw90,
    /// Rotate each frame 180°.
    Rotate180,
}

/// Build a `Batch` op applying one transform to every listed frame
/// (e.g. all frames, an inclusive range, or a tag's frames). The op
/// is validated/applied by [`apply_op`] / [`SpriteSession`].
pub fn batch_transform_op(frames: &[usize], transform: BatchTransform) -> SpriteOp {
    let ops: Vec<SpriteOp> = frames
        .iter()
        .map(|&frame| match transform {
            BatchTransform::FlipH => SpriteOp::FlipFrameH { frame },
            BatchTransform::FlipV => SpriteOp::FlipFrameV { frame },
            BatchTransform::RotateCw90 => SpriteOp::RotateFrame {
                frame,
                turn: QuarterTurn::Cw90,
            },
            BatchTransform::RotateCcw90 => SpriteOp::RotateFrame {
                frame,
                turn: QuarterTurn::Ccw90,
            },
            BatchTransform::Rotate180 => SpriteOp::RotateFrame {
                frame,
                turn: QuarterTurn::Cw180,
            },
        })
        .collect();
    SpriteOp::Batch {
        label: format!("batch transform over {} frame(s)", ops.len()),
        ops,
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Pixel-buffer transforms (lossless quarter turns / flips)
// ─────────────────────────────────────────────────────────────────────────

fn flip_h_buffer<T: Copy>(src: &[T], w: u32, h: u32) -> Vec<T> {
    let mut out = vec![src[0]; src.len()];
    for y in 0..h {
        for x in 0..w {
            out[(y * w + x) as usize] = src[(y * w + (w - 1 - x)) as usize];
        }
    }
    out
}

fn flip_v_buffer<T: Copy>(src: &[T], w: u32, h: u32) -> Vec<T> {
    let mut out = vec![src[0]; src.len()];
    for y in 0..h {
        for x in 0..w {
            out[(y * w + x) as usize] = src[((h - 1 - y) * w + x) as usize];
        }
    }
    out
}

/// Rotate a row-major buffer by quarter turns in y-down space
/// (pixel-center mapping matching `QuarterTurn::rotate`):
/// Cw90: `src(x,y) → dst(h-1-y, x)` in an `h`×`w` buffer.
fn rotate_buffer<T: Copy>(src: &[T], w: u32, h: u32, turn: QuarterTurn) -> (Vec<T>, u32, u32) {
    match turn {
        QuarterTurn::None => (src.to_vec(), w, h),
        QuarterTurn::Cw180 => {
            let mut out = vec![src[0]; src.len()];
            for y in 0..h {
                for x in 0..w {
                    out[((h - 1 - y) * w + (w - 1 - x)) as usize] = src[(y * w + x) as usize];
                }
            }
            (out, w, h)
        }
        QuarterTurn::Cw90 => {
            let (nw, nh) = (h, w);
            let mut out = vec![src[0]; src.len()];
            for y in 0..h {
                for x in 0..w {
                    let (dx, dy) = (h - 1 - y, x);
                    out[(dy * nw + dx) as usize] = src[(y * w + x) as usize];
                }
            }
            (out, nw, nh)
        }
        QuarterTurn::Ccw90 => {
            let (nw, nh) = (h, w);
            let mut out = vec![src[0]; src.len()];
            for y in 0..h {
                for x in 0..w {
                    let (dx, dy) = (y, w - 1 - x);
                    out[(dy * nw + dx) as usize] = src[(y * w + x) as usize];
                }
            }
            (out, nw, nh)
        }
    }
}

fn transform_slice_flip_h(slice: &mut SpriteSlice, canvas_w: u32) {
    slice.x = canvas_w - slice.x - slice.w;
    if let Some(ns) = &mut slice.nine_slice {
        std::mem::swap(&mut ns.left, &mut ns.right);
    }
}

fn transform_slice_flip_v(slice: &mut SpriteSlice, canvas_h: u32) {
    slice.y = canvas_h - slice.y - slice.h;
    if let Some(ns) = &mut slice.nine_slice {
        std::mem::swap(&mut ns.top, &mut ns.bottom);
    }
}

fn transform_slice_rotate(slice: &mut SpriteSlice, turn: QuarterTurn, old_w: u32, old_h: u32) {
    let (x, y, w, h) = (slice.x, slice.y, slice.w, slice.h);
    match turn {
        QuarterTurn::None => {}
        QuarterTurn::Cw180 => {
            slice.x = old_w - x - w;
            slice.y = old_h - y - h;
            if let Some(ns) = &mut slice.nine_slice {
                std::mem::swap(&mut ns.left, &mut ns.right);
                std::mem::swap(&mut ns.top, &mut ns.bottom);
            }
        }
        QuarterTurn::Cw90 => {
            slice.x = old_h - y - h;
            slice.y = x;
            slice.w = h;
            slice.h = w;
            if let Some(ns) = &mut slice.nine_slice {
                let (l, r, t, b) = (ns.left, ns.right, ns.top, ns.bottom);
                ns.left = b;
                ns.right = t;
                ns.top = l;
                ns.bottom = r;
            }
        }
        QuarterTurn::Ccw90 => {
            slice.x = y;
            slice.y = old_w - x - w;
            slice.w = h;
            slice.h = w;
            if let Some(ns) = &mut slice.nine_slice {
                let (l, r, t, b) = (ns.left, ns.right, ns.top, ns.bottom);
                ns.left = t;
                ns.right = b;
                ns.top = r;
                ns.bottom = l;
            }
        }
    }
}

/// Tag adjustment on frame insertion (see `SpriteOp::AddFrame`).
fn adjust_tags_insert(tags: &mut [SpriteTag], index: usize) {
    for tag in tags.iter_mut() {
        if tag.from > index {
            tag.from += 1;
            tag.to += 1;
        } else if index <= tag.to {
            tag.to += 1;
        }
    }
}

/// Tag adjustment on frame removal (see `SpriteOp::RemoveFrame`).
fn adjust_tags_remove(tags: &mut Vec<SpriteTag>, index: usize) {
    tags.retain_mut(|tag| {
        if tag.from > index {
            tag.from -= 1;
            tag.to -= 1;
            true
        } else if index <= tag.to {
            if tag.from == tag.to {
                return false; // single-frame tag on the removed frame
            }
            tag.to -= 1;
            true
        } else {
            true
        }
    });
}

fn frame_mut<'a>(
    doc: &'a mut SpriteDocument,
    index: usize,
) -> Result<&'a mut SpriteFrame, SpriteError> {
    let len = doc.frames.len();
    doc.frames
        .get_mut(index)
        .ok_or(SpriteError::FrameOutOfRange { index, len })
}

fn check_buffer(len: usize, w: u32, h: u32, what: &str) -> Result<(), SpriteError> {
    let expected = (w as usize) * (h as usize);
    if len != expected {
        return Err(SpriteError::InvalidDocument(format!(
            "{what} buffer has {len} entries, expected {expected} for {w}x{h}"
        )));
    }
    Ok(())
}

/// Flip one layer's pixels (+mask) horizontally/vertically.
fn flip_layer_in_place(
    doc: &mut SpriteDocument,
    frame: usize,
    layer: usize,
    horizontal: bool,
) -> Result<(), SpriteError> {
    let (w, h) = (doc.width, doc.height);
    let layer = doc.layer_mut(frame, layer)?;
    check_buffer(layer.pixels.len(), w, h, "layer")?;
    layer.pixels = if horizontal {
        flip_h_buffer(&layer.pixels, w, h)
    } else {
        flip_v_buffer(&layer.pixels, w, h)
    };
    if let Some(mask) = &layer.mask {
        let flipped = if horizontal {
            flip_h_buffer(mask, w, h)
        } else {
            flip_v_buffer(mask, w, h)
        };
        layer.mask = Some(flipped);
    }
    Ok(())
}

/// Rotate one layer in place. 90° turns require a square canvas
/// (otherwise the rotated buffer would no longer match the canvas
/// and pixels would be lost — rotate the canvas instead); 180°
/// works at any aspect. This keeps every accepted rotation lossless.
fn rotate_layer_in_place(
    doc: &mut SpriteDocument,
    frame: usize,
    layer: usize,
    turn: QuarterTurn,
) -> Result<(), SpriteError> {
    let (w, h) = (doc.width, doc.height);
    if matches!(turn, QuarterTurn::Cw90 | QuarterTurn::Ccw90) && w != h {
        return Err(SpriteError::InvalidDocument(format!(
            "rotating a frame/layer by quarter turns on a non-square canvas ({w}x{h}) would resize it; rotate the canvas instead"
        )));
    }
    let layer = doc.layer_mut(frame, layer)?;
    check_buffer(layer.pixels.len(), w, h, "layer")?;
    let (pixels, _, _) = rotate_buffer(&layer.pixels, w, h, turn);
    layer.pixels = pixels;
    if let Some(mask) = &layer.mask {
        let (rotated, _, _) = rotate_buffer(mask, w, h, turn);
        layer.mask = Some(rotated);
    }
    Ok(())
}

/// Apply one dab; returns the captured previous pixels.
fn paint_dab(
    doc: &mut SpriteDocument,
    frame: usize,
    layer: usize,
    x: i32,
    y: i32,
    color: RgbaPixel,
    brush: &BrushSpec,
    selection: Option<&PixelSelection>,
) -> Result<Vec<(u32, u32, RgbaPixel)>, SpriteError> {
    brush.validate()?;
    let (w, h) = (doc.width, doc.height);
    let layer_ref = doc.layer_mut(frame, layer)?;
    check_buffer(layer_ref.pixels.len(), w, h, "layer")?;
    let mut captured = Vec::new();
    for (dx, dy) in brush.footprint() {
        let px = x + dx;
        let py = y + dy;
        if px < 0 || py < 0 || px as u32 >= w || py as u32 >= h {
            continue;
        }
        let (px, py) = (px as u32, py as u32);
        if let Some(sel) = selection {
            if !sel.contains(px, py) {
                continue;
            }
        }
        let i = (py * w + px) as usize;
        let old = layer_ref.pixels[i];
        if old != color {
            captured.push((px, py, old));
            layer_ref.pixels[i] = color;
        }
    }
    Ok(captured)
}

/// Flood-fill; returns the captured previous pixels.
fn flood_fill(
    doc: &mut SpriteDocument,
    frame: usize,
    layer: usize,
    x: u32,
    y: u32,
    color: RgbaPixel,
    tolerance: u8,
    selection: Option<&PixelSelection>,
) -> Result<Vec<(u32, u32, RgbaPixel)>, SpriteError> {
    let (w, h) = (doc.width, doc.height);
    if x >= w || y >= h {
        return Err(SpriteError::PixelOutOfRange {
            x: x as i32,
            y: y as i32,
            width: w,
            height: h,
        });
    }
    if let Some(sel) = selection {
        if !sel.contains(x, y) {
            return Err(SpriteError::OutsideSelection { x, y });
        }
    }
    let layer_ref = doc.layer_mut(frame, layer)?;
    check_buffer(layer_ref.pixels.len(), w, h, "layer")?;
    let seed_i = (y * w + x) as usize;
    let seed_color = layer_ref.pixels[seed_i];
    if seed_color == color {
        return Ok(Vec::new());
    }
    let qualifies =
        |p: RgbaPixel| -> bool { (0..4).all(|c| p[c].abs_diff(seed_color[c]) <= tolerance) };
    let mut visited = vec![false; (w * h) as usize];
    let mut stack = vec![seed_i];
    let mut captured = Vec::new();
    while let Some(i) = stack.pop() {
        if visited[i] {
            continue;
        }
        visited[i] = true;
        let px = (i as u32) % w;
        let py = (i as u32) / w;
        if let Some(sel) = selection {
            if !sel.contains(px, py) {
                continue;
            }
        }
        let old = layer_ref.pixels[i];
        if !qualifies(old) {
            continue;
        }
        captured.push((px, py, old));
        layer_ref.pixels[i] = color;
        if px > 0 {
            stack.push(i - 1);
        }
        if px + 1 < w {
            stack.push(i + 1);
        }
        if py > 0 {
            stack.push(i - w as usize);
        }
        if py + 1 < h {
            stack.push(i + w as usize);
        }
    }
    Ok(captured)
}

fn validate_frame_data(doc: &SpriteDocument, frame: &SpriteFrame) -> Result<(), SpriteError> {
    if frame.duration_ms == 0 {
        return Err(SpriteError::InvalidDuration(0));
    }
    if frame.layers.is_empty() {
        return Err(SpriteError::InvalidDocument(
            "frame must define at least one layer".to_string(),
        ));
    }
    for layer in &frame.layers {
        layer.validate(doc.width, doc.height)?;
    }
    Ok(())
}

/// Apply `op` to `doc`, returning its exact inverse. Validation
/// runs before mutation per op; a `Batch` rolls back its applied
/// prefix on failure (atomic). `selection`, when present, restricts
/// Paint/Erase/Fill (restore primitives ignore it).
pub fn apply_op(
    doc: &mut SpriteDocument,
    op: &SpriteOp,
    selection: Option<&PixelSelection>,
) -> Result<SpriteOp, SpriteError> {
    match op {
        SpriteOp::Paint {
            frame,
            layer,
            x,
            y,
            color,
            brush,
        } => {
            let captured = paint_dab(doc, *frame, *layer, *x, *y, *color, brush, selection)?;
            Ok(SpriteOp::SetPixels {
                frame: *frame,
                layer: *layer,
                pixels: captured,
            })
        }
        SpriteOp::Erase {
            frame,
            layer,
            x,
            y,
            brush,
        } => {
            let captured = paint_dab(doc, *frame, *layer, *x, *y, [0, 0, 0, 0], brush, selection)?;
            Ok(SpriteOp::SetPixels {
                frame: *frame,
                layer: *layer,
                pixels: captured,
            })
        }
        SpriteOp::Fill {
            frame,
            layer,
            x,
            y,
            color,
            tolerance,
        } => {
            let captured = flood_fill(doc, *frame, *layer, *x, *y, *color, *tolerance, selection)?;
            Ok(SpriteOp::SetPixels {
                frame: *frame,
                layer: *layer,
                pixels: captured,
            })
        }
        SpriteOp::SetPixels {
            frame,
            layer,
            pixels,
        } => {
            let (w, h) = (doc.width, doc.height);
            for (x, y, _) in pixels {
                if *x >= w || *y >= h {
                    return Err(SpriteError::PixelOutOfRange {
                        x: *x as i32,
                        y: *y as i32,
                        width: w,
                        height: h,
                    });
                }
            }
            let layer_ref = doc.layer_mut(*frame, *layer)?;
            check_buffer(layer_ref.pixels.len(), w, h, "layer")?;
            let mut captured = Vec::with_capacity(pixels.len());
            for &(x, y, color) in pixels {
                let i = (y * w + x) as usize;
                captured.push((x, y, layer_ref.pixels[i]));
                layer_ref.pixels[i] = color;
            }
            Ok(SpriteOp::SetPixels {
                frame: *frame,
                layer: *layer,
                pixels: captured,
            })
        }
        SpriteOp::AddLayer { frame, index, name } => {
            let (w, h) = (doc.width, doc.height);
            let f = frame_mut(doc, *frame)?;
            let at = index.unwrap_or(f.layers.len());
            if at > f.layers.len() {
                let len = f.layers.len();
                return Err(SpriteError::LayerOutOfRange {
                    frame: *frame,
                    layer: at,
                    len,
                });
            }
            f.layers.insert(at, SpriteLayer::new(name.clone(), w, h));
            Ok(SpriteOp::RemoveLayer {
                frame: *frame,
                layer: at,
            })
        }
        SpriteOp::InsertLayer {
            frame,
            index,
            layer,
        } => {
            layer.validate(doc.width, doc.height)?;
            let f = frame_mut(doc, *frame)?;
            if *index > f.layers.len() {
                let len = f.layers.len();
                return Err(SpriteError::LayerOutOfRange {
                    frame: *frame,
                    layer: *index,
                    len,
                });
            }
            f.layers.insert(*index, layer.clone());
            Ok(SpriteOp::RemoveLayer {
                frame: *frame,
                layer: *index,
            })
        }
        SpriteOp::RemoveLayer { frame, layer } => {
            let f = frame_mut(doc, *frame)?;
            if *layer >= f.layers.len() {
                let len = f.layers.len();
                return Err(SpriteError::LayerOutOfRange {
                    frame: *frame,
                    layer: *layer,
                    len,
                });
            }
            if f.layers.len() == 1 {
                return Err(SpriteError::InvalidDocument(format!(
                    "frame {frame} must keep at least one layer"
                )));
            }
            let captured = f.layers.remove(*layer);
            Ok(SpriteOp::InsertLayer {
                frame: *frame,
                index: *layer,
                layer: captured,
            })
        }
        SpriteOp::DuplicateLayer { frame, layer } => {
            let f = frame_mut(doc, *frame)?;
            let src = f.layers.get(*layer).ok_or(SpriteError::LayerOutOfRange {
                frame: *frame,
                layer: *layer,
                len: f.layers.len(),
            })?;
            let mut copy = src.clone();
            copy.name = format!("{} copy", copy.name);
            f.layers.insert(*layer + 1, copy);
            Ok(SpriteOp::RemoveLayer {
                frame: *frame,
                layer: *layer + 1,
            })
        }
        SpriteOp::RenameLayer { frame, layer, name } => {
            let l = doc.layer_mut(*frame, *layer)?;
            let old = std::mem::replace(&mut l.name, name.clone());
            Ok(SpriteOp::RenameLayer {
                frame: *frame,
                layer: *layer,
                name: old,
            })
        }
        SpriteOp::SetLayerVisible {
            frame,
            layer,
            visible,
        } => {
            let l = doc.layer_mut(*frame, *layer)?;
            let old = std::mem::replace(&mut l.visible, *visible);
            Ok(SpriteOp::SetLayerVisible {
                frame: *frame,
                layer: *layer,
                visible: old,
            })
        }
        SpriteOp::SetLayerOpacity {
            frame,
            layer,
            opacity,
        } => {
            let l = doc.layer_mut(*frame, *layer)?;
            let old = std::mem::replace(&mut l.opacity, *opacity);
            Ok(SpriteOp::SetLayerOpacity {
                frame: *frame,
                layer: *layer,
                opacity: old,
            })
        }
        SpriteOp::SetLayerMask { frame, layer, mask } => {
            if let Some(m) = mask {
                check_buffer(m.len(), doc.width, doc.height, "layer mask")?;
            }
            let l = doc.layer_mut(*frame, *layer)?;
            let old = std::mem::replace(&mut l.mask, mask.clone());
            Ok(SpriteOp::SetLayerMask {
                frame: *frame,
                layer: *layer,
                mask: old,
            })
        }
        SpriteOp::MoveLayer { frame, from, to } => {
            let f = frame_mut(doc, *frame)?;
            let len = f.layers.len();
            if *from >= len {
                return Err(SpriteError::LayerOutOfRange {
                    frame: *frame,
                    layer: *from,
                    len,
                });
            }
            if *to >= len {
                return Err(SpriteError::LayerOutOfRange {
                    frame: *frame,
                    layer: *to,
                    len,
                });
            }
            let item = f.layers.remove(*from);
            f.layers.insert(*to, item);
            Ok(SpriteOp::MoveLayer {
                frame: *frame,
                from: *to,
                to: *from,
            })
        }
        SpriteOp::AddFrame { index, duration_ms } => {
            if *duration_ms == 0 {
                return Err(SpriteError::InvalidDuration(0));
            }
            let (w, h) = (doc.width, doc.height);
            let at = index.unwrap_or(doc.frames.len());
            if at > doc.frames.len() {
                return Err(SpriteError::FrameOutOfRange {
                    index: at,
                    len: doc.frames.len(),
                });
            }
            doc.frames.insert(at, SpriteFrame::new(*duration_ms, w, h));
            adjust_tags_insert(&mut doc.tags, at);
            Ok(SpriteOp::RemoveFrame { frame: at })
        }
        SpriteOp::DuplicateFrame { frame } => {
            let copy = doc.frame(*frame)?.clone();
            doc.frames.insert(*frame + 1, copy);
            Ok(SpriteOp::RemoveFrameExact { frame: *frame + 1 })
        }
        SpriteOp::RemoveFrame { frame } => {
            if doc.frames.len() == 1 {
                doc.frame(*frame)?;
                return Err(SpriteError::InvalidDocument(
                    "document must keep at least one frame".to_string(),
                ));
            }
            doc.frame(*frame)?;
            let captured_tags = doc.tags.clone();
            let captured = doc.frames.remove(*frame);
            adjust_tags_remove(&mut doc.tags, *frame);
            Ok(SpriteOp::RestoreFrame {
                index: *frame,
                frame: captured,
                tags: captured_tags,
            })
        }
        SpriteOp::RestoreFrame { index, frame, tags } => {
            validate_frame_data(doc, frame)?;
            if *index > doc.frames.len() {
                return Err(SpriteError::FrameOutOfRange {
                    index: *index,
                    len: doc.frames.len(),
                });
            }
            for tag in tags {
                if tag.from > tag.to || tag.to >= doc.frames.len() + 1 {
                    return Err(SpriteError::InvalidTagRange {
                        name: tag.name.clone(),
                        from: tag.from,
                        to: tag.to,
                        len: doc.frames.len() + 1,
                    });
                }
            }
            let current_tags = std::mem::replace(&mut doc.tags, tags.clone());
            doc.frames.insert(*index, frame.clone());
            Ok(SpriteOp::RemoveFrameWithTags {
                frame: *index,
                tags: current_tags,
            })
        }
        SpriteOp::RemoveFrameWithTags { frame, tags } => {
            if doc.frames.len() == 1 {
                doc.frame(*frame)?;
                return Err(SpriteError::InvalidDocument(
                    "document must keep at least one frame".to_string(),
                ));
            }
            doc.frame(*frame)?;
            // Tags installed after removal must fit the post-removal
            // list (len-1 frames): `to` must stay ≤ len-2.
            for tag in tags {
                if tag.from > tag.to || tag.to + 1 >= doc.frames.len() {
                    return Err(SpriteError::InvalidTagRange {
                        name: tag.name.clone(),
                        from: tag.from,
                        to: tag.to,
                        len: doc.frames.len() - 1,
                    });
                }
            }
            let current_tags = std::mem::replace(&mut doc.tags, tags.clone());
            let captured = doc.frames.remove(*frame);
            Ok(SpriteOp::RestoreFrame {
                index: *frame,
                frame: captured,
                tags: current_tags,
            })
        }
        SpriteOp::RemoveFrameExact { frame } => {
            if doc.frames.len() == 1 {
                doc.frame(*frame)?;
                return Err(SpriteError::InvalidDocument(
                    "document must keep at least one frame".to_string(),
                ));
            }
            let captured = doc.frames.remove(*frame);
            Ok(SpriteOp::RestoreFrame {
                index: *frame,
                frame: captured,
                tags: doc.tags.clone(),
            })
        }
        SpriteOp::SetFrameDuration { frame, duration_ms } => {
            if *duration_ms == 0 {
                return Err(SpriteError::InvalidDuration(0));
            }
            let f = frame_mut(doc, *frame)?;
            let old = std::mem::replace(&mut f.duration_ms, *duration_ms);
            Ok(SpriteOp::SetFrameDuration {
                frame: *frame,
                duration_ms: old,
            })
        }
        SpriteOp::FlipFrameH { frame } => {
            let len = doc.frame(*frame)?.layers.len();
            for layer in 0..len {
                flip_layer_in_place(doc, *frame, layer, true)?;
            }
            Ok(op.clone())
        }
        SpriteOp::FlipFrameV { frame } => {
            let len = doc.frame(*frame)?.layers.len();
            for layer in 0..len {
                flip_layer_in_place(doc, *frame, layer, false)?;
            }
            Ok(op.clone())
        }
        SpriteOp::FlipLayerH { frame, layer } => {
            flip_layer_in_place(doc, *frame, *layer, true)?;
            Ok(op.clone())
        }
        SpriteOp::FlipLayerV { frame, layer } => {
            flip_layer_in_place(doc, *frame, *layer, false)?;
            Ok(op.clone())
        }
        SpriteOp::FlipCanvasH => {
            let nframes = doc.frames.len();
            for fi in 0..nframes {
                let len = doc.frames[fi].layers.len();
                for layer in 0..len {
                    flip_layer_in_place(doc, fi, layer, true)?;
                }
            }
            let cw = doc.width;
            for slice in &mut doc.slices {
                transform_slice_flip_h(slice, cw);
            }
            Ok(op.clone())
        }
        SpriteOp::FlipCanvasV => {
            let (nframes, ch) = (doc.frames.len(), doc.height);
            for fi in 0..nframes {
                let len = doc.frames[fi].layers.len();
                for layer in 0..len {
                    flip_layer_in_place(doc, fi, layer, false)?;
                }
            }
            for slice in &mut doc.slices {
                transform_slice_flip_v(slice, ch);
            }
            Ok(op.clone())
        }
        SpriteOp::RotateFrame { frame, turn } => {
            let len = doc.frame(*frame)?.layers.len();
            for layer in 0..len {
                rotate_layer_in_place(doc, *frame, layer, *turn)?;
            }
            Ok(SpriteOp::RotateFrame {
                frame: *frame,
                turn: turn.inverse(),
            })
        }
        SpriteOp::RotateLayer { frame, layer, turn } => {
            rotate_layer_in_place(doc, *frame, *layer, *turn)?;
            Ok(SpriteOp::RotateLayer {
                frame: *frame,
                layer: *layer,
                turn: turn.inverse(),
            })
        }
        SpriteOp::RotateCanvas { turn } => {
            let (old_w, old_h) = (doc.width, doc.height);
            // Validate every buffer before mutating anything.
            let expected = (old_w as usize) * (old_h as usize);
            for frame in &doc.frames {
                for layer in &frame.layers {
                    check_buffer(layer.pixels.len(), old_w, old_h, "layer")?;
                    if let Some(mask) = &layer.mask {
                        check_buffer(mask.len(), old_w, old_h, "layer mask")?;
                    }
                }
            }
            let _ = expected;
            for frame in &mut doc.frames {
                for layer in &mut frame.layers {
                    let (pixels, _, _) = rotate_buffer(&layer.pixels, old_w, old_h, *turn);
                    layer.pixels = pixels;
                    if let Some(mask) = &layer.mask.clone() {
                        let (rotated, _, _) = rotate_buffer(mask, old_w, old_h, *turn);
                        layer.mask = Some(rotated);
                    }
                }
            }
            match turn {
                QuarterTurn::Cw90 | QuarterTurn::Ccw90 => {
                    doc.width = old_h;
                    doc.height = old_w;
                }
                _ => {}
            }
            for slice in &mut doc.slices {
                transform_slice_rotate(slice, *turn, old_w, old_h);
            }
            Ok(SpriteOp::RotateCanvas {
                turn: turn.inverse(),
            })
        }
        SpriteOp::SetPalette { palette } => {
            let old = std::mem::replace(&mut doc.palette, palette.clone());
            Ok(SpriteOp::SetPalette { palette: old })
        }
        SpriteOp::AddPaletteColor { color } => {
            doc.palette.push(*color);
            let mut old = doc.palette.clone();
            old.pop();
            Ok(SpriteOp::SetPalette { palette: old })
        }
        SpriteOp::Batch { label, ops } => {
            let mut inverses: Vec<SpriteOp> = Vec::with_capacity(ops.len());
            for child in ops {
                match apply_op(doc, child, selection) {
                    Ok(inverse) => inverses.push(inverse),
                    Err(e) => {
                        // Atomic rollback of the applied prefix.
                        for inv in inverses.iter().rev() {
                            let _ = apply_op(doc, inv, None);
                        }
                        return Err(e);
                    }
                }
            }
            inverses.reverse();
            Ok(SpriteOp::Batch {
                label: label.clone(),
                ops: inverses,
            })
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Session: cursor history + selection + symmetry + revision
// ─────────────────────────────────────────────────────────────────────────

/// One history entry: the op as applied (post symmetry expansion),
/// its exact inverse, and the selection snapshot it ran under
/// (redo replays under the same selection so it stays exact;
/// restore primitives ignore it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpriteHistoryEntry {
    /// Forward op.
    pub forward: SpriteOp,
    /// Inverse op.
    pub inverse: SpriteOp,
    /// Selection active when the op was applied (`None` = whole canvas).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<PixelSelection>,
}

/// Editing session over a [`SpriteDocument`]: owns the document, a
/// cursor undo/redo history, the active selection and symmetry,
/// and a monotonic revision counter for optimistic concurrency
/// (C01 `expected_revision` pattern). Not persisted — the GUI
/// persists the document via [`SpriteStudioState`] and rides the
/// document log; the session history powers SDK/CLI batch flows.
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteSession {
    /// The document being edited.
    pub doc: SpriteDocument,
    /// Active selection (paint/fill restricted); `None` = all canvas.
    pub selection: Option<PixelSelection>,
    /// Mirror symmetry for paint/erase dabs.
    pub symmetry: Symmetry,
    /// Monotonic mutation counter (apply/undo/redo each bump it).
    pub revision: u64,
    history: Vec<SpriteHistoryEntry>,
    cursor: i64,
}

fn op_is_canvas_transform(op: &SpriteOp) -> bool {
    match op {
        SpriteOp::FlipCanvasH | SpriteOp::FlipCanvasV | SpriteOp::RotateCanvas { .. } => true,
        SpriteOp::Batch { ops, .. } => ops.iter().any(op_is_canvas_transform),
        _ => false,
    }
}

impl Default for SpriteSession {
    fn default() -> Self {
        Self::new(SpriteDocument::new(16, 16, DEFAULT_SPRITE_FPS))
    }
}

impl SpriteSession {
    /// New session over `doc` with empty history (revision 0).
    pub fn new(doc: SpriteDocument) -> Self {
        Self {
            doc,
            selection: None,
            symmetry: Symmetry::default(),
            revision: 0,
            history: Vec::new(),
            cursor: -1,
        }
    }

    /// Current revision (optimistic-concurrency token).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether undo is available.
    pub fn can_undo(&self) -> bool {
        self.cursor >= 0
    }

    /// Whether redo is available.
    pub fn can_redo(&self) -> bool {
        self.cursor < self.history.len() as i64 - 1
    }

    /// History entries (forward/inverse pairs) for inspection.
    pub fn history(&self) -> &[SpriteHistoryEntry] {
        &self.history
    }

    /// Expand a paint/erase op under the active symmetry into the
    /// single history op (the op itself, or a `Batch` of mirrored
    /// dabs). Non-paint ops pass through unchanged.
    fn expand_symmetry(&self, op: &SpriteOp) -> SpriteOp {
        if self.symmetry.is_off() {
            return op.clone();
        }
        let mirrored = |x: i32, y: i32, make: &dyn Fn(i32, i32) -> SpriteOp| {
            self.symmetry
                .centers(self.doc.width, self.doc.height, x, y)
                .into_iter()
                .map(|(cx, cy)| make(cx, cy))
                .collect::<Vec<_>>()
        };
        match op {
            SpriteOp::Paint {
                frame,
                layer,
                x,
                y,
                color,
                brush,
            } => {
                let ops = mirrored(*x, *y, &|cx, cy| SpriteOp::Paint {
                    frame: *frame,
                    layer: *layer,
                    x: cx,
                    y: cy,
                    color: *color,
                    brush: *brush,
                });
                if ops.len() == 1 {
                    ops.into_iter().next().unwrap()
                } else {
                    SpriteOp::Batch {
                        label: "symmetry paint".to_string(),
                        ops,
                    }
                }
            }
            SpriteOp::Erase {
                frame,
                layer,
                x,
                y,
                brush,
            } => {
                let ops = mirrored(*x, *y, &|cx, cy| SpriteOp::Erase {
                    frame: *frame,
                    layer: *layer,
                    x: cx,
                    y: cy,
                    brush: *brush,
                });
                if ops.len() == 1 {
                    ops.into_iter().next().unwrap()
                } else {
                    SpriteOp::Batch {
                        label: "symmetry erase".to_string(),
                        ops,
                    }
                }
            }
            other => other.clone(),
        }
    }

    /// Apply an op (with symmetry expansion + selection restriction),
    /// recording it for undo. A failed op changes nothing (including
    /// the redo branch) and does not bump the revision.
    pub fn apply(&mut self, op: SpriteOp) -> Result<(), SpriteError> {
        let forward = self.expand_symmetry(&op);
        let inverse = apply_op(&mut self.doc, &forward, self.selection.as_ref())?;
        if op_is_canvas_transform(&forward) {
            self.selection = None;
        }
        if self.cursor < self.history.len() as i64 - 1 {
            self.history.truncate((self.cursor + 1) as usize);
        }
        self.history.push(SpriteHistoryEntry {
            forward,
            inverse,
            selection: self.selection.clone(),
        });
        self.cursor = self.history.len() as i64 - 1;
        self.revision += 1;
        Ok(())
    }

    /// Expand stroke dabs (paint/erase only) under the active
    /// symmetry into one flat op list, primary dab first per cell.
    fn expand_stroke_dabs(&self, dabs: &[SpriteOp]) -> Result<Vec<SpriteOp>, SpriteError> {
        let mut expanded = Vec::new();
        for dab in dabs {
            match dab {
                SpriteOp::Paint { .. } | SpriteOp::Erase { .. } => {}
                other => {
                    return Err(SpriteError::InvalidBrush(format!(
                        "stroke dab must be paint or erase, got {other:?}"
                    )));
                }
            }
            match self.expand_symmetry(dab) {
                SpriteOp::Batch { ops, .. } => expanded.extend(ops),
                single => expanded.push(single),
            }
        }
        Ok(expanded)
    }

    /// Confirm a pointer stroke as ONE history entry (TASK-820):
    /// every dab (one per visited cell, symmetry expanded here)
    /// lands inside a single atomic `Batch`, so one undo reverts
    /// the whole stroke and one redo replays it. An empty stroke
    /// is a no-op (no history entry, no revision bump).
    pub fn apply_stroke(&mut self, dabs: Vec<SpriteOp>) -> Result<(), SpriteError> {
        if dabs.is_empty() {
            return Ok(());
        }
        let expanded = self.expand_stroke_dabs(&dabs)?;
        if expanded.len() == 1 {
            return self.apply(expanded.into_iter().next().unwrap());
        }
        self.apply(SpriteOp::Batch {
            label: "stroke".to_string(),
            ops: expanded,
        })
    }

    /// Preview a stroke without confirming it (TASK-820): applies
    /// the dabs to a clone under the active selection/symmetry and
    /// returns the flattened `frame`. The session — document,
    /// history, revision and selection — is untouched, so
    /// discarding the preview is exactly cancelling the stroke:
    /// no pixels, no history entry, no revision change.
    pub fn preview_stroke(
        &self,
        dabs: &[SpriteOp],
        frame: usize,
    ) -> Result<Vec<RgbaPixel>, SpriteError> {
        let expanded = self.expand_stroke_dabs(dabs)?;
        let mut clone = self.doc.clone();
        for op in &expanded {
            apply_op(&mut clone, op, self.selection.as_ref())?;
        }
        clone.flatten_frame(frame)
    }

    /// Apply an op only when `expected` matches the current revision
    /// (C01 optimistic concurrency); otherwise reject untouched.
    pub fn apply_with_expected(&mut self, op: SpriteOp, expected: u64) -> Result<(), SpriteError> {
        if expected != self.revision {
            return Err(SpriteError::RevisionConflict {
                expected,
                actual: self.revision,
            });
        }
        self.apply(op)
    }

    /// Undo the last op exactly (applies its inverse).
    pub fn undo(&mut self) -> Result<(), SpriteError> {
        if !self.can_undo() {
            return Err(SpriteError::NothingToUndo);
        }
        let entry = self.history[self.cursor as usize].clone();
        apply_op(&mut self.doc, &entry.inverse, entry.selection.as_ref())?;
        if op_is_canvas_transform(&entry.inverse) {
            self.selection = None;
        }
        self.cursor -= 1;
        self.revision += 1;
        Ok(())
    }

    /// Redo the last undone op exactly (re-applies its forward,
    /// recomputing nothing — the stored forward op is replayed).
    pub fn redo(&mut self) -> Result<(), SpriteError> {
        if !self.can_redo() {
            return Err(SpriteError::NothingToRedo);
        }
        self.cursor += 1;
        let entry = self.history[self.cursor as usize].clone();
        // Replay the stored forward verbatim under its original
        // selection snapshot (no symmetry re-expansion: the entry
        // already holds the expanded op).
        apply_op(&mut self.doc, &entry.forward, entry.selection.as_ref())?;
        if op_is_canvas_transform(&entry.forward) {
            self.selection = None;
        }
        self.revision += 1;
        Ok(())
    }

    /// Replace the selection with a clipped rect (not history).
    pub fn set_selection_rect(&mut self, x: i32, y: i32, w: u32, h: u32) {
        self.selection = Some(PixelSelection::from_rect(
            self.doc.width,
            self.doc.height,
            x,
            y,
            w,
            h,
        ));
    }

    /// Combine a rect into the selection (`Replace` starts fresh).
    pub fn combine_selection(
        &mut self,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        mode: SelectionCombine,
    ) -> Result<(), SpriteError> {
        let current = self
            .selection
            .take()
            .unwrap_or_else(|| PixelSelection::empty(self.doc.width, self.doc.height));
        let mut next = current;
        next.combine_rect(x, y, w, h, mode)?;
        self.selection = Some(next);
        Ok(())
    }

    /// Clear the selection (back to the whole canvas).
    pub fn clear_selection(&mut self) {
        self.selection = None;
    }

    /// Select the whole canvas.
    pub fn select_all(&mut self) {
        self.selection = Some(PixelSelection::from_rect(
            self.doc.width,
            self.doc.height,
            0,
            0,
            self.doc.width,
            self.doc.height,
        ));
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Sheet export / sheet+sidecar import (pure pixel geometry)
// ─────────────────────────────────────────────────────────────────────────

/// A flattened sprite sheet: frames in a strict row-major grid
/// (`cols = ceil(sqrt(n_frames))`, `rows = ceil(n/cols)`), each cell
/// exactly canvas-sized. This is the PNG payload; layers/tags/etc.
/// ride in the sidecar JSON (see `SpriteDocument::to_sidecar_json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpriteSheet {
    /// Sheet width in px (`cols * frame_width`).
    pub width: u32,
    /// Sheet height in px (`rows * frame_height`).
    pub height: u32,
    /// Grid columns.
    pub cols: u32,
    /// Grid rows.
    pub rows: u32,
    /// Row-major RGBA8 sheet pixels.
    pub pixels: Vec<RgbaPixel>,
}

impl SpriteDocument {
    /// Declared sheet grid for `frame_count` frames:
    /// `cols = ceil(sqrt(n))`, `rows = ceil(n/cols)`.
    pub fn sheet_grid(frame_count: usize) -> (u32, u32) {
        if frame_count == 0 {
            return (1, 1);
        }
        let n = frame_count as u32;
        let mut cols = (n as f64).sqrt().ceil() as u32;
        if cols == 0 {
            cols = 1;
        }
        let rows = n.div_ceil(cols);
        (cols, rows)
    }

    /// Export the flattened sheet (validates the document first).
    pub fn export_sheet(&self) -> Result<SpriteSheet, SpriteError> {
        self.validate()?;
        let (cols, rows) = Self::sheet_grid(self.frames.len());
        let (w, h) = (self.width, self.height);
        let sheet_w = cols * w;
        let sheet_h = rows * h;
        let mut pixels = vec![[0, 0, 0, 0]; (sheet_w * sheet_h) as usize];
        for (fi, flat) in self.flatten_all()?.iter().enumerate() {
            let ox = (fi as u32 % cols) * w;
            let oy = (fi as u32 / cols) * h;
            for y in 0..h {
                for x in 0..w {
                    pixels[((oy + y) * sheet_w + (ox + x)) as usize] = flat[(y * w + x) as usize];
                }
            }
        }
        Ok(SpriteSheet {
            width: sheet_w,
            height: sheet_h,
            cols,
            rows,
            pixels,
        })
    }

    /// Import a sheet WITHOUT sidecar via the C15 splitter geometry:
    /// one single-layer frame per cell, declared defaults (layer
    /// `"Sheet"`, `fps` as given, per-frame duration from fps, empty
    /// palette/tags/slices). Sheet dimensions must divide evenly by
    /// `cols`/`rows` (uniform cells) — uneven remainders are an
    /// explicit error, never ragged frames.
    pub fn import_sheet(
        sheet_width: u32,
        sheet_height: u32,
        pixels: &[RgbaPixel],
        cols: u32,
        rows: u32,
        fps: u32,
    ) -> Result<Self, SpriteError> {
        if cols == 0 || rows == 0 {
            return Err(SpriteError::InvalidSheet(format!(
                "grid must be at least 1x1, got {cols}x{rows}"
            )));
        }
        if sheet_width == 0 || sheet_height == 0 {
            return Err(SpriteError::InvalidSheet(format!(
                "sheet size must be positive, got {sheet_width}x{sheet_height}"
            )));
        }
        if pixels.len() != (sheet_width as usize) * (sheet_height as usize) {
            return Err(SpriteError::InvalidSheet(format!(
                "sheet has {} pixels, expected {} for {sheet_width}x{sheet_height}",
                pixels.len(),
                (sheet_width as usize) * (sheet_height as usize)
            )));
        }
        if sheet_width % cols != 0 || sheet_height % rows != 0 {
            return Err(SpriteError::InvalidSheet(format!(
                "sheet {sheet_width}x{sheet_height} does not divide evenly into {cols}x{rows} cells"
            )));
        }
        let spec = SplitSpec::Grid { cols, rows };
        let cells = split_sources("sprite", sheet_width, sheet_height, &spec)
            .map_err(|e| SpriteError::InvalidSheet(e.to_string()))?;
        let cell_w = sheet_width / cols;
        let cell_h = sheet_height / rows;
        let fps = if fps == 0 { DEFAULT_SPRITE_FPS } else { fps };
        let duration_ms = default_frame_duration_ms(fps);
        let mut frames = Vec::with_capacity(cells.len());
        for cell in &cells {
            let mut layer = SpriteLayer::new("Sheet", cell_w, cell_h);
            for y in 0..cell.rect.h {
                for x in 0..cell.rect.w {
                    let si = ((cell.rect.y + y) * sheet_width + (cell.rect.x + x)) as usize;
                    layer.pixels[(y * cell_w + x) as usize] = pixels[si];
                }
            }
            frames.push(SpriteFrame {
                duration_ms,
                layers: vec![layer],
            });
        }
        let doc = Self {
            format_version: SPRITE_FORMAT_VERSION,
            width: cell_w,
            height: cell_h,
            fps,
            palette: Vec::new(),
            frames,
            tags: Vec::new(),
            slices: Vec::new(),
            // Sheet-only import: flattened derivative (TASK-820).
            derived_only: true,
        };
        doc.validate()?;
        Ok(doc)
    }

    /// Import a sheet previously produced by [`Self::export_sheet`]
    /// (grid re-derived from the sheet/canvas ratio). Convenience
    /// over [`Self::import_sheet`] with the exported grid.
    pub fn import_exported_sheet(sheet: &SpriteSheet, fps: u32) -> Result<Self, SpriteError> {
        if sheet.pixels.len() != (sheet.width as usize) * (sheet.height as usize) {
            return Err(SpriteError::InvalidSheet(format!(
                "sheet has {} pixels, expected {}",
                sheet.pixels.len(),
                (sheet.width as usize) * (sheet.height as usize)
            )));
        }
        Self::import_sheet(
            sheet.width,
            sheet.height,
            &sheet.pixels,
            sheet.cols,
            sheet.rows,
            fps,
        )
    }

    /// Serialize the sidecar: the whole document verbatim (layers,
    /// palette, tags, slices, durations). Pairing this with the
    /// exported sheet PNG is the lossless roundtrip.
    pub fn to_sidecar_json(&self) -> Result<String, SpriteError> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|e| SpriteError::InvalidSidecar(e.to_string()))
    }

    /// Parse + validate a sidecar produced by [`Self::to_sidecar_json`].
    /// A version mismatch is `UnsupportedVersion`, malformed JSON or
    /// invariant violations surface as typed errors — never a guess.
    pub fn from_sidecar_json(json: &str) -> Result<Self, SpriteError> {
        let doc: SpriteDocument =
            serde_json::from_str(json).map_err(|e| SpriteError::InvalidSidecar(e.to_string()))?;
        doc.validate()?;
        Ok(doc)
    }

    /// Build a sprite from an existing `AnimationClip` (C08) plus
    /// its per-frame crops: `(crop_width, crop_height, pixels)` per
    /// clip frame, in clip order. Every crop must match its
    /// `AtlasRect` size and all crops must share one canvas size
    /// (a sprite canvas is uniform). Per-frame durations copy the
    /// clip's `frame_duration_ms`; `fps` is derived rounded
    /// (`1000/duration`, min 1) and playback parity with
    /// `clip.frame_index_at` is exact when durations are uniform
    /// (asserted in tests over sampled times). One `"Layer 1"` per
    /// frame; the clip's loop flag is the caller's playback choice.
    pub fn from_animation_clip(
        clip: &AnimationClip,
        crops: Vec<(u32, u32, Vec<RgbaPixel>)>,
    ) -> Result<Self, SpriteError> {
        if clip.frames.is_empty() {
            return Err(SpriteError::InvalidSheet(
                "animation clip defines no frames".to_string(),
            ));
        }
        if crops.len() != clip.frames.len() {
            return Err(SpriteError::InvalidSheet(format!(
                "clip has {} frames but {} crops were given",
                clip.frames.len(),
                crops.len()
            )));
        }
        let (mut cw, mut ch) = (0u32, 0u32);
        let mut frames = Vec::with_capacity(crops.len());
        for (i, ((w, h, pixels), rect)) in crops.iter().zip(&clip.frames).enumerate() {
            if *w != rect.w || *h != rect.h {
                return Err(SpriteError::InvalidSheet(format!(
                    "crop {i} is {w}x{h}, expected clip rect {}x{}",
                    rect.w, rect.h
                )));
            }
            if pixels.len() != (*w as usize) * (*h as usize) {
                return Err(SpriteError::InvalidSheet(format!(
                    "crop {i} has {} pixels, expected {}",
                    pixels.len(),
                    (*w as usize) * (*h as usize)
                )));
            }
            if i == 0 {
                cw = *w;
                ch = *h;
            } else if *w != cw || *h != ch {
                return Err(SpriteError::InvalidSheet(format!(
                    "crop {i} is {w}x{h}, expected uniform canvas {cw}x{ch}"
                )));
            }
            let mut layer = SpriteLayer::new("Layer 1", *w, *h);
            layer.pixels = pixels.clone();
            frames.push(SpriteFrame {
                duration_ms: clip.frame_duration_ms,
                layers: vec![layer],
            });
        }
        let fps = if clip.frame_duration_ms == 0 {
            DEFAULT_SPRITE_FPS
        } else {
            ((1000.0 / clip.frame_duration_ms as f64).round() as u32).max(1)
        };
        let doc = Self {
            format_version: SPRITE_FORMAT_VERSION,
            width: cw,
            height: ch,
            fps,
            palette: Vec::new(),
            frames,
            tags: Vec::new(),
            slices: Vec::new(),
            derived_only: false,
        };
        doc.validate()?;
        Ok(doc)
    }
}

/// Alpha bounding-box trim of one RGBA buffer: returns
/// `(x, y, w, h, trimmed_pixels)` for the smallest rect holding
/// every pixel with alpha > 0, or `None` when fully transparent.
/// The sprite-side counterpart of the atlas CLI trim (C14): used
/// when importing sheet cells whose content should hug its bounds.
pub fn trim_rgba(
    pixels: &[RgbaPixel],
    width: u32,
    height: u32,
) -> Result<Option<(u32, u32, u32, u32, Vec<RgbaPixel>)>, SpriteError> {
    check_buffer(pixels.len(), width, height, "trim input")?;
    let (mut min_x, mut min_y) = (width, height);
    let (mut max_x, mut max_y) = (0u32, 0u32);
    let mut found = false;
    for y in 0..height {
        for x in 0..width {
            if pixels[(y * width + x) as usize][3] > 0 {
                found = true;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    if !found {
        return Ok(None);
    }
    let (tw, th) = (max_x - min_x + 1, max_y - min_y + 1);
    let mut out = Vec::with_capacity((tw * th) as usize);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            out.push(pixels[(y * width + x) as usize]);
        }
    }
    Ok(Some((min_x, min_y, tw, th, out)))
}

// ─────────────────────────────────────────────────────────────────────────
// Persisted studio state (GUI document surface, C12/C14 pattern)
// ─────────────────────────────────────────────────────────────────────────

/// Persisted Sprite Studio state: the authored sprite document.
/// Stored under [`SPRITE_STUDIO_KEY`], mutated only through
/// `Command::SetSpriteStudioState`, so GUI undo/redo ride the
/// document operation log exactly like the rig/atlas studios.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpriteStudioState {
    /// Serialized format version ([`SPRITE_FORMAT_VERSION`]).
    #[serde(default = "default_sprite_version")]
    pub format_version: u32,
    /// The sprite document being authored.
    pub document: SpriteDocument,
}

impl SpriteStudioState {
    /// Wrap a document as studio state (format version stamped).
    pub fn new(document: SpriteDocument) -> Self {
        Self {
            format_version: SPRITE_FORMAT_VERSION,
            document,
        }
    }

    /// Validate the wrapped document and the state version.
    pub fn validate(&self) -> Result<(), SpriteError> {
        if self.format_version != SPRITE_FORMAT_VERSION {
            return Err(SpriteError::UnsupportedVersion(self.format_version));
        }
        self.document.validate()
    }
}

impl crate::document::SceneDocument {
    /// The persisted sprite studio state, when this document has one
    /// (absent key or malformed stored value both yield `None`,
    /// mirroring `atlas_studio()`; the raw value stays preserved in
    /// `extension_data` either way).
    pub fn sprite_studio(&self) -> Option<SpriteStudioState> {
        match self.extension_data.get(SPRITE_STUDIO_KEY) {
            Some(value) => serde_json::from_value(value.clone()).ok(),
            None => None,
        }
    }

    /// Store (or with `None`, remove) the sprite studio state. An
    /// invalid state is still stored verbatim — validation is the
    /// command/bridge gate, mirroring `set_atlas_studio`.
    pub fn set_sprite_studio(&mut self, state: Option<SpriteStudioState>) {
        match state {
            None => {
                self.extension_data.remove(SPRITE_STUDIO_KEY);
            }
            Some(state) => {
                if let Ok(value) = serde_json::to_value(&state) {
                    self.extension_data
                        .insert(SPRITE_STUDIO_KEY.to_string(), value);
                }
            }
        }
    }
}
