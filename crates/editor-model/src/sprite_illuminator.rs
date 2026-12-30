//! Sprite Illuminator: height field, normal maps and emissive layers
//! (TASK-224, composable-studio C18).
//!
//! A sprite-authoring surface that *produces* the normal and
//! emissive maps of a C15 [`TextureSet`](crate::texture_set): the
//! painter works on a linear [`HeightField`] (raise / lower / smooth
//! / flatten brushes, bevel / emboss relief from a selection) and on
//! a linear [`EmissiveLayer`]; the normal map is *derived* from the
//! heights by a declared gradient, and the three maps of a set keep
//! the ONE shared packing of [`pack_texture_set`](crate::texture_set::pack_texture_set)
//! — alignment (trim, rotation, variants) is inherited from the set,
//! never reimplemented here.
//!
//! ## Axes, gradient and normal convention (fixed, fixture-tested)
//!
//! Image space: `x` right, `y` **down** (PNG row order). The height
//! field stores one linear `f32` per pixel. Gradients are computed
//! per pixel with the declared [`GradientMethod`] (`Sobel` default:
//! the 3×3 Sobel operator divided by 8 per pixel step; `Central`:
//! `(h(x+1) − h(x−1)) / 2`). With `tile` mode the neighbours wrap
//! modulo the field size, so a tileable field yields seamless
//! normals across the seam; without it neighbours clamp to the edge
//! (declared behaviour, asserted in tests).
//!
//! The encoded convention is **OpenGL** (the default
//! [`NormalConvention`]): with `gx = dh/dx`, `gy = dh/dy` (y down)
//! and strength `s`, the unit tangent-space normal is
//! `normalize(−gx·s, +gy·s, 1)` — so a slope whose height grows
//! toward `+x` encodes `R < 128` (negative x component) and a slope
//! whose height grows toward `+y` (down) encodes `G > 128`.
//! [`NormalConvention::DirectX`] flips only the green channel. Every
//! produced normal is unit length by construction (pre-encoding
//! scan asserted in tests); encoding to bytes is the lossy
//! `round((n·0.5+0.5)·255)` step.
//!
//! ## Color data vs linear data (typed, never mixed)
//!
//! Every produced map is an [`RgbaMap`] carrying its
//! [`MapKind`](crate::texture_set::MapKind) and its
//! [`MapSpace`]: `Color = Srgb`, `Normal = LinearData`,
//! `Emissive = LinearData` (custom kinds default to linear data and
//! may declare otherwise). Construction with a mismatched space is
//! a typed error, and [`RgbaMap::export_as`] refuses to re-label a
//! map as a different kind — exporting a normal map *as* color (or
//! vice versa) cannot happen silently. Paint values enter as sRGB
//! and are converted with the exact sRGB↔linear piecewise transfer
//! ([`srgb_to_linear`] / [`linear_to_srgb`]); stored heights and
//! emissive pixels are always linear.
//!
//! ## Painting, masks, selection and undo
//!
//! [`BrushStroke`]s (kind, centre, radius, strength, optional
//! flatten target) and dabs are gated by the document's working
//! [`PixelMask`] when one is set: masked-out pixels never change.
//! A rectangular [`RectSelection`] is stored document state and a
//! bevel/emboss source ([`BevelSelection::Rect`] / `::Mask`);
//! bevels raise the selection interior onto a plateau with a ramp
//! of `bevel_width` pixels measured from the border (Chebyshev
//! distance), emboss additionally grooves the exterior ring.
//!
//! Mutations ride [`IlluminatorCommand`]s with optimistic
//! `expected_revision` gating (the C01 composition pattern): every
//! successful top-level apply moves the revision once, failures
//! move nothing, and the returned inverse is a full
//! [`IlluminatorCommand::SetState`] snapshot so undo/redo through
//! [`IlluminatorLog`] is exact. Batch sub-commands must not carry
//! their own revision expectation.
//!
//! ## Surfaces and declared NOT_RUN boundaries
//!
//! Exercised here: the pure model (this module) and the native
//! batch CLI in `editor-application` (`illuminator-pack-set`,
//! which generates aligned normal/emissive maps from a color
//! directory and packs them with the shared C15 plan); a real Bevy
//! offscreen lighting witness lives in `editor-bevy`
//! (`sprite_illuminator`: a lit sprite material reusing the C07
//! sprite-extension pattern) with an ignored GPU integration test
//! in `editor-application`.
//!
//! **Gui panel (TASK-774) and remaining NOT_RUN boundaries:**
//! - **GUI panel delivered (TASK-774)**: the full-window
//!   Iluminación studio (`wasm_illumination` bridge +
//!   `IlluminationStudioPanel.tsx`) binds to this model over the
//!   Sprite Studio frame: colour/relief/normal/emissive views,
//!   draft relief painting and a test light that never commits.
//!   Its Playwright focal spec is
//!   `frontend/tests/task774-illumination-studio.spec.ts`.
//! - **Emissive painting in the GUI**: NOT_RUN — the panel shows
//!   the service-generated (black) emissive map; painting emission
//!   stays a model/CLI capability (`paint_emissive`), unwired in
//!   the panel.
//! - **Scene-preview attach**: NOT_RUN — applying the illuminated
//!   material inside the scene preview is not registered there
//!   (see `editor-bevy::sprite_illuminator`); the panel surfaces
//!   the limit (`illuminated_attach_not_run`) and the typed
//!   `destination_without_material` error for material-less
//!   destinations.
//! - **Mesh2d lit pipeline**: Bevy's 2D sprite stack has no lit
//!   `Mesh2d` pipeline in this workspace; the delivered witness
//!   uses a `MaterialExtension2d` sprite material (the existing C07
//!   pattern) instead of inventing a mesh pipeline. A dedicated
//!   `Mesh2d` + tangent-space pipeline remains NOT_RUN.
//! - **SDK / MCP / WebMCP / Code Mode dispatch**: no GREP-op wiring
//!   added (same declared boundary as C14/C15); all types are serde
//!   so adapters can carry them once wired. Exercised surfaces:
//!   pure core, native CLI batch, Bevy offscreen GPU witness.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::texture_set::MapKind;

/// Format version of the serializable illuminator document/state.
pub const ILLUMINATOR_FORMAT_VERSION: u32 = 1;

// ─────────────────────────────────────────────────────────────────────────
// Errors
// ─────────────────────────────────────────────────────────────────────────

/// Errors returned by height-field painting, normal/emissive
/// derivation and typed map export. Every failure is loud and
/// typed: zero sizes, invalid strengths/radii and out-of-range
/// selections are never clamped away.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum IlluminatorError {
    /// A dimension (field, layer, mask, map) is zero.
    #[error("zero dimension: {width}x{height} (both must be at least 1)")]
    ZeroDimension {
        /// Offending width.
        width: u32,
        /// Offending height.
        height: u32,
    },
    /// A pixel buffer does not match its declared dimensions, or
    /// companion layers (height vs emissive vs mask) disagree.
    #[error("size mismatch: {0}")]
    SizeMismatch(String),
    /// Brush/normal/emissive strength is non-finite or outside the
    /// declared range for its kind.
    #[error("invalid strength {0}: must be finite and in the declared range for its kind")]
    InvalidStrength(f32),
    /// Brush radius or bevel width is zero.
    #[error("invalid radius {0}: must be at least 1")]
    InvalidRadius(u32),
    /// A rectangular selection is empty or falls outside the field.
    #[error("selection ({x},{y},{w}x{h}) is empty or outside the {width}x{height} field")]
    SelectionOutOfRange {
        /// Selection left edge.
        x: u32,
        /// Selection top edge.
        y: u32,
        /// Selection width.
        w: u32,
        /// Selection height.
        h: u32,
        /// Field width it was checked against.
        width: u32,
        /// Field height it was checked against.
        height: u32,
    },
    /// Optimistic-concurrency rejection: the command expected a
    /// different document revision. Nothing was mutated.
    #[error("revision conflict: expected {expected}, actual {actual}")]
    RevisionConflict {
        /// Revision the command was issued against.
        expected: u64,
        /// Revision the document is actually at.
        actual: u64,
    },
    /// Malformed command shape (batch revision nesting, undo/redo
    /// on an exhausted log, non-finite pixel data, ...).
    #[error("invalid illuminator argument: {0}")]
    InvalidArgument(String),
    /// A map was declared with a color space that contradicts its
    /// kind (e.g. a normal map declared as sRGB).
    #[error("map kind {kind:?} requires {expected:?} data, got {actual:?}")]
    SpaceMismatch {
        /// Map kind whose space was contradicted.
        kind: MapKind,
        /// Space the kind requires.
        expected: MapSpace,
        /// Space actually declared.
        actual: MapSpace,
    },
    /// Export was asked to re-label a map as a different kind:
    /// normal-as-color (or any cross-kind export) is refused.
    #[error("cannot export {actual:?} map as {expected:?}: map kinds never mix")]
    MapKindMismatch {
        /// Kind the caller asked to export as.
        expected: MapKind,
        /// Kind the map actually is.
        actual: MapKind,
    },
    /// TASK-774: an illuminated result was directed at a
    /// destination (scene sprite / entity) that carries no
    /// material preset. This is a declared limit, not a silent
    /// no-op: the maps were generated, but there is no material
    /// to apply them through.
    #[error(
        "destination {destination:?} has no material: illuminated maps cannot be applied there (limit: assign a material preset to the destination first)"
    )]
    DestinationWithoutMaterial {
        /// Destination that lacks a material (entity id/name or
        /// the scene destination label).
        destination: String,
    },
}

// ─────────────────────────────────────────────────────────────────────────
// Color space discipline (typed linear data)
// ─────────────────────────────────────────────────────────────────────────

/// Declared interpretation of a map's bytes. `Srgb` maps are
/// display-referred (sampled with sRGB decoding); `LinearData`
/// maps (normals, emissive, heights) are raw linear values and
/// must never be sampled or exported as if they were sRGB color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MapSpace {
    /// sRGB display-referred color data.
    Srgb,
    /// Linear numeric data (normal vectors, emissive radiance,
    /// heights) — values are stored verbatim.
    LinearData,
}

impl MapSpace {
    /// Stable slug: `srgb` / `linear-data`.
    pub fn slug(&self) -> &'static str {
        match self {
            MapSpace::Srgb => "srgb",
            MapSpace::LinearData => "linear-data",
        }
    }

    /// The space a standard map kind requires: color is sRGB,
    /// normal and emissive are linear data, custom maps default to
    /// linear data.
    pub fn for_kind(kind: &MapKind) -> Self {
        match kind {
            MapKind::Color => MapSpace::Srgb,
            MapKind::Normal | MapKind::Emissive | MapKind::Custom(_) => MapSpace::LinearData,
        }
    }
}

/// Convert one sRGB channel value (0..=1, clamped) to linear light
/// with the exact piecewise sRGB transfer function.
pub fn srgb_to_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Convert one linear channel value (0..=1, clamped) to sRGB with
/// the exact piecewise inverse transfer function.
pub fn linear_to_srgb(l: f32) -> f32 {
    let l = l.clamp(0.0, 1.0);
    if l <= 0.0031308 {
        l * 12.92
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    }
}

/// sRGB byte → linear value in [0, 1] (paint input conversion).
pub fn srgb_u8_to_linear(v: u8) -> f32 {
    srgb_to_linear(v as f32 / 255.0)
}

/// Linear value → sRGB byte (display/export conversion, clamped).
pub fn linear_to_srgb_u8(l: f32) -> u8 {
    (linear_to_srgb(l) * 255.0).round().clamp(0.0, 255.0) as u8
}

// ─────────────────────────────────────────────────────────────────────────
// Height field, masks, selections
// ─────────────────────────────────────────────────────────────────────────

/// A rectangular selection in image pixels (x right, y down).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RectSelection {
    /// Left edge in px.
    pub x: u32,
    /// Top edge in px.
    pub y: u32,
    /// Width in px (must be ≥ 1 and inside the field).
    pub w: u32,
    /// Height in px (must be ≥ 1 and inside the field).
    pub h: u32,
}

impl RectSelection {
    /// Validate against a field size: non-empty and fully inside.
    pub fn validate_in(&self, width: u32, height: u32) -> Result<(), IlluminatorError> {
        let ok = self.w >= 1
            && self.h >= 1
            && self.x as u64 + self.w as u64 <= width as u64
            && self.y as u64 + self.h as u64 <= height as u64;
        if ok {
            Ok(())
        } else {
            Err(IlluminatorError::SelectionOutOfRange {
                x: self.x,
                y: self.y,
                w: self.w,
                h: self.h,
                width,
                height,
            })
        }
    }

    /// True when pixel `(x, y)` is inside the selection.
    pub fn contains(&self, x: u32, y: u32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// Per-pixel working mask: painting only lands where `allows` is
/// true. Dimensions must match the field they gate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelMask {
    /// Mask width in px.
    pub width: u32,
    /// Mask height in px.
    pub height: u32,
    /// Row-major allow flags (`y * width + x`), length `width*height`.
    pub allowed: Vec<bool>,
}

impl PixelMask {
    /// Build a mask from row-major flags, validating size.
    pub fn new(width: u32, height: u32, allowed: Vec<bool>) -> Result<Self, IlluminatorError> {
        if width == 0 || height == 0 {
            return Err(IlluminatorError::ZeroDimension { width, height });
        }
        if allowed.len() != (width * height) as usize {
            return Err(IlluminatorError::SizeMismatch(format!(
                "mask is {}x{} but carries {} flags",
                width,
                height,
                allowed.len()
            )));
        }
        Ok(Self {
            width,
            height,
            allowed,
        })
    }

    /// A mask allowing every pixel.
    pub fn all(width: u32, height: u32) -> Result<Self, IlluminatorError> {
        Self::new(width, height, vec![true; (width * height) as usize])
    }

    /// A mask allowing exactly the pixels of `rect` (validated to
    /// be inside the `width`×`height` field).
    pub fn from_rect(
        width: u32,
        height: u32,
        rect: &RectSelection,
    ) -> Result<Self, IlluminatorError> {
        rect.validate_in(width, height)?;
        let mut allowed = vec![false; (width * height) as usize];
        for y in rect.y..rect.y + rect.h {
            for x in rect.x..rect.x + rect.w {
                allowed[(y * width + x) as usize] = true;
            }
        }
        Self::new(width, height, allowed)
    }

    /// True when `(x, y)` may be painted (out-of-bounds is denied).
    pub fn allows(&self, x: u32, y: u32) -> bool {
        x < self.width && y < self.height && self.allowed[(y * self.width + x) as usize]
    }

    /// Validate against a field size.
    pub fn validate_for_field(&self, width: u32, height: u32) -> Result<(), IlluminatorError> {
        if self.width != width || self.height != height {
            return Err(IlluminatorError::SizeMismatch(format!(
                "mask is {}x{} but the field is {}x{}",
                self.width, self.height, width, height
            )));
        }
        Ok(())
    }
}

/// The linear height field the illuminator paints on: one finite
/// `f32` per pixel, row-major (y down). `tile` declares that the
/// field wraps at its edges (used by gradients and smoothing);
/// without it, neighbours clamp to the edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeightField {
    /// Field width in px.
    pub width: u32,
    /// Field height in px.
    pub height: u32,
    /// Row-major heights (`y * width + x`), all finite.
    pub data: Vec<f32>,
    /// Tile mode: wrap neighbours at the edges when deriving
    /// gradients/smoothing, making the field seamless.
    #[serde(default)]
    pub tile: bool,
}

impl HeightField {
    /// A constant field.
    pub fn new(width: u32, height: u32, fill: f32, tile: bool) -> Result<Self, IlluminatorError> {
        if width == 0 || height == 0 {
            return Err(IlluminatorError::ZeroDimension { width, height });
        }
        if !fill.is_finite() {
            return Err(IlluminatorError::InvalidArgument(format!(
                "fill height must be finite, got {fill}"
            )));
        }
        Ok(Self {
            width,
            height,
            data: vec![fill; (width * height) as usize],
            tile,
        })
    }

    /// A field from row-major data, validating length and finiteness.
    pub fn from_data(
        width: u32,
        height: u32,
        data: Vec<f32>,
        tile: bool,
    ) -> Result<Self, IlluminatorError> {
        if width == 0 || height == 0 {
            return Err(IlluminatorError::ZeroDimension { width, height });
        }
        if data.len() != (width * height) as usize {
            return Err(IlluminatorError::SizeMismatch(format!(
                "height field is {}x{} but carries {} values",
                width,
                height,
                data.len()
            )));
        }
        if let Some(bad) = data.iter().position(|v| !v.is_finite()) {
            return Err(IlluminatorError::InvalidArgument(format!(
                "height at index {bad} is not finite"
            )));
        }
        Ok(Self {
            width,
            height,
            data,
            tile,
        })
    }

    /// Height at `(x, y)`, or `None` outside the field.
    pub fn get(&self, x: u32, y: u32) -> Option<f32> {
        if x < self.width && y < self.height {
            Some(self.data[(y * self.width + x) as usize])
        } else {
            None
        }
    }

    /// Neighbour height at signed offsets from `(x, y)` honouring
    /// the tile flag: wrap modulo the size when tiling, clamp to
    /// the edge otherwise. `(x, y)` itself must be inside.
    pub fn neighbor(&self, x: i32, y: i32, dx: i32, dy: i32) -> f32 {
        let nx = x + dx;
        let ny = y + dy;
        let (sx, sy) = if self.tile {
            (
                nx.rem_euclid(self.width as i32) as u32,
                ny.rem_euclid(self.height as i32) as u32,
            )
        } else {
            (
                nx.clamp(0, self.width as i32 - 1) as u32,
                ny.clamp(0, self.height as i32 - 1) as u32,
            )
        };
        self.data[(sy * self.width + sx) as usize]
    }

    /// Every pixel must be finite (guards deserialized/hand-built fields).
    pub fn validate(&self) -> Result<(), IlluminatorError> {
        if self.width == 0 || self.height == 0 {
            return Err(IlluminatorError::ZeroDimension {
                width: self.width,
                height: self.height,
            });
        }
        if self.data.len() != (self.width * self.height) as usize {
            return Err(IlluminatorError::SizeMismatch(format!(
                "height field is {}x{} but carries {} values",
                self.width,
                self.height,
                self.data.len()
            )));
        }
        if let Some(bad) = self.data.iter().position(|v| !v.is_finite()) {
            return Err(IlluminatorError::InvalidArgument(format!(
                "height at index {bad} is not finite"
            )));
        }
        Ok(())
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Brushes
// ─────────────────────────────────────────────────────────────────────────

/// Height brush kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrushKind {
    /// Add `strength * falloff` to every dabbed pixel.
    Raise,
    /// Subtract `strength * falloff`.
    Lower,
    /// Blend toward the 3×3 neighbourhood average by
    /// `strength * falloff` (strength in [0, 1]).
    Smooth,
    /// Blend toward `target_height` by `strength * falloff`
    /// (strength in [0, 1]).
    Flatten,
}

/// One brush dab: circular footprint of `radius` px around the
/// centre with linear-cone falloff `max(0, 1 − dist/radius)`
/// (`dist == radius` contributes 0; the centre contributes 1).
/// The centre may lie outside the field (the dab then clips to
/// the intersection); it may not be non-finite by construction
/// (integer coordinates).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BrushStroke {
    /// Brush behaviour.
    pub kind: BrushKind,
    /// Centre x in px (signed; may be outside the field).
    pub center_x: i32,
    /// Centre y in px (signed; may be outside the field).
    pub center_y: i32,
    /// Footprint radius in px (≥ 1).
    pub radius: u32,
    /// Dab strength: Raise/Lower take (0, 8] height units;
    /// Smooth/Flatten take [0, 1] as a blend factor.
    pub strength: f32,
    /// Flatten target height (ignored by other kinds).
    #[serde(default)]
    pub target_height: f32,
}

impl BrushStroke {
    /// Validate radius/strength/target against the kind's range.
    pub fn validate(&self) -> Result<(), IlluminatorError> {
        if self.radius == 0 {
            return Err(IlluminatorError::InvalidRadius(self.radius));
        }
        let bad_strength = !self.strength.is_finite()
            || match self.kind {
                BrushKind::Raise | BrushKind::Lower => self.strength <= 0.0 || self.strength > 8.0,
                BrushKind::Smooth | BrushKind::Flatten => !(0.0..=1.0).contains(&self.strength),
            };
        if bad_strength {
            return Err(IlluminatorError::InvalidStrength(self.strength));
        }
        if self.kind == BrushKind::Flatten && !self.target_height.is_finite() {
            return Err(IlluminatorError::InvalidArgument(format!(
                "flatten target height must be finite, got {}",
                self.target_height
            )));
        }
        Ok(())
    }
}

/// Linear-cone falloff of a dab: 1 at the centre, 0 at and beyond
/// `radius`.
pub fn brush_falloff(dist: f32, radius: u32) -> f32 {
    if radius == 0 {
        return 0.0;
    }
    (1.0 - dist / radius as f32).clamp(0.0, 1.0)
}

/// Apply one brush dab to `field`. When `mask` is given it must
/// match the field size and gates every painted pixel. Smoothing
/// reads a snapshot of the pre-dab field (no in-place smearing).
pub fn apply_brush(
    field: &mut HeightField,
    stroke: &BrushStroke,
    mask: Option<&PixelMask>,
) -> Result<(), IlluminatorError> {
    field.validate()?;
    stroke.validate()?;
    if let Some(m) = mask {
        m.validate_for_field(field.width, field.height)?;
    }
    let snapshot = field.data.clone();
    let r = stroke.radius as i32;
    let x0 = (stroke.center_x - r).max(0);
    let x1 = (stroke.center_x + r).min(field.width as i32 - 1);
    let y0 = (stroke.center_y - r).max(0);
    let y1 = (stroke.center_y + r).min(field.height as i32 - 1);
    if x0 > x1 || y0 > y1 {
        return Ok(()); // dab misses the field entirely: no-op
    }
    for y in y0..=y1 {
        for x in x0..=x1 {
            if let Some(m) = mask {
                if !m.allows(x as u32, y as u32) {
                    continue;
                }
            }
            let dx = (x - stroke.center_x) as f32;
            let dy = (y - stroke.center_y) as f32;
            let dist = (dx * dx + dy * dy).sqrt();
            let fall = brush_falloff(dist, stroke.radius);
            if fall <= 0.0 {
                continue;
            }
            let idx = (y as u32 * field.width + x as u32) as usize;
            let old = snapshot[idx];
            let w = stroke.strength * fall;
            field.data[idx] = match stroke.kind {
                BrushKind::Raise => old + w,
                BrushKind::Lower => old - w,
                BrushKind::Flatten => old + (stroke.target_height - old) * w,
                BrushKind::Smooth => {
                    let mut sum = 0.0f32;
                    for ddy in -1..=1 {
                        for ddx in -1..=1 {
                            // Snapshot lookup honouring the tile flag
                            // via a throwaway view: replicate neighbor()
                            // indexing on the snapshot.
                            let nx = if field.tile {
                                (x + ddx).rem_euclid(field.width as i32)
                            } else {
                                (x + ddx).clamp(0, field.width as i32 - 1)
                            };
                            let ny = if field.tile {
                                (y + ddy).rem_euclid(field.height as i32)
                            } else {
                                (y + ddy).clamp(0, field.height as i32 - 1)
                            };
                            sum += snapshot[(ny as u32 * field.width + nx as u32) as usize];
                        }
                    }
                    old + (sum / 9.0 - old) * w
                }
            };
        }
    }
    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────
// Bevel / emboss relief from a selection
// ─────────────────────────────────────────────────────────────────────────

/// Relief flavour applied from a selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BevelMode {
    /// Raise the interior onto a plateau (+`delta`) with a ramp of
    /// `bevel_width` px rising from the border.
    Bevel,
    /// Like bevel, plus a groove depressed by up to `delta * 0.5`
    /// in the exterior ring within `bevel_width` px of the border.
    Emboss,
}

/// Source region of a bevel/emboss: a validated rectangle or an
/// arbitrary per-pixel mask (which must match the field size).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BevelSelection {
    /// Rectangular selection.
    Rect {
        /// Selection rectangle.
        rect: RectSelection,
    },
    /// Per-pixel mask region.
    Mask {
        /// Region mask (field-sized).
        mask: PixelMask,
    },
}

impl BevelSelection {
    /// Row-major membership flags over the field (validates).
    pub fn flags(&self, width: u32, height: u32) -> Result<Vec<bool>, IlluminatorError> {
        match self {
            BevelSelection::Rect { rect } => {
                rect.validate_in(width, height)?;
                let mut flags = vec![false; (width * height) as usize];
                for y in rect.y..rect.y + rect.h {
                    for x in rect.x..rect.x + rect.w {
                        flags[(y * width + x) as usize] = true;
                    }
                }
                Ok(flags)
            }
            BevelSelection::Mask { mask } => {
                mask.validate_for_field(width, height)?;
                Ok(mask.allowed.clone())
            }
        }
    }
}

/// Chebyshev distance (king moves) from every pixel: inside
/// pixels measure to the nearest outside pixel (border inside
/// pixel = 1); `outside_dist` measures outside pixels to the
/// nearest inside pixel. Multi-source BFS over the 8-neighbourhood.
fn chebyshev_distances(inside: &[bool], width: u32, height: u32) -> (Vec<u32>, Vec<u32>) {
    let w = width as usize;
    let h = height as usize;
    let idx = |x: usize, y: usize| y * w + x;
    let mut in_dist = vec![0u32; w * h];
    let mut out_dist = vec![0u32; w * h];
    let mut queue: std::collections::VecDeque<(usize, usize, u32, bool)> =
        std::collections::VecDeque::new();
    // Seed inside border pixels (any 8-neighbour outside or off-field).
    for y in 0..h {
        for x in 0..w {
            if !inside[idx(x, y)] {
                continue;
            }
            let touches_outside = (-1i32..=1).any(|dy| {
                (-1i32..=1).any(|dx| {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    nx < 0
                        || ny < 0
                        || nx >= width as i32
                        || ny >= height as i32
                        || !inside[idx(nx as usize, ny as usize)]
                })
            });
            if touches_outside {
                in_dist[idx(x, y)] = 1;
                queue.push_back((x, y, 1, true));
            }
        }
    }
    // Seed outside pixels adjacent to the region (distance 1).
    for y in 0..h {
        for x in 0..w {
            if inside[idx(x, y)] {
                continue;
            }
            let touches_inside = (-1i32..=1).any(|dy| {
                (-1i32..=1).any(|dx| {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    nx >= 0
                        && ny >= 0
                        && nx < width as i32
                        && ny < height as i32
                        && inside[idx(nx as usize, ny as usize)]
                })
            });
            if touches_inside {
                out_dist[idx(x, y)] = 1;
                queue.push_back((x, y, 1, false));
            }
        }
    }
    while let Some((x, y, d, is_in)) = queue.pop_front() {
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let nx = x as i32 + dx;
                let ny = y as i32 + dy;
                if nx < 0 || ny < 0 || nx >= width as i32 || ny >= height as i32 {
                    continue;
                }
                let (nxu, nyu) = (nx as usize, ny as usize);
                let ni = idx(nxu, nyu);
                if is_in && inside[ni] && in_dist[ni] == 0 {
                    in_dist[ni] = d + 1;
                    queue.push_back((nxu, nyu, d + 1, true));
                } else if !is_in && !inside[ni] && out_dist[ni] == 0 {
                    out_dist[ni] = d + 1;
                    queue.push_back((nxu, nyu, d + 1, false));
                }
            }
        }
    }
    (in_dist, out_dist)
}

/// Apply a bevel/emboss relief to `field` from `selection`:
/// interior pixels rise by `delta * min(1, dist/bevel_width)`
/// (`dist` = Chebyshev distance to the border, border pixel = 1,
/// so `bevel_width == 1` is a sharp step and wider values ramp);
/// [`BevelMode::Emboss`] additionally depresses the exterior ring
/// within `bevel_width` px by up to `delta * 0.5`. Out-of-field is
/// always "outside" (tile mode does not wrap the relief). The
/// optional working `mask` gates where paint lands.
pub fn apply_bevel(
    field: &mut HeightField,
    selection: &BevelSelection,
    mode: BevelMode,
    bevel_width: u32,
    delta: f32,
    mask: Option<&PixelMask>,
) -> Result<(), IlluminatorError> {
    field.validate()?;
    if bevel_width == 0 {
        return Err(IlluminatorError::InvalidRadius(bevel_width));
    }
    if !delta.is_finite() || delta == 0.0 || delta.abs() > 8.0 {
        return Err(IlluminatorError::InvalidStrength(delta));
    }
    if let Some(m) = mask {
        m.validate_for_field(field.width, field.height)?;
    }
    let inside = selection.flags(field.width, field.height)?;
    let (in_dist, out_dist) = chebyshev_distances(&inside, field.width, field.height);
    let bw = bevel_width as f32;
    for y in 0..field.height {
        for x in 0..field.width {
            if let Some(m) = mask {
                if !m.allows(x, y) {
                    continue;
                }
            }
            let idx = (y * field.width + x) as usize;
            if inside[idx] {
                let d = in_dist[idx].max(1) as f32;
                let factor = (d / bw).min(1.0);
                field.data[idx] += delta * factor;
            } else if mode == BevelMode::Emboss {
                let d = out_dist[idx];
                if d >= 1 && d <= bevel_width {
                    // d=1 (adjacent ring) takes the full groove,
                    // fading to 0 at d = bevel_width + 1.
                    let factor = ((bevel_width - d + 1) as f32) / bw;
                    field.data[idx] -= delta * 0.5 * factor;
                }
            }
        }
    }
    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────
// Gradients and normal maps
// ─────────────────────────────────────────────────────────────────────────

/// Gradient operator used to derive normals from heights.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GradientMethod {
    /// 3×3 Sobel operator divided by 8 per pixel step (default).
    #[default]
    Sobel,
    /// Central differences `(h(+1) − h(−1)) / 2` per axis.
    Central,
}

/// Tangent-space normal-map convention. The workspace fixes
/// [`NormalConvention::OpenGl`] as its encoding (see module docs);
/// `DirectX` exists for interchange and differs only in the green
/// channel sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NormalConvention {
    /// OpenGL: `n = normalize(−gx·s, +gy·s, 1)` in image space
    /// (x right, y down): rising toward +x ⇒ R < 128.
    #[default]
    OpenGl,
    /// DirectX: green flipped, `n = normalize(−gx·s, −gy·s, 1)`.
    DirectX,
}

/// Parameters of the height→normal conversion.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NormalParams {
    /// Gradient scale (finite, ≥ 0; 0 yields flat normals).
    pub strength: f32,
    /// Gradient operator.
    #[serde(default)]
    pub method: GradientMethod,
    /// Tangent-space convention.
    #[serde(default)]
    pub convention: NormalConvention,
}

impl Default for NormalParams {
    fn default() -> Self {
        Self {
            strength: 2.0,
            method: GradientMethod::Sobel,
            convention: NormalConvention::OpenGl,
        }
    }
}

impl NormalParams {
    /// Validate the strength.
    pub fn validate(&self) -> Result<(), IlluminatorError> {
        if !self.strength.is_finite() || self.strength < 0.0 {
            return Err(IlluminatorError::InvalidStrength(self.strength));
        }
        Ok(())
    }
}

/// Height gradient `(dh/dx, dh/dy)` at `(x, y)` under `method`,
/// honouring the field's tile flag for neighbours (wrap vs clamp).
pub fn height_gradient(field: &HeightField, x: u32, y: u32, method: GradientMethod) -> (f32, f32) {
    let (xi, yi) = (x as i32, y as i32);
    let n = |dx: i32, dy: i32| field.neighbor(xi, yi, dx, dy);
    match method {
        GradientMethod::Central => ((n(1, 0) - n(-1, 0)) / 2.0, (n(0, 1) - n(0, -1)) / 2.0),
        GradientMethod::Sobel => {
            let gx = (n(1, -1) + 2.0 * n(1, 0) + n(1, 1) - (n(-1, -1) + 2.0 * n(-1, 0) + n(-1, 1)))
                / 8.0;
            let gy = (n(-1, 1) + 2.0 * n(0, 1) + n(1, 1) - (n(-1, -1) + 2.0 * n(0, -1) + n(1, -1)))
                / 8.0;
            (gx, gy)
        }
    }
}

/// Convert a height field to unit tangent-space normals
/// (row-major `[nx, ny, nz]`, `|[n]| == 1` by construction) under
/// the declared convention — see module docs for axis signs.
pub fn height_to_normals(
    field: &HeightField,
    params: &NormalParams,
) -> Result<Vec<[f32; 3]>, IlluminatorError> {
    field.validate()?;
    params.validate()?;
    let s = params.strength;
    let mut out = Vec::with_capacity((field.width * field.height) as usize);
    for y in 0..field.height {
        for x in 0..field.width {
            let (gx, gy) = height_gradient(field, x, y, params.method);
            let ny = match params.convention {
                NormalConvention::OpenGl => gy * s,
                NormalConvention::DirectX => -gy * s,
            };
            let v = [-gx * s, ny, 1.0];
            let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            out.push([v[0] / len, v[1] / len, v[2] / len]);
        }
    }
    Ok(out)
}

/// Encode unit normals as an RGBA8 normal map
/// (`round((n·0.5+0.5)·255)`, alpha 255) typed as
/// [`MapKind::Normal`] linear data.
pub fn encode_normal_map(
    normals: &[[f32; 3]],
    width: u32,
    height: u32,
) -> Result<RgbaMap, IlluminatorError> {
    let enc = |n: f32| ((n * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
    let mut pixels = Vec::with_capacity(normals.len());
    for n in normals {
        pixels.push([enc(n[0]), enc(n[1]), enc(n[2]), 255]);
    }
    RgbaMap::new(MapKind::Normal, MapSpace::LinearData, width, height, pixels)
}

/// Full height→normal-map conversion (typed [`RgbaMap`]).
pub fn height_to_normal_map(
    field: &HeightField,
    params: &NormalParams,
) -> Result<RgbaMap, IlluminatorError> {
    let normals = height_to_normals(field, params)?;
    encode_normal_map(&normals, field.width, field.height)
}

/// How a colour image seeds heights before painting / batch
/// generation. Luminance uses Rec. 709 weights over *linear* RGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HeightSource {
    /// Linear luminance of the colour image.
    Luminance,
    /// Alpha channel only (silhouette relief).
    Alpha,
    /// Linear luminance multiplied by alpha (default).
    #[default]
    LuminanceTimesAlpha,
}

/// Derive a height field from RGBA8 pixels (normally a sprite's
/// colour map): luminance is computed in linear light, so an sRGB
/// mid-grey seeds `≈0.214`, never `0.5`.
pub fn height_from_rgba8(
    pixels: &[[u8; 4]],
    width: u32,
    height: u32,
    source: HeightSource,
    tile: bool,
) -> Result<HeightField, IlluminatorError> {
    if width == 0 || height == 0 {
        return Err(IlluminatorError::ZeroDimension { width, height });
    }
    if pixels.len() != (width * height) as usize {
        return Err(IlluminatorError::SizeMismatch(format!(
            "image is {}x{} but carries {} pixels",
            width,
            height,
            pixels.len()
        )));
    }
    let mut data = Vec::with_capacity(pixels.len());
    for p in pixels {
        let lum = 0.2126 * srgb_u8_to_linear(p[0])
            + 0.7152 * srgb_u8_to_linear(p[1])
            + 0.0722 * srgb_u8_to_linear(p[2]);
        let a = p[3] as f32 / 255.0;
        data.push(match source {
            HeightSource::Luminance => lum,
            HeightSource::Alpha => a,
            HeightSource::LuminanceTimesAlpha => lum * a,
        });
    }
    HeightField::from_data(width, height, data, tile)
}

// ─────────────────────────────────────────────────────────────────────────
// TASK-774: the one generation service + test-light preview
//
// `generate_illuminated_maps` is THE service both surfaces share:
// the native `illuminator-pack-set` batch (via
// `editor_application::atlas_cli::pack_illuminated_inner`) and the
// in-editor illuminated view (the `wasm_illumination` bridge over
// the Sprite Studio frame). Same input pixels + same parameters
// therefore produce byte-identical maps on both surfaces — the
// equivalence is by construction and is additionally pinned
// per-pixel by the TASK-774 focal tests.
//
// Vertical axis (declared once, relied on everywhere): image
// space `y` grows **down** in PNG row order. Normals use the
// OpenGL convention of the module docs (`+gy` encoded in green),
// so a slope whose height grows toward `+y` (downward on screen)
// encodes `G > 128`. No surface flips rows: service output row
// `r` is sheet row `r`.
// ─────────────────────────────────────────────────────────────────────────

/// Declared vertical-axis orientation shared by the service, the
/// batch CLI and the illuminated view (see the section docs
/// above). Surfaced verbatim by adapters so the GUI can show the
/// same wording the tests pin.
pub const ILLUMINATION_Y_AXIS_NOTE: &str =
    "Eje vertical: y crece hacia abajo (orden de filas PNG); convencion OpenGL: una pendiente que crece hacia +y codifica G>128. Ninguna superficie voltea las filas.";

/// The four maps one generation produces from a colour input:
/// the colour map itself (typed, untouched bytes), the seeded
/// height field relief is sculpted on, the derived normal map
/// and a black emissive map (emission is painted separately via
/// [`EmissiveLayer`]; batch generation starts from black).
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedMaps {
    /// Colour map (`Color`, sRGB) — the input bytes verbatim.
    pub color: RgbaMap,
    /// Height field seeded from the colour pixels.
    pub height: HeightField,
    /// Normal map derived from `height` under `normal` params.
    pub normal: RgbaMap,
    /// Black emissive map (`Emissive`, linear data).
    pub emissive: RgbaMap,
}

/// Generate the aligned illuminated map set for one colour image:
/// seed heights by `source`, derive normals by `normal` params,
/// black emissive. This is the single implementation behind the
/// batch packer and the illuminated preview view (TASK-774 AC2).
pub fn generate_illuminated_maps(
    color_pixels: &[[u8; 4]],
    width: u32,
    height: u32,
    normal: &NormalParams,
    source: HeightSource,
    tile: bool,
) -> Result<GeneratedMaps, IlluminatorError> {
    let color = RgbaMap::new(
        MapKind::Color,
        MapSpace::Srgb,
        width,
        height,
        color_pixels.to_vec(),
    )?;
    let field = height_from_rgba8(color_pixels, width, height, source, tile)?;
    let normal = height_to_normal_map(&field, normal)?;
    let emissive = emissive_layer_to_map(&EmissiveLayer::new(width, height)?)?;
    Ok(GeneratedMaps {
        color,
        height: field,
        normal,
        emissive,
    })
}

/// Display encoding of a height field as a grayscale relief map
/// (`Custom("relief")`, linear data): each height is clamped to
/// [0, 1] and stored as a grey byte. Display only — the field
/// itself keeps its unclamped values.
pub fn height_to_relief_map(field: &HeightField) -> Result<RgbaMap, IlluminatorError> {
    field.validate()?;
    let pixels = field
        .data
        .iter()
        .map(|h| {
            let g = (h.clamp(0.0, 1.0) * 255.0).round() as u8;
            [g, g, g, 255]
        })
        .collect();
    RgbaMap::new(
        MapKind::Custom("relief".to_string()),
        MapSpace::LinearData,
        field.width,
        field.height,
        pixels,
    )
}

/// A *test light*: preview-only lighting parameters. A test light
/// is never document state — shading with it reads maps and
/// returns new bytes, so moving it cannot dirty the document
/// (TASK-774 AC1/AC3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TestLight {
    /// Unit tangent-space direction **to** the light
    /// (`x` right, `y` down in image space, `z` out of the
    /// surface), normalized at construction.
    pub direction: [f32; 3],
    /// Linear light colour multiplier per channel.
    pub color: [f32; 3],
    /// Ambient term added before the lambert term.
    pub ambient: f32,
    /// Emissive intensity multiplier.
    pub emissive_intensity: f32,
}

impl TestLight {
    /// Build from a direction-to-light (normalized here; a zero or
    /// non-finite direction is rejected, never silently replaced
    /// in the model — the Bevy material has its own documented
    /// fallback), a linear colour, ambient and emissive terms.
    pub fn new(
        direction: [f32; 3],
        color: [f32; 3],
        ambient: f32,
        emissive_intensity: f32,
    ) -> Result<Self, IlluminatorError> {
        let len = (direction[0] * direction[0]
            + direction[1] * direction[1]
            + direction[2] * direction[2])
            .sqrt();
        if !len.is_finite() || len <= 1e-6 {
            return Err(IlluminatorError::InvalidArgument(format!(
                "test light direction must be finite and non-zero, got {direction:?}"
            )));
        }
        for (label, value) in [
            ("color", color.iter().all(|c| c.is_finite())),
            ("ambient", ambient.is_finite()),
            ("emissive_intensity", emissive_intensity.is_finite()),
        ] {
            if !value {
                return Err(IlluminatorError::InvalidArgument(format!(
                    "test light {label} must be finite"
                )));
            }
        }
        Ok(Self {
            direction: [direction[0] / len, direction[1] / len, direction[2] / len],
            color,
            ambient,
            emissive_intensity,
        })
    }

    /// Straight-on default test light (white, ambient 0.15,
    /// emissive ×1) — mirrors the witness defaults.
    pub fn straight_on() -> Self {
        Self {
            direction: [0.0, 0.0, 1.0],
            color: [1.0, 1.0, 1.0],
            ambient: 0.15,
            emissive_intensity: 1.0,
        }
    }

    /// Direction from planar light-plane coordinates `(x, y)` in
    /// `[-1, 1]²` (image space, `y` down): `z = sqrt(1 − x² − y²)`
    /// clamped at 0, then normalized. Coordinates outside the unit
    /// disc are scaled back onto it rather than rejected, because
    /// GUI sliders can overshoot diagonally; the declared result
    /// is the normalized clamped vector.
    pub fn direction_from_xy(x: f32, y: f32) -> Result<[f32; 3], IlluminatorError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(IlluminatorError::InvalidArgument(format!(
                "test light plane coordinates must be finite, got ({x}, {y})"
            )));
        }
        let r2 = x * x + y * y;
        let (x, y) = if r2 > 1.0 {
            let r = r2.sqrt();
            (x / r, y / r)
        } else {
            (x, y)
        };
        let z = (1.0 - x * x - y * y).max(0.0).sqrt();
        Ok([x, y, z])
    }
}

/// Shade typed maps under a [`TestLight`] into a new colour map:
/// the CPU mirror of `sprite_illuminated.wesl` /
/// `editor_bevy::shade_illuminated` over byte maps —
/// `srgb(albedo_linear · (ambient + color · max(dot(N, L), 0)) +
/// emissive_linear · intensity)`, alpha copied from the albedo.
/// Kinds are verified through the identity [`RgbaMap::export_as`]
/// so a normal map passed as colour (or any cross-kind call)
/// fails typed instead of shading nonsense. The inputs are only
/// read: the test light never mutates the document (AC3).
pub fn shade_maps(
    albedo: &RgbaMap,
    normal: &RgbaMap,
    emissive: &RgbaMap,
    light: &TestLight,
) -> Result<RgbaMap, IlluminatorError> {
    let albedo = albedo.export_as(MapKind::Color)?;
    let normal = normal.export_as(MapKind::Normal)?;
    let emissive = emissive.export_as(MapKind::Emissive)?;
    if albedo.width != normal.width
        || albedo.height != normal.height
        || albedo.width != emissive.width
        || albedo.height != emissive.height
    {
        return Err(IlluminatorError::SizeMismatch(format!(
            "shade inputs must share dimensions: color {}x{}, normal {}x{}, emissive {}x{}",
            albedo.width,
            albedo.height,
            normal.width,
            normal.height,
            emissive.width,
            emissive.height
        )));
    }
    // Re-normalize defensively: a deserialized TestLight may carry
    // an unnormalized direction; a zero direction degrades to
    // straight-on (documented preview behaviour, not data loss).
    let l = light.direction;
    let llen = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
    let dir = if llen.is_finite() && llen > 1e-6 {
        [l[0] / llen, l[1] / llen, l[2] / llen]
    } else {
        [0.0, 0.0, 1.0]
    };
    let decode = |b: u8| b as f32 / 255.0 * 2.0 - 1.0;
    let mut pixels = Vec::with_capacity(albedo.pixels.len());
    for i in 0..albedo.pixels.len() {
        let n = [
            decode(normal.pixels[i][0]),
            decode(normal.pixels[i][1]),
            decode(normal.pixels[i][2]),
        ];
        let nlen = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
        let dot =
            ((n[0] / nlen) * dir[0] + (n[1] / nlen) * dir[1] + (n[2] / nlen) * dir[2]).max(0.0);
        let mut out = [0u8; 4];
        for (c, out_c) in out.iter_mut().enumerate().take(3) {
            let alb = srgb_u8_to_linear(albedo.pixels[i][c]);
            let emi = emissive.pixels[i][c] as f32 / 255.0;
            let shaded =
                alb * (light.ambient + light.color[c] * dot) + emi * light.emissive_intensity;
            *out_c = linear_to_srgb_u8(shaded);
        }
        out[3] = albedo.pixels[i][3];
        pixels.push(out);
    }
    RgbaMap::new(
        MapKind::Color,
        MapSpace::Srgb,
        albedo.width,
        albedo.height,
        pixels,
    )
}

/// Gate for applying illuminated maps onto a destination: a
/// destination without a material is the declared TASK-774 limit
/// (typed [`IlluminatorError::DestinationWithoutMaterial`]), so
/// adapters surface it instead of pretending to apply.
pub fn require_destination_material(
    destination: &str,
    has_material: bool,
) -> Result<(), IlluminatorError> {
    if has_material {
        Ok(())
    } else {
        Err(IlluminatorError::DestinationWithoutMaterial {
            destination: destination.to_string(),
        })
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Typed RGBA maps (color vs linear data discipline)
// ─────────────────────────────────────────────────────────────────────────

/// One typed RGBA map: pixel bytes plus the kind and colour space
/// the bytes belong to. Standard kinds enforce their space at
/// construction; export across kinds is refused (see
/// [`RgbaMap::export_as`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RgbaMap {
    /// Map kind (`color` / `normal` / `emissive` / `custom_<name>`).
    pub kind: MapKind,
    /// Declared colour space of the bytes.
    pub space: MapSpace,
    /// Map width in px.
    pub width: u32,
    /// Map height in px.
    pub height: u32,
    /// Row-major RGBA bytes, length `width*height`.
    pub pixels: Vec<[u8; 4]>,
}

impl RgbaMap {
    /// Build a typed map, rejecting zero sizes, length mismatches
    /// and (for the standard kinds) a space that contradicts the
    /// kind.
    pub fn new(
        kind: MapKind,
        space: MapSpace,
        width: u32,
        height: u32,
        pixels: Vec<[u8; 4]>,
    ) -> Result<Self, IlluminatorError> {
        if width == 0 || height == 0 {
            return Err(IlluminatorError::ZeroDimension { width, height });
        }
        if pixels.len() != (width * height) as usize {
            return Err(IlluminatorError::SizeMismatch(format!(
                "map is {}x{} but carries {} pixels",
                width,
                height,
                pixels.len()
            )));
        }
        let required = MapSpace::for_kind(&kind);
        let is_standard = matches!(kind, MapKind::Color | MapKind::Normal | MapKind::Emissive);
        if is_standard && space != required {
            return Err(IlluminatorError::SpaceMismatch {
                kind,
                expected: required,
                actual: space,
            });
        }
        Ok(Self {
            kind,
            space,
            width,
            height,
            pixels,
        })
    }

    /// Build a map with the kind's required space.
    pub fn with_required_space(
        kind: MapKind,
        width: u32,
        height: u32,
        pixels: Vec<[u8; 4]>,
    ) -> Result<Self, IlluminatorError> {
        let space = MapSpace::for_kind(&kind);
        Self::new(kind, space, width, height, pixels)
    }

    /// Export this map re-labelled as `target`. Only the identity
    /// export succeeds: a normal map exported as color (or the
    /// reverse, or any cross-kind relabel) is a typed
    /// [`IlluminatorError::MapKindMismatch`].
    pub fn export_as(&self, target: MapKind) -> Result<ExportedMap, IlluminatorError> {
        if target != self.kind {
            return Err(IlluminatorError::MapKindMismatch {
                expected: target,
                actual: self.kind.clone(),
            });
        }
        Ok(ExportedMap {
            kind: self.kind.clone(),
            space: self.space,
            width: self.width,
            height: self.height,
            pixels: self.pixels.clone(),
        })
    }
}

/// The result of a successful [`RgbaMap::export_as`]: bytes with
/// their (verified) kind and space, ready for a sheet composer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportedMap {
    /// Verified map kind.
    pub kind: MapKind,
    /// Verified colour space.
    pub space: MapSpace,
    /// Map width in px.
    pub width: u32,
    /// Map height in px.
    pub height: u32,
    /// Row-major RGBA bytes.
    pub pixels: Vec<[u8; 4]>,
}

// ─────────────────────────────────────────────────────────────────────────
// Emissive layer (linear paint)
// ─────────────────────────────────────────────────────────────────────────

/// Paintable emission layer: per-pixel **linear** RGB already
/// scaled by the paint intensity, plus a coverage alpha in
/// [0, 1] (0 = never painted). Exported bytes store the linear
/// values verbatim (see [`emissive_layer_to_map`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmissiveLayer {
    /// Layer width in px.
    pub width: u32,
    /// Layer height in px.
    pub height: u32,
    /// Row-major linear `[r, g, b, coverage]`, all finite.
    pub pixels: Vec<[f32; 4]>,
}

impl EmissiveLayer {
    /// A black, unpainted layer.
    pub fn new(width: u32, height: u32) -> Result<Self, IlluminatorError> {
        if width == 0 || height == 0 {
            return Err(IlluminatorError::ZeroDimension { width, height });
        }
        Ok(Self {
            width,
            height,
            pixels: vec![[0.0; 4]; (width * height) as usize],
        })
    }

    /// A layer from row-major linear pixels (validated).
    pub fn from_pixels(
        width: u32,
        height: u32,
        pixels: Vec<[f32; 4]>,
    ) -> Result<Self, IlluminatorError> {
        if width == 0 || height == 0 {
            return Err(IlluminatorError::ZeroDimension { width, height });
        }
        if pixels.len() != (width * height) as usize {
            return Err(IlluminatorError::SizeMismatch(format!(
                "emissive layer is {}x{} but carries {} pixels",
                width,
                height,
                pixels.len()
            )));
        }
        if let Some(bad) = pixels.iter().position(|p| p.iter().any(|v| !v.is_finite())) {
            return Err(IlluminatorError::InvalidArgument(format!(
                "emissive pixel at index {bad} is not finite"
            )));
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    /// Every pixel must be finite (guards hand-built layers).
    pub fn validate(&self) -> Result<(), IlluminatorError> {
        if self.width == 0 || self.height == 0 {
            return Err(IlluminatorError::ZeroDimension {
                width: self.width,
                height: self.height,
            });
        }
        if self.pixels.len() != (self.width * self.height) as usize {
            return Err(IlluminatorError::SizeMismatch(format!(
                "emissive layer is {}x{} but carries {} pixels",
                self.width,
                self.height,
                self.pixels.len()
            )));
        }
        if let Some(bad) = self
            .pixels
            .iter()
            .position(|p| p.iter().any(|v| !v.is_finite()))
        {
            return Err(IlluminatorError::InvalidArgument(format!(
                "emissive pixel at index {bad} is not finite"
            )));
        }
        Ok(())
    }
}

fn validate_emissive_dab(radius: u32, strength: f32) -> Result<(), IlluminatorError> {
    if radius == 0 {
        return Err(IlluminatorError::InvalidRadius(radius));
    }
    if !strength.is_finite() || !(0.0..=1.0).contains(&strength) {
        return Err(IlluminatorError::InvalidStrength(strength));
    }
    Ok(())
}

/// Paint one emissive dab: the sRGB `color` (channels 0..=1) is
/// converted to linear and scaled by `intensity` (finite, 0..=16],
/// then blended into the layer by `falloff * strength` under the
/// same cone/mask rules as height brushes.
pub fn paint_emissive(
    layer: &mut EmissiveLayer,
    center_x: i32,
    center_y: i32,
    radius: u32,
    color_srgb: [f32; 3],
    intensity: f32,
    strength: f32,
    mask: Option<&PixelMask>,
) -> Result<(), IlluminatorError> {
    layer.validate()?;
    validate_emissive_dab(radius, strength)?;
    if !intensity.is_finite() || intensity <= 0.0 || intensity > 16.0 {
        return Err(IlluminatorError::InvalidStrength(intensity));
    }
    if let Some(m) = mask {
        m.validate_for_field(layer.width, layer.height)?;
    }
    let target = [
        srgb_to_linear(color_srgb[0]) * intensity,
        srgb_to_linear(color_srgb[1]) * intensity,
        srgb_to_linear(color_srgb[2]) * intensity,
        1.0,
    ];
    blend_emissive(layer, center_x, center_y, radius, target, strength, mask)
}

/// Erase one emissive dab (blend toward black/transparent).
pub fn erase_emissive(
    layer: &mut EmissiveLayer,
    center_x: i32,
    center_y: i32,
    radius: u32,
    strength: f32,
    mask: Option<&PixelMask>,
) -> Result<(), IlluminatorError> {
    layer.validate()?;
    validate_emissive_dab(radius, strength)?;
    if let Some(m) = mask {
        m.validate_for_field(layer.width, layer.height)?;
    }
    blend_emissive(layer, center_x, center_y, radius, [0.0; 4], strength, mask)
}

fn blend_emissive(
    layer: &mut EmissiveLayer,
    center_x: i32,
    center_y: i32,
    radius: u32,
    target: [f32; 4],
    strength: f32,
    mask: Option<&PixelMask>,
) -> Result<(), IlluminatorError> {
    let r = radius as i32;
    let x0 = (center_x - r).max(0);
    let x1 = (center_x + r).min(layer.width as i32 - 1);
    let y0 = (center_y - r).max(0);
    let y1 = (center_y + r).min(layer.height as i32 - 1);
    if x0 > x1 || y0 > y1 {
        return Ok(());
    }
    for y in y0..=y1 {
        for x in x0..=x1 {
            if let Some(m) = mask {
                if !m.allows(x as u32, y as u32) {
                    continue;
                }
            }
            let dx = (x - center_x) as f32;
            let dy = (y - center_y) as f32;
            let fall = brush_falloff((dx * dx + dy * dy).sqrt(), radius);
            if fall <= 0.0 {
                continue;
            }
            let w = strength * fall;
            let idx = (y as u32 * layer.width + x as u32) as usize;
            for (cur, tgt) in layer.pixels[idx].iter_mut().zip(target.iter()) {
                *cur += (*tgt - *cur) * w;
            }
        }
    }
    Ok(())
}

/// Export the emissive layer as a typed
/// [`MapKind::Emissive`] **linear-data** map: bytes are the linear
/// values clamped to [0, 1] and scaled by 255 (Hdr intensities
/// above 1 clamp at export; the layer itself keeps them).
pub fn emissive_layer_to_map(layer: &EmissiveLayer) -> Result<RgbaMap, IlluminatorError> {
    layer.validate()?;
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let pixels = layer
        .pixels
        .iter()
        .map(|p| [byte(p[0]), byte(p[1]), byte(p[2]), byte(p[3])])
        .collect();
    RgbaMap::new(
        MapKind::Emissive,
        MapSpace::LinearData,
        layer.width,
        layer.height,
        pixels,
    )
}

// ─────────────────────────────────────────────────────────────────────────
// Document, commands and cursor undo log (C01 pattern)
// ─────────────────────────────────────────────────────────────────────────

/// The illuminator document: one height field, its emissive
/// companion layer (same dimensions), an optional working mask
/// and rectangular selection, and the revision counter optimistic
/// concurrency checks run against.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IlluminatorDocument {
    /// Format version ([`ILLUMINATOR_FORMAT_VERSION`]).
    #[serde(default = "default_doc_version")]
    pub version: u32,
    /// The linear height field being sculpted.
    pub height: HeightField,
    /// The linear emissive layer (dimensions = height field).
    pub emissive: EmissiveLayer,
    /// Working mask gating every paint operation, when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<PixelMask>,
    /// Stored rectangular selection (bevel source / UI state).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<RectSelection>,
    /// Revision: +1 per successfully applied top-level command.
    pub revision: u64,
}

fn default_doc_version() -> u32 {
    ILLUMINATOR_FORMAT_VERSION
}

impl IlluminatorDocument {
    /// A zeroed document (`width`×`height`, tile mode as given).
    pub fn new(width: u32, height: u32, tile: bool) -> Result<Self, IlluminatorError> {
        Ok(Self {
            version: ILLUMINATOR_DOCUMENT_VERSION_FALLBACK,
            height: HeightField::new(width, height, 0.0, tile)?,
            emissive: EmissiveLayer::new(width, height)?,
            mask: None,
            selection: None,
            revision: 0,
        })
    }

    /// Cross-field consistency: emissive dimensions, mask size and
    /// selection bounds all agree with the height field.
    pub fn validate(&self) -> Result<(), IlluminatorError> {
        self.height.validate()?;
        self.emissive.validate()?;
        if self.emissive.width != self.height.width || self.emissive.height != self.height.height {
            return Err(IlluminatorError::SizeMismatch(format!(
                "emissive layer is {}x{} but the height field is {}x{}",
                self.emissive.width, self.emissive.height, self.height.width, self.height.height
            )));
        }
        if let Some(m) = &self.mask {
            m.validate_for_field(self.height.width, self.height.height)?;
        }
        if let Some(sel) = &self.selection {
            sel.validate_in(self.height.width, self.height.height)?;
        }
        Ok(())
    }

    /// Current revision (0 for a fresh document).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The height field converted to a typed normal map.
    pub fn normal_map(&self, params: &NormalParams) -> Result<RgbaMap, IlluminatorError> {
        height_to_normal_map(&self.height, params)
    }

    /// The emissive layer exported as a typed linear-data map.
    pub fn emissive_map(&self) -> Result<RgbaMap, IlluminatorError> {
        emissive_layer_to_map(&self.emissive)
    }

    fn check_revision(&self, expected: Option<u64>) -> Result<(), IlluminatorError> {
        match expected {
            Some(e) if e != self.revision => Err(IlluminatorError::RevisionConflict {
                expected: e,
                actual: self.revision,
            }),
            _ => Ok(()),
        }
    }
}

/// Version stamped by [`IlluminatorDocument::new`].
const ILLUMINATOR_DOCUMENT_VERSION_FALLBACK: u32 = ILLUMINATOR_FORMAT_VERSION;

/// Typed mutating commands for an [`IlluminatorDocument`].
/// `#[serde(tag = "type")]` PascalCase names, mirroring the C01
/// composition surface. `SetState` is the mechanical inverse
/// carrier (full snapshot); inverses always carry
/// `expected_revision: None`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "PascalCase")]
pub enum IlluminatorCommand {
    /// One height brush dab (gated by the working mask).
    Brush {
        /// Dab parameters.
        stroke: BrushStroke,
        /// Optimistic gate: apply only at this revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_revision: Option<u64>,
    },
    /// Bevel/emboss relief from a selection.
    Bevel {
        /// Relief source region.
        selection: BevelSelection,
        /// Bevel vs emboss flavour.
        mode: BevelMode,
        /// Ramp width in px (≥ 1).
        bevel_width: u32,
        /// Interior plateau height delta (finite, non-zero).
        delta: f32,
        /// Optimistic gate.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_revision: Option<u64>,
    },
    /// One emissive paint dab (sRGB colour × intensity, stored linear).
    PaintEmissive {
        /// Centre x in px.
        center_x: i32,
        /// Centre y in px.
        center_y: i32,
        /// Footprint radius in px (≥ 1).
        radius: u32,
        /// Paint colour in sRGB channels 0..=1.
        color_srgb: [f32; 3],
        /// Emission intensity multiplier ((0, 16]).
        intensity: f32,
        /// Blend strength [0, 1] (times cone falloff).
        strength: f32,
        /// Optimistic gate.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_revision: Option<u64>,
    },
    /// One emissive erase dab.
    EraseEmissive {
        /// Centre x in px.
        center_x: i32,
        /// Centre y in px.
        center_y: i32,
        /// Footprint radius in px (≥ 1).
        radius: u32,
        /// Blend strength [0, 1].
        strength: f32,
        /// Optimistic gate.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_revision: Option<u64>,
    },
    /// Switch the height field's tile mode.
    SetTileMode {
        /// New tile flag.
        tile: bool,
        /// Optimistic gate.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_revision: Option<u64>,
    },
    /// Replace (or clear) the working mask.
    SetMask {
        /// New mask (`None` clears it).
        mask: Option<PixelMask>,
        /// Optimistic gate.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_revision: Option<u64>,
    },
    /// Replace (or clear) the stored selection.
    SetSelection {
        /// New selection (`None` clears it).
        selection: Option<RectSelection>,
        /// Optimistic gate.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_revision: Option<u64>,
    },
    /// Replace the whole paint state (inverse carrier).
    SetState {
        /// Replacement height field.
        height: HeightField,
        /// Replacement emissive layer.
        emissive: EmissiveLayer,
        /// Replacement working mask.
        mask: Option<PixelMask>,
        /// Replacement selection.
        selection: Option<RectSelection>,
        /// Optimistic gate.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_revision: Option<u64>,
    },
    /// Apply several commands as one revision step. Sub-commands
    /// must not carry `expected_revision`; on any sub-failure the
    /// applied prefix is rolled back and the revision restored.
    Batch {
        /// Gesture label.
        label: String,
        /// Sub-commands in apply order.
        commands: Vec<IlluminatorCommand>,
    },
}

fn expected_revision_of(cmd: &IlluminatorCommand) -> Option<u64> {
    match cmd {
        IlluminatorCommand::Brush {
            expected_revision, ..
        }
        | IlluminatorCommand::Bevel {
            expected_revision, ..
        }
        | IlluminatorCommand::PaintEmissive {
            expected_revision, ..
        }
        | IlluminatorCommand::EraseEmissive {
            expected_revision, ..
        }
        | IlluminatorCommand::SetTileMode {
            expected_revision, ..
        }
        | IlluminatorCommand::SetMask {
            expected_revision, ..
        }
        | IlluminatorCommand::SetSelection {
            expected_revision, ..
        }
        | IlluminatorCommand::SetState {
            expected_revision, ..
        } => *expected_revision,
        IlluminatorCommand::Batch { .. } => None,
    }
}

fn without_expected_revision(cmd: &IlluminatorCommand) -> IlluminatorCommand {
    match cmd {
        IlluminatorCommand::Brush { stroke, .. } => IlluminatorCommand::Brush {
            stroke: *stroke,
            expected_revision: None,
        },
        IlluminatorCommand::Bevel {
            selection,
            mode,
            bevel_width,
            delta,
            ..
        } => IlluminatorCommand::Bevel {
            selection: selection.clone(),
            mode: *mode,
            bevel_width: *bevel_width,
            delta: *delta,
            expected_revision: None,
        },
        IlluminatorCommand::PaintEmissive {
            center_x,
            center_y,
            radius,
            color_srgb,
            intensity,
            strength,
            ..
        } => IlluminatorCommand::PaintEmissive {
            center_x: *center_x,
            center_y: *center_y,
            radius: *radius,
            color_srgb: *color_srgb,
            intensity: *intensity,
            strength: *strength,
            expected_revision: None,
        },
        IlluminatorCommand::EraseEmissive {
            center_x,
            center_y,
            radius,
            strength,
            ..
        } => IlluminatorCommand::EraseEmissive {
            center_x: *center_x,
            center_y: *center_y,
            radius: *radius,
            strength: *strength,
            expected_revision: None,
        },
        IlluminatorCommand::SetTileMode { tile, .. } => IlluminatorCommand::SetTileMode {
            tile: *tile,
            expected_revision: None,
        },
        IlluminatorCommand::SetMask { mask, .. } => IlluminatorCommand::SetMask {
            mask: mask.clone(),
            expected_revision: None,
        },
        IlluminatorCommand::SetSelection { selection, .. } => IlluminatorCommand::SetSelection {
            selection: *selection,
            expected_revision: None,
        },
        IlluminatorCommand::SetState {
            height,
            emissive,
            mask,
            selection,
            ..
        } => IlluminatorCommand::SetState {
            height: height.clone(),
            emissive: emissive.clone(),
            mask: mask.clone(),
            selection: *selection,
            expected_revision: None,
        },
        IlluminatorCommand::Batch { label, commands } => IlluminatorCommand::Batch {
            label: label.clone(),
            commands: commands.iter().map(without_expected_revision).collect(),
        },
    }
}

/// Snapshot of the paint state (the inverse payload).
fn snapshot(doc: &IlluminatorDocument) -> IlluminatorCommand {
    IlluminatorCommand::SetState {
        height: doc.height.clone(),
        emissive: doc.emissive.clone(),
        mask: doc.mask.clone(),
        selection: doc.selection,
        expected_revision: None,
    }
}

/// Apply one sub-command without revision bookkeeping; the caller
/// owns rollback via the returned snapshot inverse.
fn apply_inner(
    doc: &mut IlluminatorDocument,
    cmd: &IlluminatorCommand,
) -> Result<(), IlluminatorError> {
    match cmd {
        IlluminatorCommand::Brush { stroke, .. } => {
            let mask = doc.mask.clone();
            apply_brush(&mut doc.height, stroke, mask.as_ref())
        }
        IlluminatorCommand::Bevel {
            selection,
            mode,
            bevel_width,
            delta,
            ..
        } => {
            let mask = doc.mask.clone();
            apply_bevel(
                &mut doc.height,
                selection,
                *mode,
                *bevel_width,
                *delta,
                mask.as_ref(),
            )
        }
        IlluminatorCommand::PaintEmissive {
            center_x,
            center_y,
            radius,
            color_srgb,
            intensity,
            strength,
            ..
        } => {
            let mask = doc.mask.clone();
            paint_emissive(
                &mut doc.emissive,
                *center_x,
                *center_y,
                *radius,
                *color_srgb,
                *intensity,
                *strength,
                mask.as_ref(),
            )
        }
        IlluminatorCommand::EraseEmissive {
            center_x,
            center_y,
            radius,
            strength,
            ..
        } => {
            let mask = doc.mask.clone();
            erase_emissive(
                &mut doc.emissive,
                *center_x,
                *center_y,
                *radius,
                *strength,
                mask.as_ref(),
            )
        }
        IlluminatorCommand::SetTileMode { tile, .. } => {
            doc.height.tile = *tile;
            Ok(())
        }
        IlluminatorCommand::SetMask { mask, .. } => {
            if let Some(m) = mask {
                m.validate_for_field(doc.height.width, doc.height.height)?;
            }
            doc.mask = mask.clone();
            Ok(())
        }
        IlluminatorCommand::SetSelection { selection, .. } => {
            if let Some(sel) = selection {
                sel.validate_in(doc.height.width, doc.height.height)?;
            }
            doc.selection = *selection;
            Ok(())
        }
        IlluminatorCommand::SetState {
            height,
            emissive,
            mask,
            selection,
            ..
        } => {
            // Validate the candidate as a whole document first.
            let candidate = IlluminatorDocument {
                version: doc.version,
                height: height.clone(),
                emissive: emissive.clone(),
                mask: mask.clone(),
                selection: *selection,
                revision: doc.revision,
            };
            candidate.validate()?;
            doc.height = height.clone();
            doc.emissive = emissive.clone();
            doc.mask = mask.clone();
            doc.selection = *selection;
            Ok(())
        }
        IlluminatorCommand::Batch { commands, .. } => {
            // Nested batches flatten into the parent's atomic step;
            // each nested level first snapshots so a failure inside
            // restores its own prefix before propagating.
            for sub in commands {
                let before = snapshot(doc);
                match apply_inner(doc, sub) {
                    Ok(()) => {}
                    Err(e) => {
                        let _ = apply_inner(doc, &before);
                        return Err(e);
                    }
                }
            }
            Ok(())
        }
    }
}

/// Apply a top-level [`IlluminatorCommand`] to `doc`, returning
/// the mechanical inverse (a state snapshot). The revision gate
/// and all validation run before mutation; a rejected apply
/// leaves the document **and revision** untouched.
pub fn apply_illuminator_command(
    doc: &mut IlluminatorDocument,
    cmd: &IlluminatorCommand,
) -> Result<IlluminatorCommand, IlluminatorError> {
    if let IlluminatorCommand::Batch { commands, .. } = cmd {
        for sub in commands {
            if expected_revision_of(sub).is_some() {
                // Recurse through nested batches (composition-style
                // structural check over the whole tree).
                fn nested_has_revision(c: &IlluminatorCommand) -> bool {
                    match c {
                        IlluminatorCommand::Batch { commands, .. } => commands
                            .iter()
                            .any(|s| expected_revision_of(s).is_some() || nested_has_revision(s)),
                        _ => expected_revision_of(c).is_some(),
                    }
                }
                if nested_has_revision(sub) {
                    return Err(IlluminatorError::InvalidArgument(
                        "batch sub-commands must not carry expected_revision".to_string(),
                    ));
                }
            }
        }
    }
    doc.check_revision(expected_revision_of(cmd))?;
    let inverse = snapshot(doc);
    match apply_inner(doc, cmd) {
        Ok(()) => {
            doc.revision += 1;
            Ok(inverse)
        }
        Err(e) => {
            // Roll back via the pre-state snapshot (apply_inner
            // already restores nested-batch prefixes; a single
            // command validates before mutating, so this is a
            // defensive structural guarantee).
            let _ = apply_inner(doc, &inverse);
            Err(e)
        }
    }
}

/// Callback trait mirroring the C01 composition seam.
pub trait IlluminatorApplyFn {
    /// Apply `cmd` to `doc`, returning the inverse command.
    fn apply(
        &self,
        doc: &mut IlluminatorDocument,
        cmd: &IlluminatorCommand,
    ) -> Result<IlluminatorCommand, IlluminatorError>;
}

/// Production apply callback: delegates to
/// [`apply_illuminator_command`].
#[derive(Debug, Default)]
pub struct IlluminatorProcessorApply;

impl IlluminatorApplyFn for IlluminatorProcessorApply {
    fn apply(
        &self,
        doc: &mut IlluminatorDocument,
        cmd: &IlluminatorCommand,
    ) -> Result<IlluminatorCommand, IlluminatorError> {
        apply_illuminator_command(doc, cmd)
    }
}

/// One history entry: forward command plus its captured inverse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IlluminatorLogEntry {
    /// Command that was applied.
    pub forward: IlluminatorCommand,
    /// Inverse that undoes it.
    pub inverse: IlluminatorCommand,
}

/// Cursor-based undo/redo history for [`IlluminatorDocument`],
/// mirroring `CompositionLog`: new commands after undo truncate
/// the redo branch; history is FIFO-capped. Undo/redo re-apply
/// captured commands verbatim, so paint state is restored exactly.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IlluminatorLog {
    entries: Vec<IlluminatorLogEntry>,
    cursor: isize,
    max_size: usize,
}

impl IlluminatorLog {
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

    /// Record a command that was just applied (truncates redo).
    pub fn record(&mut self, forward: &IlluminatorCommand, inverse: IlluminatorCommand) {
        if self.cursor < self.entries.len() as isize - 1 {
            let keep = (self.cursor + 1) as usize;
            self.entries.truncate(keep);
        }
        self.entries.push(IlluminatorLogEntry {
            forward: forward.clone(),
            inverse,
        });
        while self.entries.len() > self.max_size {
            self.entries.remove(0);
            self.cursor -= 1;
        }
        self.cursor = self.entries.len() as isize - 1;
    }

    /// Apply the inverse at the cursor and step back.
    pub fn undo(
        &mut self,
        doc: &mut IlluminatorDocument,
        apply: &dyn IlluminatorApplyFn,
    ) -> Result<(), IlluminatorError> {
        if !self.can_undo() {
            return Err(IlluminatorError::InvalidArgument(
                "nothing to undo".to_string(),
            ));
        }
        let entry = self.entries[self.cursor as usize].clone();
        apply.apply(doc, &entry.inverse)?;
        self.cursor -= 1;
        Ok(())
    }

    /// Re-apply the forward command after the cursor (recorded
    /// `expected_revision` stripped so redo never conflicts with
    /// its own undo).
    pub fn redo(
        &mut self,
        doc: &mut IlluminatorDocument,
        apply: &dyn IlluminatorApplyFn,
    ) -> Result<(), IlluminatorError> {
        if !self.can_redo() {
            return Err(IlluminatorError::InvalidArgument(
                "nothing to redo".to_string(),
            ));
        }
        self.cursor += 1;
        let entry = self.entries[self.cursor as usize].clone();
        apply.apply(doc, &without_expected_revision(&entry.forward))?;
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

    /// Reset the log to empty.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.cursor = -1;
    }
}
