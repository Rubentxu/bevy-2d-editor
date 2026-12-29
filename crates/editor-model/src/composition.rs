//! Composition and coordinate contract (TASK-207, composable-studio C01).
//!
//! This module is the foundational contract every Studio surface
//! (GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode) converts coordinates through. It
//! defines the six coordinate spaces, their units and axis conventions, the
//! lossless conversions between them (trim, atlas packing rotation and
//! pivot included), typed references into each space, and the transactional
//! command surface that mutates placements without ever re-minting identity.
//!
//! It deliberately reuses existing model types instead of duplicating them:
//! [`StableId`](crate::ids::StableId) is the only identity, [`AtlasRect`]
//! (from `animation_clip`) is the atlas rectangle, [`Anchor`] is the named
//! pivot vocabulary, [`Vec2`] is the plain pair, and animation time reuses
//! [`AnimationClip`] frame durations plus the existing
//! [`Timestamp`](crate::time::Timestamp) wall clock. The command/log shape
//! mirrors `operation_log` / `asset_operation_log` (forward + mechanical
//! inverse, cursor-based undo/redo).
//!
//! ## Spaces
//!
//! | Space | Origin | Axes | Unit |
//! |-------|--------|------|------|
//! | Image | top-left of the source image | +x right, +y **down** | pixels |
//! | Frame | top-left of the trimmed content | +x right, +y **down** | pixels |
//! | Atlas | top-left of the atlas sheet | +x right, +y **down** | pixels |
//! | Local | the sprite pivot | +x right, +y **up** | pixels |
//! | Rig | the attachment origin | +x right, +y **up** | rig units (pixels at scale 1) |
//! | World | the scene world origin | +x right, +y **up** | world units |
//!
//! Image/Frame/Atlas follow the image convention (y down, as in
//! [`AtlasRect`] frames and tileset grids). Local/Rig/World follow the
//! Bevy world convention (y up), matching `editor.Transform2D` translation.
//! Every conversion across that divide flips Y exactly once; placements are
//! validated so a conversion either round-trips or is rejected — never
//! clamped silently.
//!
//! ## Pipeline
//!
//! `Image --trim--> Frame --pack(rotation)--> Atlas` and
//! `Frame --pivot--> Local --placement--> World`, with
//! `Local --attachment--> Rig` as a typed side space. Rig is contract-only
//! in this slice: the type and conversions exist and are tested, but no
//! consumer reads attachments yet (the rig Studio task will). No fake
//! consumer is wired.
//!
//! ## Time
//!
//! Two distinct clocks, never mixed: wall-clock editor time is
//! [`Timestamp`](crate::time::Timestamp) (ms since epoch, the `Clock` trait
//! in `time`); animation time is [`ElapsedMs`] since clip start, resolved
//! to a frame through [`AnimationClip::frame_index_at`]. Frame durations are
//! authored in milliseconds (`frame_duration_ms`).
//!
//! ## Surface parity
//!
//! This contract intentionally exposes **no new ops** on SDK/DSL/CLI/MCP/
//! WebMCP/Code Mode or GUI in this slice: it is a pure-core foundation with
//! no Studio consumer yet, so those surfaces are NOT_RUN (not silently
//! passed) until the first Studio task wires placements through the
//! existing command/operation-log channels. All types are
//! serde-serializable, so adapters can carry them verbatim once wired.
//!
//! ## Identity, undo and revision conflicts
//!
//! Placements and attachments are keyed by [`StableId`] in a
//! [`CompositionRegistry`]. Commands never mint ids: undo applies the
//! mechanical inverse captured at apply time (restore previous placement
//! under the *same* key, or remove it), so identity survives undo/redo.
//! Commands may carry `expected_revision`; when it differs from the
//! registry revision the apply is rejected with
//! [`CompositionError::RevisionConflict`] and the registry — keys, values
//! and revision — is left untouched. A conflict therefore cannot orphan or
//! renumber an identity.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::marker::PhantomData;
use thiserror::Error;

use crate::animation_clip::{AnimationClip, AtlasRect};
use crate::document::{Anchor, Vec2};
use crate::ids::StableId;

// ─────────────────────────────────────────────────────────────────────────
// Spaces, units and points
// ─────────────────────────────────────────────────────────────────────────

/// Length unit a space is expressed in. Image/Frame/Atlas are authored in
/// source pixels; Local is pivot-relative pixels; Rig uses its own units
/// (pixels at attachment scale 1 by convention); World uses scene world
/// units (unity between pixels and world units is the `Placement` scale,
/// never implicit).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LengthUnit {
    /// Source-image pixels.
    Pixel,
    /// Scene world units.
    WorldUnit,
    /// Rig attachment units (declared contract; no consumer yet).
    RigUnit,
}

/// Discriminator for the six coordinate spaces of the contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceKind {
    /// Source image pixels, origin top-left, +y down.
    Image,
    /// Trimmed frame pixels, origin at the trim corner, +y down.
    Frame,
    /// Atlas sheet pixels, origin top-left, +y down.
    Atlas,
    /// Pivot-relative pixels, origin at the pivot, +y up.
    Local,
    /// Rig attachment units, origin at the attachment, +y up.
    /// Contract-only until the rig Studio consumes it.
    Rig,
    /// Scene world units, origin at the world origin, +y up.
    World,
}

impl std::fmt::Display for SpaceKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            SpaceKind::Image => "image",
            SpaceKind::Frame => "frame",
            SpaceKind::Atlas => "atlas",
            SpaceKind::Local => "local",
            SpaceKind::Rig => "rig",
            SpaceKind::World => "world",
        })
    }
}

impl SpaceKind {
    /// Length unit lengths in this space are expressed in.
    pub fn unit(self) -> LengthUnit {
        match self {
            SpaceKind::Image | SpaceKind::Frame | SpaceKind::Atlas | SpaceKind::Local => {
                LengthUnit::Pixel
            }
            SpaceKind::Rig => LengthUnit::RigUnit,
            SpaceKind::World => LengthUnit::WorldUnit,
        }
    }

    /// True when +y points up (Local/Rig/World, the Bevy convention);
    /// false for the image-derived spaces (Image/Frame/Atlas, +y down).
    pub fn y_up(self) -> bool {
        matches!(self, SpaceKind::Local | SpaceKind::Rig | SpaceKind::World)
    }
}

/// Point in Image space: source-image pixels, origin top-left, +y down.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ImagePoint {
    /// X in pixels from the left edge.
    pub x: f32,
    /// Y in pixels from the top edge.
    pub y: f32,
}

impl ImagePoint {
    /// Construct from x/y pixels.
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Point in Frame space: trimmed-content pixels, origin at the trim
/// top-left corner, +y down.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FramePoint {
    /// X in pixels from the trim left edge.
    pub x: f32,
    /// Y in pixels from the trim top edge.
    pub y: f32,
}

impl FramePoint {
    /// Construct from x/y pixels.
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Point in Atlas space: atlas-sheet pixels, origin top-left, +y down.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AtlasPoint {
    /// X in pixels from the atlas left edge.
    pub x: f32,
    /// Y in pixels from the atlas top edge.
    pub y: f32,
}

impl AtlasPoint {
    /// Construct from x/y pixels.
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Point in Local space: pivot-relative pixels, origin at the pivot, +y up.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LocalPoint {
    /// X in pixels right of the pivot.
    pub x: f32,
    /// Y in pixels above the pivot.
    pub y: f32,
}

impl LocalPoint {
    /// Construct from x/y pixels.
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Point in Rig space: attachment units, origin at the attachment, +y up.
/// Contract-only until the rig Studio consumes attachments.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RigPoint {
    /// X in rig units right of the attachment origin.
    pub x: f32,
    /// Y in rig units above the attachment origin.
    pub y: f32,
}

impl RigPoint {
    /// Construct from x/y rig units.
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Point in World space: world units, origin at the world origin, +y up.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WorldPoint {
    /// X in world units.
    pub x: f32,
    /// Y in world units.
    pub y: f32,
}

impl WorldPoint {
    /// Construct from x/y world units.
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Width/height pair in pixels (or the space's length unit).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Size {
    /// Width.
    pub w: f32,
    /// Height.
    pub h: f32,
}

impl Size {
    /// Construct from width/height.
    pub fn new(w: f32, h: f32) -> Self {
        Self { w, h }
    }

    /// True when both dimensions are finite and strictly positive.
    pub fn is_valid(&self) -> bool {
        self.w.is_finite() && self.h.is_finite() && self.w > 0.0 && self.h > 0.0
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Pivot and packing rotation
// ─────────────────────────────────────────────────────────────────────────

/// Normalized pivot in the *untrimmed* frame: (0, 0) is the source image
/// top-left, (1, 1) the bottom-right, +y down (image convention). The nine
/// named [`Anchor`] positions map onto it exactly; free pivots allow any
/// point in [0, 1]². This is the contract's single pivot representation —
/// Bevy's center-relative `Anchor(Vec2)` offset is derived from it via
/// [`Pivot::to_bevy_anchor_offset`], never stored separately.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Pivot {
    /// Horizontal fraction across the untrimmed frame, 0..=1.
    pub x: f32,
    /// Vertical fraction down the untrimmed frame, 0..=1.
    pub y: f32,
}

impl Pivot {
    /// Construct from normalized fractions. Out-of-range pivots are
    /// rejected by [`FramePlacement::validate`], not clamped here.
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// The pivot named by an [`Anchor`] position.
    pub fn from_anchor(anchor: Anchor) -> Self {
        match anchor {
            Anchor::Center => Self { x: 0.5, y: 0.5 },
            Anchor::TopLeft => Self { x: 0.0, y: 0.0 },
            Anchor::TopRight => Self { x: 1.0, y: 0.0 },
            Anchor::BottomLeft => Self { x: 0.0, y: 1.0 },
            Anchor::BottomRight => Self { x: 1.0, y: 1.0 },
            Anchor::TopCenter => Self { x: 0.5, y: 0.0 },
            Anchor::BottomCenter => Self { x: 0.5, y: 1.0 },
            Anchor::CenterLeft => Self { x: 0.0, y: 0.5 },
            Anchor::CenterRight => Self { x: 1.0, y: 0.5 },
        }
    }

    /// Bevy `Anchor(Vec2)` normalized offset: center-relative, +y up,
    /// in [-0.5, 0.5]. Inverse of the mapping `editor-bevy`
    /// (`anchor_str_to_normalized_offset`) applies to named anchors.
    pub fn to_bevy_anchor_offset(&self) -> (f32, f32) {
        (self.x - 0.5, 0.5 - self.y)
    }

    /// True when both fractions are finite and inside [0, 1].
    pub fn is_valid(&self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && (0.0..=1.0).contains(&self.x)
            && (0.0..=1.0).contains(&self.y)
    }
}

impl Anchor {
    /// The normalized contract [`Pivot`] naming this anchor position.
    pub fn to_pivot(&self) -> Pivot {
        Pivot::from_anchor(*self)
    }
}

/// Quarter-turn rotation applied when a frame is packed into an atlas.
/// Packing rotations are exact multiples of 90° (lossless); arbitrary
/// angles belong to entity placement ([`Placement`]), not to packing.
/// "Clockwise" is visual clockwise in image space (+y down).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuarterTurn {
    /// No rotation.
    None,
    /// 90° clockwise (visual, y-down space).
    Cw90,
    /// 180°.
    Cw180,
    /// 90° counter-clockwise (visual, y-down space).
    Ccw90,
}

impl QuarterTurn {
    /// Dimensions of a `w`×`h` rect after this rotation.
    pub fn rotated_size(&self, size: Size) -> Size {
        match self {
            QuarterTurn::None | QuarterTurn::Cw180 => size,
            QuarterTurn::Cw90 | QuarterTurn::Ccw90 => Size::new(size.h, size.w),
        }
    }

    /// The inverse turn (applying it undoes this rotation).
    pub fn inverse(&self) -> QuarterTurn {
        match self {
            QuarterTurn::None => QuarterTurn::None,
            QuarterTurn::Cw90 => QuarterTurn::Ccw90,
            QuarterTurn::Cw180 => QuarterTurn::Cw180,
            QuarterTurn::Ccw90 => QuarterTurn::Cw90,
        }
    }

    /// Rotate a point inside a `w`×`h` rect (y-down) by this turn.
    /// The result lives in [`QuarterTurn::rotated_size`] space.
    pub fn rotate(&self, p: (f32, f32), size: Size) -> (f32, f32) {
        let (x, y) = p;
        match self {
            QuarterTurn::None => (x, y),
            QuarterTurn::Cw90 => (size.h - y, x),
            QuarterTurn::Cw180 => (size.w - x, size.h - y),
            QuarterTurn::Ccw90 => (y, size.w - x),
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Errors
// ─────────────────────────────────────────────────────────────────────────

/// Errors returned by the composition contract: conversion bounds,
/// placement validation, revision conflicts and registry lookups.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum CompositionError {
    /// A point fell outside the rect its space requires. Conversions fail
    /// loudly instead of clamping so authoring bugs stay visible.
    #[error("point out of bounds in {space}: ({x}, {y}) outside {bounds}")]
    OutOfBounds {
        /// Space the rejection happened in.
        space: SpaceKind,
        /// Offending x coordinate.
        x: f32,
        /// Offending y coordinate.
        y: f32,
        /// Human-readable bound that was violated.
        bounds: String,
    },
    /// A [`FramePlacement`] failed validation (trim outside the source,
    /// atlas rect not matching the rotated trim, bad pivot, ...).
    #[error("invalid frame placement: {0}")]
    InvalidPlacement(String),
    /// Optimistic-concurrency rejection: the command expected a different
    /// registry revision. Nothing was mutated.
    #[error("revision conflict: expected {expected}, actual {actual}")]
    RevisionConflict {
        /// Revision the command was issued against.
        expected: u64,
        /// Revision the registry is actually at.
        actual: u64,
    },
    /// A placement/attachment key is not present in the registry.
    #[error("composition entry not found: {0}")]
    NotFound(StableId),
    /// A placement scale component is zero (or non-finite), so the affine
    /// has no inverse.
    #[error("non-invertible placement: {0}")]
    NonInvertible(String),
    /// Malformed command shape (e.g. revision expectation nested in a batch).
    #[error("invalid composition argument: {0}")]
    InvalidArgument(String),
}

fn out_of_bounds(space: SpaceKind, x: f32, y: f32, bounds: &str) -> CompositionError {
    CompositionError::OutOfBounds {
        space,
        x,
        y,
        bounds: bounds.to_string(),
    }
}

fn in_rect(x: f32, y: f32, w: f32, h: f32) -> bool {
    x.is_finite() && y.is_finite() && x >= 0.0 && y >= 0.0 && x <= w && y <= h
}

// ─────────────────────────────────────────────────────────────────────────
// FramePlacement: Image <-> Frame <-> Atlas <-> Local
// ─────────────────────────────────────────────────────────────────────────

/// How one trimmed frame sits in its source image and in an atlas sheet.
/// This is the unit importers (Aseprite/TexturePacker-style) produce and
/// the unit every Studio converts through.
///
/// `trim_size` is the *unrotated* trimmed size; `atlas_rect` stores the
/// post-rotation rectangle actually occupied in the sheet, so
/// [`FramePlacement::validate`] can cross-check the two.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FramePlacement {
    /// Untrimmed source image size in pixels.
    pub source_size: Size,
    /// Top-left corner of the trimmed content inside the source image.
    pub trim_offset: Vec2,
    /// Trimmed content size in pixels, before packing rotation.
    pub trim_size: Size,
    /// Rectangle occupied in the atlas sheet (post-rotation dims).
    pub atlas_rect: AtlasRect,
    /// Rotation applied when packing into the atlas.
    pub rotation: QuarterTurn,
    /// Pivot in normalized untrimmed-frame coordinates (see [`Pivot`]).
    pub pivot: Pivot,
}

impl FramePlacement {
    /// Validate internal consistency. A placement that fails here must
    /// never reach the registry: every conversion assumes these hold.
    pub fn validate(&self) -> Result<(), CompositionError> {
        let bad = |m: &str| CompositionError::InvalidPlacement(m.to_string());
        if !self.source_size.is_valid() {
            return Err(bad("source_size must be finite and positive"));
        }
        if !self.trim_size.is_valid() {
            return Err(bad("trim_size must be finite and positive"));
        }
        if !self.trim_offset.x.is_finite()
            || !self.trim_offset.y.is_finite()
            || self.trim_offset.x < 0.0
            || self.trim_offset.y < 0.0
        {
            return Err(bad("trim_offset must be finite and non-negative"));
        }
        if self.trim_offset.x + self.trim_size.w > self.source_size.w
            || self.trim_offset.y + self.trim_size.h > self.source_size.h
        {
            return Err(bad("trim rect exceeds source_size"));
        }
        if !self.pivot.is_valid() {
            return Err(bad("pivot must be finite and within [0, 1]"));
        }
        // Atlas rects are whole pixels: the rotated trim must be too,
        // and must match the stored rect exactly.
        let rotated = self.rotation.rotated_size(self.trim_size);
        let whole = |v: f32| v.fract().abs() < 1e-4;
        if !whole(rotated.w) || !whole(rotated.h) {
            return Err(bad(
                "rotated trim size must be whole pixels for an atlas rect",
            ));
        }
        if self.atlas_rect.w as f32 != rotated.w.round()
            || self.atlas_rect.h as f32 != rotated.h.round()
        {
            return Err(bad("atlas_rect size does not match rotated trim_size"));
        }
        Ok(())
    }

    /// Pivot position in untrimmed frame pixels (y down).
    pub fn pivot_px(&self) -> (f32, f32) {
        (
            self.pivot.x * self.source_size.w,
            self.pivot.y * self.source_size.h,
        )
    }

    /// Image -> Frame: subtract the trim offset. Rejects points outside
    /// the trimmed rect.
    pub fn image_to_frame(&self, p: ImagePoint) -> Result<FramePoint, CompositionError> {
        let f = FramePoint::new(p.x - self.trim_offset.x, p.y - self.trim_offset.y);
        if !in_rect(f.x, f.y, self.trim_size.w, self.trim_size.h) {
            return Err(out_of_bounds(SpaceKind::Frame, f.x, f.y, "trimmed rect"));
        }
        Ok(f)
    }

    /// Frame -> Image: add the trim offset back.
    pub fn frame_to_image(&self, p: FramePoint) -> Result<ImagePoint, CompositionError> {
        if !in_rect(p.x, p.y, self.trim_size.w, self.trim_size.h) {
            return Err(out_of_bounds(SpaceKind::Frame, p.x, p.y, "trimmed rect"));
        }
        Ok(ImagePoint::new(
            p.x + self.trim_offset.x,
            p.y + self.trim_offset.y,
        ))
    }

    /// Frame -> Atlas: rotate by the packing turn, then translate by the
    /// atlas rect origin.
    pub fn frame_to_atlas(&self, p: FramePoint) -> Result<AtlasPoint, CompositionError> {
        if !in_rect(p.x, p.y, self.trim_size.w, self.trim_size.h) {
            return Err(out_of_bounds(SpaceKind::Frame, p.x, p.y, "trimmed rect"));
        }
        let (rx, ry) = self.rotation.rotate((p.x, p.y), self.trim_size);
        Ok(AtlasPoint::new(
            rx + self.atlas_rect.x as f32,
            ry + self.atlas_rect.y as f32,
        ))
    }

    /// Atlas -> Frame: undo the translation, then the packing turn.
    pub fn atlas_to_frame(&self, p: AtlasPoint) -> Result<FramePoint, CompositionError> {
        let lx = p.x - self.atlas_rect.x as f32;
        let ly = p.y - self.atlas_rect.y as f32;
        if !in_rect(lx, ly, self.atlas_rect.w as f32, self.atlas_rect.h as f32) {
            return Err(out_of_bounds(SpaceKind::Atlas, p.x, p.y, "atlas rect"));
        }
        let rotated = self.rotation.rotated_size(self.trim_size);
        let (fx, fy) = self.rotation.inverse().rotate((lx, ly), rotated);
        Ok(FramePoint::new(fx, fy))
    }

    /// Image -> Atlas (composes trim + packing).
    pub fn image_to_atlas(&self, p: ImagePoint) -> Result<AtlasPoint, CompositionError> {
        self.frame_to_atlas(self.image_to_frame(p)?)
    }

    /// Atlas -> Image (composes unpacking + untrim).
    pub fn atlas_to_image(&self, p: AtlasPoint) -> Result<ImagePoint, CompositionError> {
        self.frame_to_image(self.atlas_to_frame(p)?)
    }

    /// Frame -> Local: re-express relative to the pivot, flipping Y into
    /// the y-up convention. Handles trim offset and off-center pivots.
    pub fn frame_to_local(&self, p: FramePoint) -> Result<LocalPoint, CompositionError> {
        if !in_rect(p.x, p.y, self.trim_size.w, self.trim_size.h) {
            return Err(out_of_bounds(SpaceKind::Frame, p.x, p.y, "trimmed rect"));
        }
        let (px, py) = self.pivot_px();
        let ux = p.x + self.trim_offset.x;
        let uy = p.y + self.trim_offset.y;
        Ok(LocalPoint::new(ux - px, py - uy))
    }

    /// Local -> Frame (exact inverse of [`FramePlacement::frame_to_local`]).
    /// Rejects results outside the trimmed rect.
    pub fn local_to_frame(&self, p: LocalPoint) -> Result<FramePoint, CompositionError> {
        let (px, py) = self.pivot_px();
        let f = FramePoint::new(p.x + px - self.trim_offset.x, py - p.y - self.trim_offset.y);
        if !in_rect(f.x, f.y, self.trim_size.w, self.trim_size.h) {
            return Err(out_of_bounds(SpaceKind::Frame, f.x, f.y, "trimmed rect"));
        }
        Ok(f)
    }

    /// Image -> Local (composes trim + pivot).
    pub fn image_to_local(&self, p: ImagePoint) -> Result<LocalPoint, CompositionError> {
        self.frame_to_local(self.image_to_frame(p)?)
    }

    /// Local -> Image (composes un-pivot + untrim).
    pub fn local_to_image(&self, p: LocalPoint) -> Result<ImagePoint, CompositionError> {
        self.frame_to_image(self.local_to_frame(p)?)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Placement: Local <-> World, and RigAttachment: Local <-> Rig
// ─────────────────────────────────────────────────────────────────────────

fn affine_forward(p: (f32, f32), t: Vec2, rot_rad: f32, s: Vec2) -> (f32, f32) {
    let (sin, cos) = crate::det_math::sin_cos(rot_rad);
    let sx = p.0 * s.x;
    let sy = p.1 * s.y;
    (t.x + cos * sx - sin * sy, t.y + sin * sx + cos * sy)
}

fn affine_inverse(
    p: (f32, f32),
    t: Vec2,
    rot_rad: f32,
    s: Vec2,
) -> Result<(f32, f32), CompositionError> {
    if s.x == 0.0 || s.y == 0.0 || !s.x.is_finite() || !s.y.is_finite() {
        return Err(CompositionError::NonInvertible(format!(
            "scale ({}, {}) must be finite and non-zero",
            s.x, s.y
        )));
    }
    let (sin, cos) = crate::det_math::sin_cos(rot_rad);
    let dx = p.0 - t.x;
    let dy = p.1 - t.y;
    // Inverse rotation by -rot, then inverse scale.
    Ok(((cos * dx + sin * dy) / s.x, (-sin * dx + cos * dy) / s.y))
}

fn value_xy(v: Option<&serde_json::Value>) -> Option<(f32, f32)> {
    let v = v?;
    if let Some(obj) = v.as_object() {
        let x = obj.get("x")?.as_f64()? as f32;
        let y = obj.get("y")?.as_f64()? as f32;
        Some((x, y))
    } else if let Some(arr) = v.as_array() {
        if arr.len() >= 2 {
            Some((arr[0].as_f64()? as f32, arr[1].as_f64()? as f32))
        } else {
            None
        }
    } else {
        None
    }
}

/// Entity placement mapping Local (pivot-relative pixels, y up) to World
/// (world units, y up): `world = translation + R(rotation) * (scale * local)`.
///
/// This mirrors the `editor.Transform2D` component shape exactly —
/// `translation` Vec2, `rotation` in **radians** around z, `scale` Vec2 —
/// so existing documents feed it via [`Placement::from_transform_values`]
/// with no adapter. Arbitrary angles are supported here (unlike atlas
/// packing); the inverse is algebraic, exact up to float rounding.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    /// World-space position of the pivot.
    pub translation: Vec2,
    /// Rotation around z in radians, counter-clockwise in y-up space.
    pub rotation_rad: f32,
    /// Per-axis scale from local pixels to world units (may mirror).
    pub scale: Vec2,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            translation: Vec2::new(0.0, 0.0),
            rotation_rad: 0.0,
            scale: Vec2::new(1.0, 1.0),
        }
    }
}

impl Placement {
    /// Identity placement (pivot at the world origin, unit scale).
    pub fn identity() -> Self {
        Self::default()
    }

    /// Parse from `editor.Transform2D` component `values` JSON:
    /// `translation` as `{x, y}` or `[x, y, ..]`, `rotation` as a radians
    /// number, `scale` like translation. Absent/invalid fields fall back
    /// to identity components (the same silent-default policy
    /// `editor-bevy::dynamic_scene::map_transform` applies).
    pub fn from_transform_values(values: &serde_json::Value) -> Self {
        let translation = value_xy(values.get("translation"))
            .map(|(x, y)| Vec2::new(x, y))
            .unwrap_or(Vec2::new(0.0, 0.0));
        let scale = value_xy(values.get("scale"))
            .map(|(x, y)| Vec2::new(x, y))
            .unwrap_or(Vec2::new(1.0, 1.0));
        let rotation_rad = values
            .get("rotation")
            .and_then(|v| v.as_f64())
            .map(|r| r as f32)
            .unwrap_or(0.0);
        Self {
            translation,
            rotation_rad,
            scale,
        }
    }

    /// Local -> World.
    pub fn to_world(&self, p: LocalPoint) -> WorldPoint {
        let (x, y) = affine_forward((p.x, p.y), self.translation, self.rotation_rad, self.scale);
        WorldPoint::new(x, y)
    }

    /// World -> Local. Fails only when the scale is non-invertible.
    pub fn from_world(&self, p: WorldPoint) -> Result<LocalPoint, CompositionError> {
        let (x, y) = affine_inverse((p.x, p.y), self.translation, self.rotation_rad, self.scale)?;
        Ok(LocalPoint::new(x, y))
    }
}

/// Attachment mapping Local (pivot-relative pixels, y up) into Rig space
/// (rig units, y up). Same affine shape as [`Placement`] but a distinct
/// type on purpose: a rig attachment must never be silently usable as a
/// world placement or vice versa.
///
/// Contract-only in this slice — no consumer reads attachments yet. The
/// rig Studio task owns the first consumer; this type exists so that task
/// inherits tested conversions instead of inventing its own.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RigAttachment {
    /// Rig-space position of the local origin.
    pub offset: Vec2,
    /// Rotation around z in radians, counter-clockwise in y-up space.
    pub rotation_rad: f32,
    /// Per-axis scale from local pixels to rig units (may mirror).
    pub scale: Vec2,
}

impl Default for RigAttachment {
    fn default() -> Self {
        Self {
            offset: Vec2::new(0.0, 0.0),
            rotation_rad: 0.0,
            scale: Vec2::new(1.0, 1.0),
        }
    }
}

impl RigAttachment {
    /// Local -> Rig.
    pub fn to_rig(&self, p: LocalPoint) -> RigPoint {
        let (x, y) = affine_forward((p.x, p.y), self.offset, self.rotation_rad, self.scale);
        RigPoint::new(x, y)
    }

    /// Rig -> Local. Fails only when the scale is non-invertible.
    pub fn from_rig(&self, p: RigPoint) -> Result<LocalPoint, CompositionError> {
        let (x, y) = affine_inverse((p.x, p.y), self.offset, self.rotation_rad, self.scale)?;
        Ok(LocalPoint::new(x, y))
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Typed references and animation time
// ─────────────────────────────────────────────────────────────────────────

/// Compile-time marker tying a point type to its [`SpaceKind`]. A
/// `TypedRef<ImageSpace>` cannot be built from an `AtlasPoint`: the space
/// is in the type, not in a runtime tag that can drift.
pub trait SpaceMarker {
    /// Point type living in this space.
    type Point;
    /// The space discriminator.
    const KIND: SpaceKind;
}

/// Marker for [`SpaceKind::Image`].
pub struct ImageSpace;
/// Marker for [`SpaceKind::Frame`].
pub struct FrameSpace;
/// Marker for [`SpaceKind::Atlas`].
pub struct AtlasSpace;
/// Marker for [`SpaceKind::Local`].
pub struct LocalSpace;
/// Marker for [`SpaceKind::Rig`].
pub struct RigSpace;
/// Marker for [`SpaceKind::World`].
pub struct WorldSpace;

impl SpaceMarker for ImageSpace {
    type Point = ImagePoint;
    const KIND: SpaceKind = SpaceKind::Image;
}
impl SpaceMarker for FrameSpace {
    type Point = FramePoint;
    const KIND: SpaceKind = SpaceKind::Frame;
}
impl SpaceMarker for AtlasSpace {
    type Point = AtlasPoint;
    const KIND: SpaceKind = SpaceKind::Atlas;
}
impl SpaceMarker for LocalSpace {
    type Point = LocalPoint;
    const KIND: SpaceKind = SpaceKind::Local;
}
impl SpaceMarker for RigSpace {
    type Point = RigPoint;
    const KIND: SpaceKind = SpaceKind::Rig;
}
impl SpaceMarker for WorldSpace {
    type Point = WorldPoint;
    const KIND: SpaceKind = SpaceKind::World;
}

/// A stable identity plus a point whose space is fixed at compile time.
/// This is the only way contract points cross between documents, ops and
/// surfaces (SDK/CLI/MCP payloads serialize it verbatim).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TypedRef<S: SpaceMarker> {
    /// Identity the point belongs to. Never re-minted by conversions,
    /// undo or conflict handling.
    pub id: StableId,
    /// The point, in space `S`.
    pub point: S::Point,
    /// Space marker (zero-sized; the typing lives in `S`).
    #[serde(skip)]
    pub _space: PhantomData<S>,
}

impl<S: SpaceMarker> TypedRef<S> {
    /// Construct a typed reference.
    pub fn new(id: StableId, point: S::Point) -> Self {
        Self {
            id,
            point,
            _space: PhantomData,
        }
    }

    /// The space this reference is typed in.
    pub fn space(&self) -> SpaceKind {
        S::KIND
    }
}

/// Dynamic (wire) form of a contract point: the space travels with the
/// value. Use [`TypedRef`] inside Rust; use this at JSON boundaries where
/// the space is data. [`SpacePoint::space`] always agrees with the variant.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "space", rename_all = "snake_case")]
pub enum SpacePoint {
    /// Point in Image space.
    Image(ImagePoint),
    /// Point in Frame space.
    Frame(FramePoint),
    /// Point in Atlas space.
    Atlas(AtlasPoint),
    /// Point in Local space.
    Local(LocalPoint),
    /// Point in Rig space.
    Rig(RigPoint),
    /// Point in World space.
    World(WorldPoint),
}

impl SpacePoint {
    /// The space the wrapped point lives in.
    pub fn space(&self) -> SpaceKind {
        match self {
            SpacePoint::Image(_) => SpaceKind::Image,
            SpacePoint::Frame(_) => SpaceKind::Frame,
            SpacePoint::Atlas(_) => SpaceKind::Atlas,
            SpacePoint::Local(_) => SpaceKind::Local,
            SpacePoint::Rig(_) => SpaceKind::Rig,
            SpacePoint::World(_) => SpaceKind::World,
        }
    }
}

/// Animation time: milliseconds elapsed since clip start. Distinct from
/// wall-clock [`Timestamp`](crate::time::Timestamp) (ms since epoch);
/// mixing the two is a category error the types now prevent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ElapsedMs(pub u64);

impl ElapsedMs {
    /// Milliseconds since clip start.
    pub fn new(ms: u64) -> Self {
        Self(ms)
    }

    /// Frame index visible at this elapsed time in `clip`, delegating to
    /// [`AnimationClip::frame_index_at`] (looping wrap / non-looping clamp).
    pub fn frame_index_at(&self, clip: &AnimationClip) -> Option<usize> {
        clip.frame_index_at(self.0)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Registry, commands and operation log
// ─────────────────────────────────────────────────────────────────────────

/// Keyed store of frame placements and rig attachments. Keys are
/// [`StableId`]s owned by callers (entity/asset identities); the registry
/// never mints, renames or renumbers them. `revision` moves exactly once
/// per successfully applied top-level command and is the token optimistic
/// concurrency checks ([`CompositionCommand`] `expected_revision`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CompositionRegistry {
    placements: BTreeMap<StableId, FramePlacement>,
    attachments: BTreeMap<StableId, RigAttachment>,
    revision: u64,
}

impl CompositionRegistry {
    /// Create an empty registry at revision 0.
    pub fn new() -> Self {
        Self::default()
    }

    /// Current revision (0 for a fresh registry, +1 per applied top-level
    /// command; failed applies and conflicts never move it).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Placement registered under `id`, if any.
    pub fn placement(&self, id: &StableId) -> Option<FramePlacement> {
        self.placements.get(id).copied()
    }

    /// Rig attachment registered under `id`, if any.
    pub fn attachment(&self, id: &StableId) -> Option<RigAttachment> {
        self.attachments.get(id).copied()
    }

    /// All placement identities currently registered, in key order.
    pub fn placement_ids(&self) -> Vec<StableId> {
        self.placements.keys().cloned().collect()
    }

    /// Number of registered placements.
    pub fn placement_count(&self) -> usize {
        self.placements.len()
    }

    fn check_revision(&self, expected: Option<u64>) -> Result<(), CompositionError> {
        match expected {
            Some(e) if e != self.revision => Err(CompositionError::RevisionConflict {
                expected: e,
                actual: self.revision,
            }),
            _ => Ok(()),
        }
    }
}

/// Typed command surface for mutating a [`CompositionRegistry`].
/// `#[serde(tag = "type")]` PascalCase names, mirroring `Command` /
/// `AssetCommand` so wire payloads read the same on every surface.
///
/// Inverse table (mechanical, captured at apply time):
/// `SetFramePlacement` <-> previous `SetFramePlacement` or
/// `RemoveFramePlacement`; `RemoveFramePlacement` -> `SetFramePlacement`
/// with the captured value; same pattern for rig attachments;
/// `Batch` -> `Batch` of reversed inverses. Inverses carry
/// `expected_revision: None` (undo paths never conflict with themselves).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "PascalCase")]
pub enum CompositionCommand {
    /// Insert or replace the placement for `id`, validated before mutate.
    SetFramePlacement {
        /// Identity the placement is keyed by (never re-minted).
        id: StableId,
        /// New placement value.
        placement: FramePlacement,
        /// Optimistic gate: apply only if the registry is at this revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_revision: Option<u64>,
    },
    /// Remove the placement for `id`. Fails with
    /// [`CompositionError::NotFound`] when absent (undo of an insert uses
    /// this only while the entry provably exists).
    RemoveFramePlacement {
        /// Identity to remove.
        id: StableId,
        /// Optimistic gate, as on `SetFramePlacement`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_revision: Option<u64>,
    },
    /// Insert or replace the rig attachment for `id`.
    SetRigAttachment {
        /// Identity the attachment is keyed by.
        id: StableId,
        /// New attachment value.
        attachment: RigAttachment,
        /// Optimistic gate, as on `SetFramePlacement`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_revision: Option<u64>,
    },
    /// Remove the rig attachment for `id`.
    RemoveRigAttachment {
        /// Identity to remove.
        id: StableId,
        /// Optimistic gate, as on `SetFramePlacement`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_revision: Option<u64>,
    },
    /// Apply several commands as one revision step. Sub-commands must not
    /// carry `expected_revision` (the batch is the concurrency unit): a
    /// nested expectation is rejected with
    /// [`CompositionError::InvalidArgument`]. On any sub-failure the
    /// already-applied prefix is rolled back via captured inverses and the
    /// original revision is restored.
    Batch {
        /// Gesture label, mirroring `Command::Batch`.
        label: String,
        /// Sub-commands in apply order.
        commands: Vec<CompositionCommand>,
    },
}

fn without_expected_revision(cmd: &CompositionCommand) -> CompositionCommand {
    match cmd {
        CompositionCommand::SetFramePlacement { id, placement, .. } => {
            CompositionCommand::SetFramePlacement {
                id: id.clone(),
                placement: *placement,
                expected_revision: None,
            }
        }
        CompositionCommand::RemoveFramePlacement { id, .. } => {
            CompositionCommand::RemoveFramePlacement {
                id: id.clone(),
                expected_revision: None,
            }
        }
        CompositionCommand::SetRigAttachment { id, attachment, .. } => {
            CompositionCommand::SetRigAttachment {
                id: id.clone(),
                attachment: *attachment,
                expected_revision: None,
            }
        }
        CompositionCommand::RemoveRigAttachment { id, .. } => {
            CompositionCommand::RemoveRigAttachment {
                id: id.clone(),
                expected_revision: None,
            }
        }
        CompositionCommand::Batch { label, commands } => CompositionCommand::Batch {
            label: label.clone(),
            commands: commands.iter().map(without_expected_revision).collect(),
        },
    }
}

fn expected_revision_of(cmd: &CompositionCommand) -> Option<u64> {
    match cmd {
        CompositionCommand::SetFramePlacement {
            expected_revision, ..
        }
        | CompositionCommand::RemoveFramePlacement {
            expected_revision, ..
        }
        | CompositionCommand::SetRigAttachment {
            expected_revision, ..
        }
        | CompositionCommand::RemoveRigAttachment {
            expected_revision, ..
        } => *expected_revision,
        CompositionCommand::Batch { .. } => None,
    }
}

/// Apply one sub-command without revision bookkeeping; returns its inverse.
fn apply_inner(
    reg: &mut CompositionRegistry,
    cmd: &CompositionCommand,
) -> Result<CompositionCommand, CompositionError> {
    match cmd {
        CompositionCommand::SetFramePlacement { id, placement, .. } => {
            placement.validate()?;
            let inverse = match reg.placements.get(id) {
                Some(old) => CompositionCommand::SetFramePlacement {
                    id: id.clone(),
                    placement: *old,
                    expected_revision: None,
                },
                None => CompositionCommand::RemoveFramePlacement {
                    id: id.clone(),
                    expected_revision: None,
                },
            };
            reg.placements.insert(id.clone(), *placement);
            Ok(inverse)
        }
        CompositionCommand::RemoveFramePlacement { id, .. } => {
            let old = reg
                .placements
                .remove(id)
                .ok_or_else(|| CompositionError::NotFound(id.clone()))?;
            Ok(CompositionCommand::SetFramePlacement {
                id: id.clone(),
                placement: old,
                expected_revision: None,
            })
        }
        CompositionCommand::SetRigAttachment { id, attachment, .. } => {
            let inverse = match reg.attachments.get(id) {
                Some(old) => CompositionCommand::SetRigAttachment {
                    id: id.clone(),
                    attachment: *old,
                    expected_revision: None,
                },
                None => CompositionCommand::RemoveRigAttachment {
                    id: id.clone(),
                    expected_revision: None,
                },
            };
            reg.attachments.insert(id.clone(), *attachment);
            Ok(inverse)
        }
        CompositionCommand::RemoveRigAttachment { id, .. } => {
            let old = reg
                .attachments
                .remove(id)
                .ok_or_else(|| CompositionError::NotFound(id.clone()))?;
            Ok(CompositionCommand::SetRigAttachment {
                id: id.clone(),
                attachment: old,
                expected_revision: None,
            })
        }
        CompositionCommand::Batch { commands, .. } => {
            // Nested batches flatten into the parent's atomic step.
            let mut inverses = Vec::with_capacity(commands.len());
            for sub in commands {
                match apply_inner(reg, sub) {
                    Ok(inv) => inverses.push(inv),
                    Err(e) => {
                        for inv in inverses.iter().rev() {
                            let _ = apply_inner(reg, inv);
                        }
                        return Err(e);
                    }
                }
            }
            inverses.reverse();
            Ok(CompositionCommand::Batch {
                label: "inverse".to_string(),
                commands: inverses,
            })
        }
    }
}

/// Apply a top-level [`CompositionCommand`] to `reg`, returning the
/// mechanical inverse. Validation and the `expected_revision` gate run
/// before any mutation; a rejected apply (conflict, invalid placement,
/// missing key) leaves placements, attachments **and revision** untouched,
/// so every `StableId` keeps its exact prior meaning.
pub fn apply_composition_command(
    reg: &mut CompositionRegistry,
    cmd: &CompositionCommand,
) -> Result<CompositionCommand, CompositionError> {
    if let CompositionCommand::Batch { commands, .. } = cmd {
        for sub in commands {
            if expected_revision_of(sub).is_some() {
                return Err(CompositionError::InvalidArgument(
                    "batch sub-commands must not carry expected_revision".to_string(),
                ));
            }
        }
    }
    reg.check_revision(expected_revision_of(cmd))?;
    let saved_revision = reg.revision;
    match apply_inner(reg, cmd) {
        Ok(inverse) => {
            reg.revision += 1;
            Ok(inverse)
        }
        Err(e) => {
            // apply_inner already rolls back partial batches; a single
            // failed command mutates nothing. Restore revision defensively
            // so the invariant "failures never move revision" is structural.
            reg.revision = saved_revision;
            Err(e)
        }
    }
}

/// Callback trait mirroring `operation_log::ApplyCommandFn` /
/// `asset_operation_log::AssetApplyCommandFn`: the log applies commands
/// through the seam so production wiring and tests share one path.
pub trait CompositionApplyFn {
    /// Apply `cmd` to `reg`, returning the inverse command.
    fn apply(
        &self,
        reg: &mut CompositionRegistry,
        cmd: &CompositionCommand,
    ) -> Result<CompositionCommand, CompositionError>;
}

/// Production apply callback: delegates to [`apply_composition_command`].
#[derive(Debug, Default)]
pub struct CompositionProcessorApply;

impl CompositionApplyFn for CompositionProcessorApply {
    fn apply(
        &self,
        reg: &mut CompositionRegistry,
        cmd: &CompositionCommand,
    ) -> Result<CompositionCommand, CompositionError> {
        apply_composition_command(reg, cmd)
    }
}

/// One history entry: forward command plus its captured inverse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompositionLogEntry {
    /// Command that was applied.
    pub forward: CompositionCommand,
    /// Inverse that undoes it under the same identities.
    pub inverse: CompositionCommand,
}

/// Cursor-based undo/redo history for [`CompositionRegistry`], mirroring
/// `AssetOperationLog`: new commands after undo truncate the redo branch,
/// history is FIFO-capped. Undo/redo re-apply captured commands, so the
/// `StableId` keys in the registry are preserved across the whole cycle.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CompositionLog {
    entries: Vec<CompositionLogEntry>,
    cursor: isize,
    max_size: usize,
}

impl CompositionLog {
    /// Default history cap (matches the other operation logs).
    pub const DEFAULT_MAX_LOG_SIZE: usize = 1000;

    /// Create an empty log with the default cap.
    pub fn new() -> Self {
        Self::with_max_size(Self::DEFAULT_MAX_LOG_SIZE)
    }

    /// Create an empty log with a custom cap.
    pub fn with_max_size(max_size: usize) -> Self {
        Self {
            entries: Vec::new(),
            cursor: -1,
            max_size,
        }
    }

    /// Record a command that was just applied (truncates any redo branch).
    pub fn record(&mut self, forward: &CompositionCommand, inverse: CompositionCommand) {
        if self.cursor < self.entries.len() as isize - 1 {
            let keep = (self.cursor + 1) as usize;
            self.entries.truncate(keep);
        }
        self.entries.push(CompositionLogEntry {
            forward: forward.clone(),
            inverse,
        });
        while self.entries.len() > self.max_size {
            self.entries.remove(0);
            self.cursor -= 1;
        }
        self.cursor = self.entries.len() as isize - 1;
    }

    /// Apply the inverse at the cursor and step back. Identities in the
    /// registry are restored in place, never re-minted.
    pub fn undo(
        &mut self,
        reg: &mut CompositionRegistry,
        apply: &dyn CompositionApplyFn,
    ) -> Result<(), CompositionError> {
        if !self.can_undo() {
            return Err(CompositionError::InvalidArgument(
                "nothing to undo".to_string(),
            ));
        }
        let entry = self.entries[self.cursor as usize].clone();
        apply.apply(reg, &entry.inverse)?;
        self.cursor -= 1;
        Ok(())
    }

    /// Re-apply the forward command after the cursor and step forward.
    /// The recorded `expected_revision` (if any) is stripped first: it was
    /// the gate for the *original* issue, and redoing against the moved
    /// revision would spuriously conflict with its own undo.
    pub fn redo(
        &mut self,
        reg: &mut CompositionRegistry,
        apply: &dyn CompositionApplyFn,
    ) -> Result<(), CompositionError> {
        if !self.can_redo() {
            return Err(CompositionError::InvalidArgument(
                "nothing to redo".to_string(),
            ));
        }
        self.cursor += 1;
        let entry = self.entries[self.cursor as usize].clone();
        apply.apply(reg, &without_expected_revision(&entry.forward))?;
        Ok(())
    }

    /// True when an entry can be undone.
    pub fn can_undo(&self) -> bool {
        self.cursor >= 0
    }

    /// True when an entry can be redone.
    pub fn can_redo(&self) -> bool {
        self.cursor < self.entries.len() as isize - 1
    }

    /// Number of recorded entries.
    pub fn get_log_size(&self) -> usize {
        self.entries.len()
    }

    /// Snapshot of all entries in apply order.
    pub fn snapshot_entries(&self) -> Vec<CompositionLogEntry> {
        self.entries.clone()
    }

    /// Reset the log to empty.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.cursor = -1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    const EPS: f32 = 1e-3;

    fn assert_close(a: f32, b: f32, what: &str) {
        assert!((a - b).abs() < EPS, "{what}: {a} != {b}");
    }

    /// Canonical sample: 128x64 source, trim at (10, 5) of 32x16,
    /// center pivot, packed at atlas (100, 50) without rotation.
    fn sample(rotation: QuarterTurn, pivot: Pivot) -> FramePlacement {
        let (w, h) = match rotation {
            QuarterTurn::Cw90 | QuarterTurn::Ccw90 => (16, 32),
            _ => (32, 16),
        };
        FramePlacement {
            source_size: Size::new(128.0, 64.0),
            trim_offset: Vec2::new(10.0, 5.0),
            trim_size: Size::new(32.0, 16.0),
            atlas_rect: AtlasRect {
                x: 100,
                y: 50,
                w,
                h,
            },
            rotation,
            pivot,
        }
    }

    fn center() -> Pivot {
        Pivot::from_anchor(Anchor::Center)
    }

    #[test]
    fn space_units_and_axis_conventions() {
        assert_eq!(SpaceKind::Image.unit(), LengthUnit::Pixel);
        assert_eq!(SpaceKind::Frame.unit(), LengthUnit::Pixel);
        assert_eq!(SpaceKind::Atlas.unit(), LengthUnit::Pixel);
        assert_eq!(SpaceKind::Local.unit(), LengthUnit::Pixel);
        assert_eq!(SpaceKind::Rig.unit(), LengthUnit::RigUnit);
        assert_eq!(SpaceKind::World.unit(), LengthUnit::WorldUnit);
        assert!(!SpaceKind::Image.y_up());
        assert!(!SpaceKind::Frame.y_up());
        assert!(!SpaceKind::Atlas.y_up());
        assert!(SpaceKind::Local.y_up());
        assert!(SpaceKind::Rig.y_up());
        assert!(SpaceKind::World.y_up());
    }

    #[test]
    fn anchor_pivots_cover_all_nine_positions() {
        let cases = [
            (Anchor::Center, 0.5, 0.5),
            (Anchor::TopLeft, 0.0, 0.0),
            (Anchor::TopRight, 1.0, 0.0),
            (Anchor::BottomLeft, 0.0, 1.0),
            (Anchor::BottomRight, 1.0, 1.0),
            (Anchor::TopCenter, 0.5, 0.0),
            (Anchor::BottomCenter, 0.5, 1.0),
            (Anchor::CenterLeft, 0.0, 0.5),
            (Anchor::CenterRight, 1.0, 0.5),
        ];
        for (anchor, x, y) in cases {
            let p = anchor.to_pivot();
            assert_close(p.x, x, "pivot x");
            assert_close(p.y, y, "pivot y");
            assert!(p.is_valid());
        }
        // Bevy Anchor(Vec2) is center-relative with y up.
        assert_eq!(center().to_bevy_anchor_offset(), (0.0, 0.0));
        assert_eq!(
            Anchor::TopLeft.to_pivot().to_bevy_anchor_offset(),
            (-0.5, 0.5)
        );
        assert_eq!(
            Anchor::BottomRight.to_pivot().to_bevy_anchor_offset(),
            (0.5, -0.5)
        );
        assert_eq!(
            Anchor::TopCenter.to_pivot().to_bevy_anchor_offset(),
            (0.0, 0.5)
        );
    }

    #[test]
    fn image_frame_roundtrip_with_trim_offset() {
        let pl = sample(QuarterTurn::None, center());
        pl.validate().unwrap();
        let f = pl.image_to_frame(ImagePoint::new(26.0, 13.0)).unwrap();
        assert_close(f.x, 16.0, "frame x");
        assert_close(f.y, 8.0, "frame y");
        let back = pl.frame_to_image(f).unwrap();
        assert_close(back.x, 26.0, "image x");
        assert_close(back.y, 13.0, "image y");
        // Points in the trimmed-away margin are rejected, not clamped.
        assert!(matches!(
            pl.image_to_frame(ImagePoint::new(0.0, 0.0)),
            Err(CompositionError::OutOfBounds {
                space: SpaceKind::Frame,
                ..
            })
        ));
        assert!(pl.frame_to_image(FramePoint::new(33.0, 0.0)).is_err());
    }

    #[test]
    fn frame_atlas_roundtrip_every_quarter_turn() {
        for rotation in [
            QuarterTurn::None,
            QuarterTurn::Cw90,
            QuarterTurn::Cw180,
            QuarterTurn::Ccw90,
        ] {
            let pl = sample(rotation, center());
            pl.validate().unwrap();
            for x in [0.0, 1.0, 7.5, 31.0, 32.0] {
                for y in [0.0, 3.25, 15.0, 16.0] {
                    let atlas = pl.frame_to_atlas(FramePoint::new(x, y)).unwrap();
                    let back = pl.atlas_to_frame(atlas).unwrap();
                    assert_close(back.x, x, "frame->atlas->frame x");
                    assert_close(back.y, y, "frame->atlas->frame y");
                    // And the composed Image<->Atlas path agrees.
                    let img = pl.frame_to_image(FramePoint::new(x, y)).unwrap();
                    assert_eq!(pl.image_to_atlas(img).unwrap(), atlas);
                    assert_eq!(pl.atlas_to_image(atlas).unwrap(), img);
                }
            }
        }
    }

    #[test]
    fn frame_atlas_known_rotated_corners() {
        // Cw90 in a 32x16 trim: (x, y) -> (16 - y, x) + (100, 50).
        let pl = sample(QuarterTurn::Cw90, center());
        let a = pl.frame_to_atlas(FramePoint::new(0.0, 0.0)).unwrap();
        assert_close(a.x, 116.0, "cw90 corner x");
        assert_close(a.y, 50.0, "cw90 corner y");
        // Ccw90: (x, y) -> (y, 32 - x) + (100, 50).
        let pl = sample(QuarterTurn::Ccw90, center());
        let a = pl.frame_to_atlas(FramePoint::new(0.0, 0.0)).unwrap();
        assert_close(a.x, 100.0, "ccw90 corner x");
        assert_close(a.y, 82.0, "ccw90 corner y");
        // Cw180: (x, y) -> (32 - x, 16 - y) + (100, 50).
        let pl = sample(QuarterTurn::Cw180, center());
        let a = pl.frame_to_atlas(FramePoint::new(32.0, 16.0)).unwrap();
        assert_close(a.x, 100.0, "cw180 corner x");
        assert_close(a.y, 50.0, "cw180 corner y");
        // Outside the stored atlas rect is rejected.
        assert!(matches!(
            pl.atlas_to_frame(AtlasPoint::new(99.0, 50.0)),
            Err(CompositionError::OutOfBounds {
                space: SpaceKind::Atlas,
                ..
            })
        ));
    }

    #[test]
    fn frame_local_roundtrip_center_and_offcenter_pivots() {
        // Center pivot: pivot_px = (64, 32). Frame (16, 8) is untrimmed
        // (26, 13), so Local = (26-64, 32-13) = (-38, 19).
        let pl = sample(QuarterTurn::None, center());
        let l = pl.frame_to_local(FramePoint::new(16.0, 8.0)).unwrap();
        assert_close(l.x, -38.0, "local x center pivot");
        assert_close(l.y, 19.0, "local y center pivot");
        // Off-center pivot (0.25, 0.75): pivot_px = (32, 48).
        // Frame (0, 0) is untrimmed (10, 5), so Local = (-22, 43).
        let pl = sample(QuarterTurn::None, Pivot::new(0.25, 0.75));
        let l = pl.frame_to_local(FramePoint::new(0.0, 0.0)).unwrap();
        assert_close(l.x, -22.0, "local x off-center pivot");
        assert_close(l.y, 43.0, "local y off-center pivot");
        // Grid roundtrip for both pivots, Image<->Local composed too.
        for pivot in [center(), Pivot::new(0.25, 0.75), Pivot::new(0.0, 1.0)] {
            let pl = sample(QuarterTurn::Cw90, pivot);
            for x in [0.0, 5.5, 32.0] {
                for y in [0.0, 16.0] {
                    let f = FramePoint::new(x, y);
                    let l = pl.frame_to_local(f).unwrap();
                    let back = pl.local_to_frame(l).unwrap();
                    assert_close(back.x, x, "local roundtrip x");
                    assert_close(back.y, y, "local roundtrip y");
                    let img = pl.frame_to_image(f).unwrap();
                    assert_eq!(pl.local_to_image(l).unwrap(), img);
                    assert_eq!(pl.image_to_local(img).unwrap(), l);
                }
            }
            // A local point landing outside the trim is rejected.
            assert!(pl.local_to_frame(LocalPoint::new(10_000.0, 0.0)).is_err());
        }
    }

    #[test]
    fn invalid_placements_are_rejected() {
        let mut pl = sample(QuarterTurn::None, center());
        // Trim sticking out of the source.
        pl.trim_offset = Vec2::new(120.0, 5.0);
        assert!(matches!(
            pl.validate(),
            Err(CompositionError::InvalidPlacement(_))
        ));
        // Atlas rect not matching the rotated trim.
        let mut pl = sample(QuarterTurn::Cw90, center());
        pl.atlas_rect.w = 32; // rotated trim is 16 wide, not 32
        assert!(matches!(
            pl.validate(),
            Err(CompositionError::InvalidPlacement(_))
        ));
        // Pivot outside [0, 1].
        let pl = sample(QuarterTurn::None, Pivot::new(1.5, 0.5));
        assert!(pl.validate().is_err());
        // Zero source size.
        let mut pl = sample(QuarterTurn::None, center());
        pl.source_size = Size::new(0.0, 64.0);
        assert!(pl.validate().is_err());
    }

    #[test]
    fn local_world_roundtrip_rotations_scales_translations() {
        let placements = [
            Placement::identity(),
            Placement {
                translation: Vec2::new(100.0, -40.0),
                rotation_rad: 0.0,
                scale: Vec2::new(2.0, 0.5),
            },
            Placement {
                translation: Vec2::new(10.0, 20.0),
                rotation_rad: FRAC_PI_2, // 90°
                scale: Vec2::new(1.0, 1.0),
            },
            Placement {
                translation: Vec2::new(-5.0, 7.0),
                rotation_rad: -FRAC_PI_2, // 270°
                scale: Vec2::new(3.0, 1.0),
            },
            Placement {
                translation: Vec2::new(0.0, 0.0),
                rotation_rad: 0.7,           // arbitrary angle
                scale: Vec2::new(-1.0, 2.0), // mirrored
            },
        ];
        for pl in &placements {
            for x in [-12.25, 0.0, 3.0, 40.0] {
                for y in [-8.0, 0.0, 9.5] {
                    let w = pl.to_world(LocalPoint::new(x, y));
                    let back = pl.from_world(w).unwrap();
                    assert_close(back.x, x, "world roundtrip x");
                    assert_close(back.y, y, "world roundtrip y");
                }
            }
        }
        // Known values: rotation 0, scale (2, 0.5), translation (100, -40).
        let pl = placements[1];
        let w = pl.to_world(LocalPoint::new(3.0, 4.0));
        assert_close(w.x, 106.0, "world known x");
        assert_close(w.y, -38.0, "world known y");
        // 90° CCW in y-up: local +x maps to world +y.
        let w = placements[2].to_world(LocalPoint::new(1.0, 0.0));
        assert_close(w.x, 10.0, "rot90 x");
        assert_close(w.y, 21.0, "rot90 y");
    }

    #[test]
    fn placement_from_transform_values_mirrors_transform2d_shape() {
        let v = serde_json::json!({
            "translation": {"x": 10.0, "y": 20.0},
            "rotation": 1.5,
            "scale": [2.0, 3.0, 1.0]
        });
        let pl = Placement::from_transform_values(&v);
        assert_eq!(pl.translation, Vec2::new(10.0, 20.0));
        assert_close(pl.rotation_rad, 1.5, "rotation rad");
        assert_eq!(pl.scale, Vec2::new(2.0, 3.0));
        // Absent fields default to identity components.
        assert_eq!(
            Placement::from_transform_values(&serde_json::json!({})),
            Placement::identity()
        );
    }

    #[test]
    fn zero_scale_is_non_invertible() {
        let pl = Placement {
            scale: Vec2::new(0.0, 1.0),
            ..Placement::identity()
        };
        assert!(matches!(
            pl.from_world(WorldPoint::new(0.0, 0.0)),
            Err(CompositionError::NonInvertible(_))
        ));
        // Forward mapping remains defined (degenerate, but total).
        assert_eq!(
            pl.to_world(LocalPoint::new(5.0, 5.0)),
            WorldPoint::new(0.0, 5.0)
        );
    }

    #[test]
    fn local_rig_roundtrip_and_full_chain_to_world() {
        let att = RigAttachment {
            offset: Vec2::new(-4.0, 9.0),
            rotation_rad: -0.4,
            scale: Vec2::new(1.5, 1.5),
        };
        for x in [-7.0, 0.0, 12.5] {
            for y in [-3.0, 6.0] {
                let r = att.to_rig(LocalPoint::new(x, y));
                let back = att.from_rig(r).unwrap();
                assert_close(back.x, x, "rig roundtrip x");
                assert_close(back.y, y, "rig roundtrip y");
            }
        }
        // Full chain: Image -> Local -> World -> back to Image.
        let pl = sample(QuarterTurn::Cw90, Pivot::new(0.25, 0.75));
        let placement = Placement {
            translation: Vec2::new(50.0, 60.0),
            rotation_rad: 0.3,
            scale: Vec2::new(2.0, 2.0),
        };
        let img = ImagePoint::new(30.0, 12.0);
        let world = placement.to_world(pl.image_to_local(img).unwrap());
        let back = pl
            .local_to_image(placement.from_world(world).unwrap())
            .unwrap();
        assert_close(back.x, img.x, "chain image x");
        assert_close(back.y, img.y, "chain image y");
    }

    fn set_cmd(id: &str, pl: FramePlacement, rev: Option<u64>) -> CompositionCommand {
        CompositionCommand::SetFramePlacement {
            id: StableId::new(id),
            placement: pl,
            expected_revision: rev,
        }
    }

    #[test]
    fn undo_redo_preserve_stable_identity() {
        let apply = CompositionProcessorApply;
        let mut reg = CompositionRegistry::new();
        let mut log = CompositionLog::new();
        let hero = StableId::new("hero");
        let first = sample(QuarterTurn::None, center());
        let second = sample(QuarterTurn::Cw90, Pivot::new(0.25, 0.75));

        let cmd = set_cmd("hero", first, Some(0));
        let inv = apply.apply(&mut reg, &cmd).unwrap();
        log.record(&cmd, inv);
        assert_eq!(reg.revision(), 1);
        assert_eq!(reg.placement(&hero), Some(first));

        // Replace under the same identity, then walk history both ways.
        let cmd2 = set_cmd("hero", second, Some(1));
        let inv2 = apply.apply(&mut reg, &cmd2).unwrap();
        log.record(&cmd2, inv2);
        assert_eq!(reg.placement(&hero), Some(second));

        log.undo(&mut reg, &apply).unwrap();
        assert_eq!(
            reg.placement(&hero),
            Some(first),
            "undo restores value under same id"
        );
        assert_eq!(reg.placement_ids(), vec![hero.clone()]);

        log.undo(&mut reg, &apply).unwrap();
        assert_eq!(reg.placement(&hero), None);
        assert!(reg.placement_ids().is_empty());

        log.redo(&mut reg, &apply).unwrap();
        assert_eq!(
            reg.placement(&hero),
            Some(first),
            "redo re-registers same id"
        );
        log.redo(&mut reg, &apply).unwrap();
        assert_eq!(reg.placement(&hero), Some(second));
        assert!(!log.can_redo());
        assert_eq!(log.get_log_size(), 2);
    }

    #[test]
    fn revision_conflict_preserves_state_and_identity() {
        let mut reg = CompositionRegistry::new();
        let hero = StableId::new("hero");
        let first = sample(QuarterTurn::None, center());
        let second = sample(QuarterTurn::Cw180, center());

        apply_composition_command(&mut reg, &set_cmd("hero", first, Some(0))).unwrap();
        assert_eq!(reg.revision(), 1);

        // Stale expectation: rejected, nothing moves.
        let err =
            apply_composition_command(&mut reg, &set_cmd("hero", second, Some(0))).unwrap_err();
        assert_eq!(
            err,
            CompositionError::RevisionConflict {
                expected: 0,
                actual: 1
            }
        );
        assert_eq!(reg.revision(), 1, "conflict must not move revision");
        assert_eq!(
            reg.placement(&hero),
            Some(first),
            "conflict must not overwrite"
        );
        assert_eq!(reg.placement_ids(), vec![hero.clone()]);

        // Retrying against the current revision succeeds under the same id.
        apply_composition_command(&mut reg, &set_cmd("hero", second, Some(1))).unwrap();
        assert_eq!(reg.revision(), 2);
        assert_eq!(reg.placement(&hero), Some(second));

        // Invalid placements are also rejected without moving revision.
        let mut bad = sample(QuarterTurn::None, center());
        bad.trim_offset = Vec2::new(999.0, 0.0);
        assert!(matches!(
            apply_composition_command(&mut reg, &set_cmd("hero", bad, None)),
            Err(CompositionError::InvalidPlacement(_))
        ));
        assert_eq!(reg.revision(), 2);
        assert_eq!(reg.placement(&hero), Some(second));
    }

    #[test]
    fn batch_is_atomic_and_rejects_nested_revision() {
        let mut reg = CompositionRegistry::new();
        let ok = set_cmd("a", sample(QuarterTurn::None, center()), None);
        let missing = CompositionCommand::RemoveFramePlacement {
            id: StableId::new("ghost"),
            expected_revision: None,
        };
        let batch = CompositionCommand::Batch {
            label: "pair".to_string(),
            commands: vec![ok.clone(), missing],
        };
        assert!(matches!(
            apply_composition_command(&mut reg, &batch),
            Err(CompositionError::NotFound(_))
        ));
        assert_eq!(reg.revision(), 0, "failed batch must not move revision");
        assert_eq!(reg.placement_count(), 0, "failed batch must roll back");

        let nested = CompositionCommand::Batch {
            label: "pair".to_string(),
            commands: vec![set_cmd("a", sample(QuarterTurn::None, center()), Some(0))],
        };
        assert!(matches!(
            apply_composition_command(&mut reg, &nested),
            Err(CompositionError::InvalidArgument(_))
        ));
        assert_eq!(reg.revision(), 0);

        // A clean batch is exactly one revision step.
        apply_composition_command(&mut reg, &ok).unwrap();
        assert_eq!(reg.revision(), 1);
    }

    #[test]
    fn typed_refs_space_points_and_elapsed_time() {
        let r: TypedRef<WorldSpace> =
            TypedRef::new(StableId::new("hero"), WorldPoint::new(1.0, 2.0));
        assert_eq!(r.space(), SpaceKind::World);
        assert_eq!(r.id.as_str(), "hero");
        let json = serde_json::to_string(&r).unwrap();
        let back: TypedRef<WorldSpace> = serde_json::from_str(&json).unwrap();
        assert_eq!(back.id, r.id);
        assert_eq!(back.point, r.point);

        let sp = SpacePoint::Atlas(AtlasPoint::new(3.0, 4.0));
        assert_eq!(sp.space(), SpaceKind::Atlas);
        let json = serde_json::to_string(&sp).unwrap();
        assert_eq!(serde_json::from_str::<SpacePoint>(&json).unwrap(), sp);

        // Animation time resolves through the existing clip semantics.
        let clip = AnimationClip::regular_grid("walk", "hero.png", 64, 64, 3, 0, 4, 200, true);
        assert_eq!(ElapsedMs::new(0).frame_index_at(&clip), Some(0));
        assert_eq!(ElapsedMs::new(200).frame_index_at(&clip), Some(1));
        assert_eq!(
            ElapsedMs::new(800).frame_index_at(&clip),
            Some(0),
            "loop wraps"
        );
    }

    #[test]
    fn placement_and_command_serde_roundtrip() {
        let pl = sample(QuarterTurn::Ccw90, Pivot::new(0.25, 0.75));
        let json = serde_json::to_string(&pl).unwrap();
        assert_eq!(serde_json::from_str::<FramePlacement>(&json).unwrap(), pl);

        let cmd = set_cmd("hero", pl, Some(3));
        let json = serde_json::to_string(&cmd).unwrap();
        assert!(
            json.contains("\"type\":\"SetFramePlacement\""),
            "got: {json}"
        );
        assert_eq!(
            serde_json::from_str::<CompositionCommand>(&json).unwrap(),
            cmd
        );
    }
}
