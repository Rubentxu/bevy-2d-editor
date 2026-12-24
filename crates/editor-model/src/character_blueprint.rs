//! Procedural character blueprint (TASK-219, composable-studio C13).
//!
//! A character blueprint is a pure, seeded function — C10 rig
//! template + appearance parameters + seed — that emits a complete
//! [`RigStudioState`] (the C12 persisted aggregate, exactly, not a
//! parallel format): C10 skeleton with role-selected bones, a C06
//! slot rig whose appearance slots (body, torso garment, sleeves,
//! pants, headwear, accessory placeholder) carry `Region`
//! attachments triangulated from C03 primitives in bone-local
//! space, two skins (seeded variant + rotated alternate) whose
//! entry tints are the palette, a C07 skinned mesh built from the
//! outermost appearance pieces in rig space with C07 auto-weights,
//! and C11 idle + walk generators baked to editable C08 clips
//! (walk active). Applying a blueprint to a document is the C12
//! `Command::SetRigStudioState` write (undoable); the generated
//! state is then ordinary Studio state a human edits in place
//! (weights, curve keys, skin swaps) without regenerating.
//!
//! Determinism: same seed + parameters ⇒ identical state (serde
//! bytes). The seed drives palette and garment/headwear/accessory
//! selection only — bone ids, hierarchy and rest FK come from the
//! seed-independent C10 biped builder, so a variant never breaks
//! the rig. `build` scales piece widths (declared proportionality);
//! it never moves a bone.
//!
//! Appearance substitution without rig damage is the C06 skin
//! pattern: swapping an attachment id or tint in a skin entry (see
//! [`substitute_slot_attachment`]) leaves skeleton FK and every
//! bone/slot id untouched. The accessory slot
//! ([`ACCESSORY_SLOT_ID`]) is the stable placeholder: its catalog
//! carries vector variants today plus
//! [`ACCESSORY_RASTER_ATTACHMENT_ID`], a plain quad whose raster
//! contract is [`raster_placeholder_contract`] (texture id +
//! identity-local XY UVs — `MeshGeometry` has no UV channel yet;
//! real atlas UVs are C14's contract, declared NOT_RUN here).
//!
//! Only the biped template is characterized in this slice
//! (clothing layers are humanoid roles); other templates fail loud
//! with [`CharacterBlueprintError::UnsupportedTemplate`] instead of
//! emitting a half-dressed rig. Registration as the C09 native
//! generator `gen.character.biped` lives in `editor-application`;
//! GUI button, MCP/DSL/WebMCP surfaces are NOT_RUN (declared).

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::composition::RigAttachment;
use crate::document::{Color, SceneDocument, Vec2};
use crate::geometry::{CornerRadii, GeometryError, MeshGeometry, Path2D, Silhouette};
use crate::ids::StableId;
use crate::rig::{Bone, BoneRoleKind, RigError, Side, Skeleton, evaluate_fk};
use crate::rig_motion::{IdleParams, MotionError, MotionGenerator};
use crate::rig_studio::{RigStudioError, RigStudioState};
use crate::rig_templates::{RigTemplateError, RigTemplateKind, RigTemplateParams, validate_params};
use crate::skinning::{SkinnedMesh, SkinningError};
use crate::slots::{Attachment, AttachmentKind, Skin, SkinEntry, Slot, SlotError, SlotRig};

/// C09 native generator id for the biped character blueprint.
pub const CHARACTER_GENERATOR_ID: &str = "gen.character.biped";
/// C09 native dispatch key for the biped character blueprint.
pub const CHARACTER_NATIVE_ENTRY: &str = "character_biped";

/// Stable id of the substitutable accessory placeholder slot
/// (anchored on the left hand). Swapping its attachment by id —
/// vector variant today, raster placeholder per
/// [`raster_placeholder_contract`] — never touches the rig.
pub const ACCESSORY_SLOT_ID: &str = "slot_accessory";
/// Stable id of the headwear slot (hair / cap / bare by skin).
pub const HEADWEAR_SLOT_ID: &str = "slot_headwear";
/// Stable id of the torso garment slot (anchored on the chest).
pub const TORSO_GARMENT_SLOT_ID: &str = "slot_garment_torso";
/// Raster placeholder attachment id in the accessory catalog: a
/// plain quad whose texture binding is declared, not yet sampled.
pub const ACCESSORY_RASTER_ATTACHMENT_ID: &str = "att_accessory_raster_placeholder";
/// Texture id the raster placeholder will sample once C14 wires
/// atlas UVs into `MeshGeometry`. Declared contract only.
pub const ACCESSORY_RASTER_TEXTURE_ID: &str = "tex_accessory_placeholder";

/// Errors from blueprint parameter validation and generation.
/// Every variant is loud: a rejected blueprint emits no state.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum CharacterBlueprintError {
    /// The seed is mandatory (C09 seed contract): `None` never
    /// falls back to a clock or a fixed default.
    #[error("character blueprint seed is required")]
    MissingSeed,
    /// Only the biped template carries clothing layers today.
    #[error("character blueprint template '{}' is not supported (biped only)", .0.slug())]
    UnsupportedTemplate(RigTemplateKind),
    /// `build` (piece-width multiplier) is non-finite or outside
    /// the declared 0.5..=2.0 range.
    #[error("invalid character blueprint build: {0} (must be finite, 0.5..=2.0)")]
    InvalidBuild(f32),
    /// Palette override index outside the seeded palette table.
    #[error("invalid character blueprint palette index: {0} (must be < {PALETTE_COUNT})")]
    InvalidPaletteIndex(usize),
    /// A role bone the biped appearance anchoring needs is absent.
    #[error("character blueprint needs a {0} bone the skeleton does not have")]
    MissingRole(&'static str),
    /// A C03 primitive failed to triangulate into a region mesh.
    #[error("geometry: {0}")]
    Geometry(#[from] GeometryError),
    /// The C10 template parameters failed validation/generation.
    #[error("rig template: {0}")]
    RigTemplate(#[from] RigTemplateError),
    /// Skeleton FK evaluation failed (C04).
    #[error("rig: {0}")]
    Rig(#[from] RigError),
    /// The assembled slot rig failed C06 validation.
    #[error("slots: {0}")]
    Slot(#[from] SlotError),
    /// The appearance skinned mesh failed C07 validation.
    #[error("skinning: {0}")]
    Skinning(#[from] SkinningError),
    /// Motion baking (C11) or the assembled C08 clips failed.
    #[error("motion: {0}")]
    Motion(#[from] MotionError),
    /// The assembled studio state failed C12 validation.
    #[error("rig studio: {0}")]
    RigStudio(#[from] RigStudioError),
    /// A substitution names a slot/attachment the state lacks.
    #[error("invalid character blueprint edit: {0}")]
    Invalid(String),
}

/// Appearance parameters for [`generate_character_blueprint`]:
/// the C10 template parameters plus the seeded appearance knobs.
/// The seed itself is explicit (`Option` so a missing seed is a
/// typed error, never a silent default).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CharacterBlueprintParams {
    /// Rig template (biped only today; see module docs).
    pub template: RigTemplateKind,
    /// Proportional rig parameters (C10), e.g. total `size`.
    pub rig_params: RigTemplateParams,
    /// Mandatory generation seed, driving palette + garment
    /// selection deterministically.
    pub seed: Option<u64>,
    /// Piece-width multiplier for body and garment geometry
    /// (finite, 0.5..=2.0; bones never move). `1.0` = baseline.
    pub build: f32,
    /// Palette override; `None` lets the seed pick the palette.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<usize>,
}

impl Default for CharacterBlueprintParams {
    fn default() -> Self {
        Self {
            template: RigTemplateKind::Biped,
            rig_params: RigTemplateKind::Biped.default_params(),
            seed: None,
            build: 1.0,
            palette: None,
        }
    }
}

impl CharacterBlueprintParams {
    /// Baseline biped params at the model default size carrying
    /// `seed` (palette and garments seeded, build 1.0).
    pub fn biped(seed: u64) -> Self {
        Self {
            seed: Some(seed),
            ..Self::default()
        }
    }
}

/// One seeded palette: sRGB tints applied through skin entries
/// (skin = bare body, hair, top garment, sleeves, pants, shoes,
/// accent = cap/accessory/jewelry pieces).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlueprintPalette {
    /// Bare-body tint.
    pub skin: Color,
    /// Hair tint.
    pub hair: Color,
    /// Torso garment tint.
    pub top: Color,
    /// Sleeve tint.
    pub sleeve: Color,
    /// Pants / pelvis tint.
    pub pants: Color,
    /// Foot (shoe) tint.
    pub shoes: Color,
    /// Cap / accessory accent tint.
    pub accent: Color,
}

/// Number of palettes in the seeded table ([`palette_at`]).
pub const PALETTE_COUNT: usize = 6;

const fn srgb(r: f32, g: f32, b: f32) -> Color {
    Color { r, g, b, a: 1.0 }
}

/// The seeded palette at `index` (0-based, `< PALETTE_COUNT`):
/// index-stable (generator candidates and tests name palettes by
/// index; append, never reorder). Panics out of range like slice
/// indexing — callers validate through
/// [`CharacterBlueprintError::InvalidPaletteIndex`] first.
pub fn palette_at(index: usize) -> BlueprintPalette {
    const TABLE: [BlueprintPalette; PALETTE_COUNT] = [
        BlueprintPalette {
            skin: srgb(0.96, 0.80, 0.66),
            hair: srgb(0.25, 0.16, 0.10),
            top: srgb(0.75, 0.25, 0.22),
            sleeve: srgb(0.62, 0.20, 0.18),
            pants: srgb(0.20, 0.28, 0.45),
            shoes: srgb(0.30, 0.20, 0.14),
            accent: srgb(0.90, 0.75, 0.30),
        },
        BlueprintPalette {
            skin: srgb(0.80, 0.58, 0.42),
            hair: srgb(0.10, 0.08, 0.07),
            top: srgb(0.20, 0.45, 0.35),
            sleeve: srgb(0.17, 0.38, 0.29),
            pants: srgb(0.35, 0.25, 0.18),
            shoes: srgb(0.22, 0.16, 0.12),
            accent: srgb(0.88, 0.88, 0.88),
        },
        BlueprintPalette {
            skin: srgb(0.55, 0.38, 0.26),
            hair: srgb(0.05, 0.05, 0.05),
            top: srgb(0.30, 0.30, 0.55),
            sleeve: srgb(0.25, 0.25, 0.46),
            pants: srgb(0.15, 0.15, 0.18),
            shoes: srgb(0.12, 0.12, 0.12),
            accent: srgb(0.95, 0.60, 0.25),
        },
        BlueprintPalette {
            skin: srgb(0.98, 0.85, 0.72),
            hair: srgb(0.85, 0.65, 0.30),
            top: srgb(0.45, 0.55, 0.75),
            sleeve: srgb(0.38, 0.46, 0.63),
            pants: srgb(0.55, 0.45, 0.30),
            shoes: srgb(0.45, 0.32, 0.20),
            accent: srgb(0.80, 0.30, 0.30),
        },
        BlueprintPalette {
            skin: srgb(0.70, 0.50, 0.38),
            hair: srgb(0.45, 0.25, 0.15),
            top: srgb(0.25, 0.25, 0.25),
            sleeve: srgb(0.21, 0.21, 0.21),
            pants: srgb(0.40, 0.35, 0.30),
            shoes: srgb(0.18, 0.14, 0.11),
            accent: srgb(0.40, 0.80, 0.60),
        },
        BlueprintPalette {
            skin: srgb(0.88, 0.68, 0.52),
            hair: srgb(0.60, 0.35, 0.20),
            top: srgb(0.70, 0.55, 0.25),
            sleeve: srgb(0.58, 0.45, 0.20),
            pants: srgb(0.30, 0.40, 0.30),
            shoes: srgb(0.25, 0.18, 0.13),
            accent: srgb(0.60, 0.35, 0.70),
        },
    ];
    TABLE[index]
}

/// Deterministic SplitMix64 stream for appearance draws. Local to
/// this module so the draw order is a declared contract: palette
/// (unless overridden), torso style, sleeve style, pants style,
/// headwear style, accessory style — fixed order, fixed ranges.
struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed ^ 0xC13B_1A2Bu64.wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

/// Seeded garment selections (indexes are the RNG draw ranges;
/// `name()` is the stable attachment-id suffix).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TorsoStyle {
    Vest,
    Tunic,
    Robe,
}

impl TorsoStyle {
    fn from_index(i: usize) -> Self {
        match i % 3 {
            0 => Self::Vest,
            1 => Self::Tunic,
            _ => Self::Robe,
        }
    }
    fn rotated(self) -> Self {
        Self::from_index(self as usize + 1)
    }
    fn name(self) -> &'static str {
        match self {
            Self::Vest => "vest",
            Self::Tunic => "tunic",
            Self::Robe => "robe",
        }
    }
    fn attachment(self) -> StableId {
        StableId::new(format!("att_garment_torso_{}", self.name()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SleeveStyle {
    Bare,
    Short,
    Long,
}

impl SleeveStyle {
    fn from_index(i: usize) -> Self {
        match i % 3 {
            0 => Self::Bare,
            1 => Self::Short,
            _ => Self::Long,
        }
    }
    fn rotated(self) -> Self {
        Self::from_index(self as usize + 1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PantsStyle {
    Long,
    Cropped,
    Shorts,
}

impl PantsStyle {
    fn from_index(i: usize) -> Self {
        match i % 3 {
            0 => Self::Long,
            1 => Self::Cropped,
            _ => Self::Shorts,
        }
    }
    fn rotated(self) -> Self {
        Self::from_index(self as usize + 1)
    }
    fn name(self) -> &'static str {
        match self {
            Self::Long => "long",
            Self::Cropped => "cropped",
            Self::Shorts => "shorts",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeadwearStyle {
    Hair,
    Cap,
    Bare,
}

impl HeadwearStyle {
    fn from_index(i: usize) -> Self {
        match i % 3 {
            0 => Self::Hair,
            1 => Self::Cap,
            _ => Self::Bare,
        }
    }
    fn rotated(self) -> Self {
        Self::from_index(self as usize + 1)
    }
    fn attachment(self) -> Option<StableId> {
        match self {
            Self::Hair => Some(StableId::new("att_headwear_hair")),
            Self::Cap => Some(StableId::new("att_headwear_cap")),
            Self::Bare => None,
        }
    }
}

/// Accessory catalog variants (index 3 is the raster placeholder
/// slot occupant's raw style pick before skin alternates rotate).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AccessoryStyle {
    Satchel,
    Tool,
    Charm,
}

impl AccessoryStyle {
    fn from_index(i: usize) -> Self {
        match i % 3 {
            0 => Self::Satchel,
            1 => Self::Tool,
            _ => Self::Charm,
        }
    }
    fn rotated(self) -> Self {
        Self::from_index(self as usize + 1)
    }
    fn attachment(self) -> StableId {
        StableId::new(match self {
            Self::Satchel => "att_accessory_satchel",
            Self::Tool => "att_accessory_tool",
            Self::Charm => "att_accessory_charm",
        })
    }
}

/// The seeded appearance choice for one skin: palette + styles.
#[derive(Debug, Clone, Copy, PartialEq)]
struct AppearanceChoice {
    palette_index: usize,
    torso: TorsoStyle,
    sleeve: SleeveStyle,
    pants: PantsStyle,
    headwear: HeadwearStyle,
    accessory: AccessoryStyle,
}

impl AppearanceChoice {
    /// The alternate skin's choice: every style rotated by one and
    /// the palette shifted by three (never the same palette), so
    /// skin B is always a visibly different variant of the rig.
    fn alternate(self) -> Self {
        Self {
            palette_index: (self.palette_index + 3) % PALETTE_COUNT,
            torso: self.torso.rotated(),
            sleeve: self.sleeve.rotated(),
            pants: self.pants.rotated(),
            headwear: self.headwear.rotated(),
            accessory: self.accessory.rotated(),
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// C03 primitive pieces (bone-local attachment geometry)
// ─────────────────────────────────────────────────────────────────────────

fn mesh_from_path(path: &Path2D, tolerance: f32) -> Result<MeshGeometry, CharacterBlueprintError> {
    Ok(Silhouette::from_path(path, tolerance)?.triangulate()?)
}

/// Rounded rect centered at `center` (C03), corner radius a
/// fraction of the smaller side so tiny pieces stay valid.
fn rounded_mesh(
    center: Vec2,
    size: Vec2,
    tolerance: f32,
) -> Result<MeshGeometry, CharacterBlueprintError> {
    let radius = size.x.abs().min(size.y.abs()) * 0.35;
    let origin = Vec2::new(center.x - size.x * 0.5, center.y - size.y * 0.5);
    mesh_from_path(
        &Path2D::rounded_rect(origin, size, CornerRadii::uniform(radius)),
        tolerance,
    )
}

fn ellipse_mesh(
    center: Vec2,
    radii: Vec2,
    tolerance: f32,
) -> Result<MeshGeometry, CharacterBlueprintError> {
    mesh_from_path(&Path2D::ellipse(center, radii), tolerance)
}

/// Bind-pose world origin of `bone` (its pivot under rest FK).
fn bone_origin(
    world: &std::collections::BTreeMap<StableId, crate::geometry::Affine2D>,
    bone: &Bone,
) -> Vec2 {
    world[&bone.id].apply(Vec2::new(bone.rest.pivot.x, bone.rest.pivot.y))
}

/// Distance from `bone`'s origin to its parent's (torso spans).
fn dist_to_parent(
    skeleton: &Skeleton,
    world: &std::collections::BTreeMap<StableId, crate::geometry::Affine2D>,
    bone: &Bone,
) -> f32 {
    let Some(parent_id) = &bone.parent else {
        return 0.0;
    };
    let Some(parent) = skeleton.bone(parent_id) else {
        return 0.0;
    };
    let (a, b) = (bone_origin(world, bone), bone_origin(world, parent));
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

/// Distance from `bone`'s origin to its first child's (limb spans
/// run along local +x toward the child joint).
fn dist_to_first_child(
    skeleton: &Skeleton,
    world: &std::collections::BTreeMap<StableId, crate::geometry::Affine2D>,
    bone: &Bone,
) -> f32 {
    let Some(child) = skeleton.children_of(&bone.id).into_iter().next() else {
        return 0.0;
    };
    let (a, b) = (bone_origin(world, bone), bone_origin(world, child));
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

/// Bare-body piece for one bone, in that bone's local frame.
/// Torso/neck/head frames are y-up (length along −y/+y); limb
/// frames are rotated so the bone runs along +x (C10 biped).
/// `h` is the rig `size`, `build` the width multiplier.
fn body_piece(
    skeleton: &Skeleton,
    world: &std::collections::BTreeMap<StableId, crate::geometry::Affine2D>,
    bone: &Bone,
    h: f32,
    build: f32,
    tolerance: f32,
) -> Result<MeshGeometry, CharacterBlueprintError> {
    use BoneRoleKind as R;
    let along = |len: f32, width: f32| {
        rounded_mesh(
            Vec2::new(len * 0.5, 0.0),
            Vec2::new(len * 1.06, width * build),
            tolerance,
        )
    };
    match bone.role {
        R::Root => rounded_mesh(
            Vec2::new(0.0, -0.035 * h),
            Vec2::new(0.20 * h * build, 0.15 * h),
            tolerance,
        ),
        R::Spine | R::Chest => {
            let len = dist_to_parent(skeleton, world, bone);
            rounded_mesh(
                Vec2::new(0.0, -len * 0.5 + 0.008 * h),
                Vec2::new(0.205 * h * build, len * 1.08),
                tolerance,
            )
        }
        R::Neck => rounded_mesh(
            Vec2::new(0.0, 0.030 * h),
            Vec2::new(0.055 * h * build, 0.080 * h),
            tolerance,
        ),
        R::Head => ellipse_mesh(
            Vec2::new(0.0, 0.060 * h),
            Vec2::new(0.071 * h, 0.067 * h),
            tolerance,
        ),
        R::UpperArm => along(dist_to_first_child(skeleton, world, bone), 0.064 * h),
        R::Forearm => along(dist_to_first_child(skeleton, world, bone), 0.056 * h),
        R::Thigh => along(dist_to_first_child(skeleton, world, bone), 0.092 * h),
        R::Shin => along(dist_to_first_child(skeleton, world, bone), 0.070 * h),
        R::Hand => rounded_mesh(
            Vec2::new(0.052 * h, 0.0),
            Vec2::new(0.125 * h, 0.050 * h * build),
            tolerance,
        ),
        // Foot frame: +x runs down the shin, +y points forward
        // (toe direction) after the −90° biped leg rotation.
        R::Foot => rounded_mesh(
            Vec2::new(0.012 * h, 0.030 * h),
            Vec2::new(0.058 * h, 0.118 * h),
            tolerance,
        ),
        _ => Err(CharacterBlueprintError::MissingRole(
            "characterized body role",
        )),
    }
}

/// Torso garment piece in chest-local space (y-up; `torso_len` is
/// the chest-to-parent span). Styles differ in width and hem:
/// vest cropped mid-torso, tunic past the waist, robe to mid-thigh.
fn torso_garment_piece(
    style: TorsoStyle,
    torso_len: f32,
    h: f32,
    build: f32,
    tolerance: f32,
) -> Result<MeshGeometry, CharacterBlueprintError> {
    let (width, top, bottom) = match style {
        TorsoStyle::Vest => (0.235 * h, 0.040 * h, -(torso_len * 0.45)),
        TorsoStyle::Tunic => (0.265 * h, 0.055 * h, -(torso_len + 0.085 * h)),
        TorsoStyle::Robe => (0.295 * h, 0.060 * h, -(torso_len + 0.170 * h)),
    };
    rounded_mesh(
        Vec2::new(0.0, (top + bottom) * 0.5),
        Vec2::new(width * build, top - bottom),
        tolerance,
    )
}

/// Sleeve piece along a limb bone frame (+x toward the child).
fn sleeve_piece(
    forearm: bool,
    len: f32,
    h: f32,
    build: f32,
    tolerance: f32,
) -> Result<MeshGeometry, CharacterBlueprintError> {
    let (center_frac, width) = if forearm {
        (0.52, 0.074 * h)
    } else {
        (0.52, 0.082 * h)
    };
    rounded_mesh(
        Vec2::new(len * center_frac, 0.0),
        Vec2::new(len * 1.08, width * build),
        tolerance,
    )
}

/// Short sleeve: covers the proximal part of the upper arm only.
fn sleeve_short_piece(
    len: f32,
    h: f32,
    build: f32,
    tolerance: f32,
) -> Result<MeshGeometry, CharacterBlueprintError> {
    rounded_mesh(
        Vec2::new(len * 0.30, 0.0),
        Vec2::new(len * 0.62, 0.088 * h * build),
        tolerance,
    )
}

/// Pants piece along a leg bone frame (+x toward the child).
fn pants_piece(
    shin: bool,
    partial: Option<f32>,
    len: f32,
    h: f32,
    build: f32,
    tolerance: f32,
) -> Result<MeshGeometry, CharacterBlueprintError> {
    let width = if shin { 0.090 * h } else { 0.112 * h };
    let (center, span) = match partial {
        None => (len * 0.52, len * 1.08),
        Some(frac) => (len * frac * 0.5, len * frac * 1.05),
    };
    rounded_mesh(
        Vec2::new(center, 0.0),
        Vec2::new(span, width * build),
        tolerance,
    )
}

fn region_attachment(id: StableId, name: &str, mesh: MeshGeometry) -> Attachment {
    Attachment::new(
        id,
        name.to_string(),
        AttachmentKind::Region { mesh },
        RigAttachment::default(),
    )
}

/// Role bone lookup that fails loud (appearance anchors are
/// role-selected, never id-hardcoded).
fn role_bone<'a>(
    skeleton: &'a Skeleton,
    role: BoneRoleKind,
    side: Side,
    what: &'static str,
) -> Result<&'a Bone, CharacterBlueprintError> {
    skeleton
        .bone_by_role_side_limb(role, side, 0)
        .ok_or(CharacterBlueprintError::MissingRole(what))
}

fn side_suffix(side: Side) -> &'static str {
    match side {
        Side::Left => "left",
        Side::Right => "right",
        Side::Center => "center",
    }
}

fn body_slot_id(bone: &Bone) -> StableId {
    StableId::new(format!("slot_body_{}", bone.id.as_str()))
}

fn body_attachment_id(bone: &Bone) -> StableId {
    StableId::new(format!("att_body_{}", bone.id.as_str()))
}

/// Garment slot ids (stable; skins name these, never positions).
fn pants_slot_id(part: &str, side: Side) -> StableId {
    StableId::new(format!("slot_garment_pants_{part}_{}", side_suffix(side)))
}

fn sleeve_slot_id(part: &str, side: Side) -> StableId {
    StableId::new(format!("slot_garment_sleeve_{part}_{}", side_suffix(side)))
}

/// Build the C06 appearance slot rig: body slots on every bone,
/// garment layers in separate slots (pants < torso garment <
/// sleeves < headwear < accessory in draw order), and the full
/// attachment catalog (body pieces, every garment variant,
/// headwear, accessory variants incl. the raster placeholder).
/// Also returns the choice-A outermost pieces (bone id + local
/// mesh) the skinned mesh is merged from. Skins are added by
/// [`build_skin_set`] so this stays a pure geometry/slot pass.
#[allow(clippy::too_many_arguments)]
fn build_appearance_rig(
    skeleton: &Skeleton,
    world: &std::collections::BTreeMap<StableId, crate::geometry::Affine2D>,
    h: f32,
    build: f32,
    choice: AppearanceChoice,
) -> Result<(SlotRig, Vec<(StableId, MeshGeometry)>), CharacterBlueprintError> {
    let tolerance = (h * 0.003).max(1e-3);
    let white = Color::new(1.0, 1.0, 1.0, 1.0);
    let mut rig = SlotRig::new(format!("{}_appearance", skeleton.name));
    let mut order = 10i32;
    let next_order = |order: &mut i32| {
        let v = *order;
        *order += 10;
        v
    };

    // Body slots + attachments, one per bone in authoring order.
    let mut body_pieces: Vec<(StableId, MeshGeometry)> = Vec::new();
    for bone in &skeleton.bones {
        rig.add_slot(Slot::new(
            body_slot_id(bone),
            format!("Body {}", bone.name),
            bone.id.clone(),
            next_order(&mut order),
            white,
        ))?;
        let mesh = body_piece(skeleton, world, bone, h, build, tolerance)?;
        body_pieces.push((bone.id.clone(), mesh.clone()));
        rig.add_attachment(region_attachment(
            body_attachment_id(bone),
            &format!("body_{}", bone.id.as_str()),
            mesh,
        ))?;
    }

    // Anchors and spans (role-selected; left lengths serve the
    // shared symmetric attachments, per the C10 mirror contract).
    let chest = role_bone(skeleton, BoneRoleKind::Chest, Side::Center, "Chest")?;
    let head = role_bone(skeleton, BoneRoleKind::Head, Side::Center, "Head")?;
    let hand_left = role_bone(skeleton, BoneRoleKind::Hand, Side::Left, "Hand (left)")?;
    let upper_len = |side| {
        Ok::<f32, CharacterBlueprintError>(dist_to_first_child(
            skeleton,
            world,
            role_bone(skeleton, BoneRoleKind::UpperArm, side, "UpperArm")?,
        ))
    };
    let forearm_len = dist_to_first_child(
        skeleton,
        world,
        role_bone(skeleton, BoneRoleKind::Forearm, Side::Left, "Forearm")?,
    );
    let thigh_len = dist_to_first_child(
        skeleton,
        world,
        role_bone(skeleton, BoneRoleKind::Thigh, Side::Left, "Thigh")?,
    );
    let shin_len = dist_to_first_child(
        skeleton,
        world,
        role_bone(skeleton, BoneRoleKind::Shin, Side::Left, "Shin")?,
    );
    let torso_len = dist_to_parent(skeleton, world, chest);
    let upper_len_left = upper_len(Side::Left)?;

    // Pants slots (thigh, then shin, per side).
    for side in [Side::Left, Side::Right] {
        for (part, role) in [("thigh", BoneRoleKind::Thigh), ("shin", BoneRoleKind::Shin)] {
            let bone = role_bone(skeleton, role, side, "leg")?;
            rig.add_slot(Slot::new(
                pants_slot_id(part, side),
                format!("Pants {part} {}", side_suffix(side)),
                bone.id.clone(),
                next_order(&mut order),
                white,
            ))?;
        }
    }
    // Torso garment slot.
    rig.add_slot(Slot::new(
        StableId::new(TORSO_GARMENT_SLOT_ID),
        "Garment torso",
        chest.id.clone(),
        next_order(&mut order),
        white,
    ))?;
    // Sleeve slots.
    for side in [Side::Left, Side::Right] {
        for (part, role) in [
            ("upper_arm", BoneRoleKind::UpperArm),
            ("forearm", BoneRoleKind::Forearm),
        ] {
            let bone = role_bone(skeleton, role, side, "arm")?;
            rig.add_slot(Slot::new(
                sleeve_slot_id(part, side),
                format!("Sleeve {part} {}", side_suffix(side)),
                bone.id.clone(),
                next_order(&mut order),
                white,
            ))?;
        }
    }
    // Headwear + accessory placeholder slots.
    rig.add_slot(Slot::new(
        StableId::new(HEADWEAR_SLOT_ID),
        "Headwear",
        head.id.clone(),
        next_order(&mut order),
        white,
    ))?;
    rig.add_slot(Slot::new(
        StableId::new(ACCESSORY_SLOT_ID),
        "Accessory",
        hand_left.id.clone(),
        next_order(&mut order),
        white,
    ))?;

    // Garment + headwear + accessory catalog (all variants, so
    // either skin — and later substitution — finds its piece).
    for style in [TorsoStyle::Vest, TorsoStyle::Tunic, TorsoStyle::Robe] {
        rig.add_attachment(region_attachment(
            style.attachment(),
            &format!("garment_torso_{}", style.name()),
            torso_garment_piece(style, torso_len, h, build, tolerance)?,
        ))?;
    }
    rig.add_attachment(region_attachment(
        StableId::new("att_garment_sleeve_short"),
        "sleeve_short",
        sleeve_short_piece(upper_len_left, h, build, tolerance)?,
    ))?;
    rig.add_attachment(region_attachment(
        StableId::new("att_garment_sleeve_long_upper"),
        "sleeve_long_upper",
        sleeve_piece(false, upper_len_left, h, build, tolerance)?,
    ))?;
    rig.add_attachment(region_attachment(
        StableId::new("att_garment_sleeve_long_forearm"),
        "sleeve_long_forearm",
        sleeve_piece(true, forearm_len, h, build, tolerance)?,
    ))?;
    rig.add_attachment(region_attachment(
        StableId::new("att_garment_pants_thigh_long"),
        "pants_thigh_long",
        pants_piece(false, None, thigh_len, h, build, tolerance)?,
    ))?;
    rig.add_attachment(region_attachment(
        StableId::new("att_garment_pants_thigh_shorts"),
        "pants_thigh_shorts",
        pants_piece(false, Some(0.55), thigh_len, h, build, tolerance)?,
    ))?;
    rig.add_attachment(region_attachment(
        StableId::new("att_garment_pants_shin_long"),
        "pants_shin_long",
        pants_piece(true, None, shin_len, h, build, tolerance)?,
    ))?;
    rig.add_attachment(region_attachment(
        StableId::new("att_garment_pants_shin_cropped"),
        "pants_shin_cropped",
        pants_piece(true, Some(0.50), shin_len, h, build, tolerance)?,
    ))?;
    let hair_mesh = ellipse_mesh(
        Vec2::new(0.0, 0.096 * h),
        Vec2::new(0.079 * h, 0.052 * h),
        tolerance,
    )?;
    let cap_mesh = rounded_mesh(
        Vec2::new(0.0, 0.104 * h),
        Vec2::new(0.165 * h, 0.080 * h),
        tolerance,
    )?;
    rig.add_attachment(region_attachment(
        StableId::new("att_headwear_hair"),
        "headwear_hair",
        hair_mesh,
    ))?;
    rig.add_attachment(region_attachment(
        StableId::new("att_headwear_cap"),
        "headwear_cap",
        cap_mesh,
    ))?;
    rig.add_attachment(region_attachment(
        StableId::new("att_accessory_satchel"),
        "accessory_satchel",
        rounded_mesh(
            Vec2::new(0.07 * h, 0.055 * h),
            Vec2::new(0.09 * h, 0.10 * h),
            tolerance,
        )?,
    ))?;
    rig.add_attachment(region_attachment(
        StableId::new("att_accessory_tool"),
        "accessory_tool",
        rounded_mesh(
            Vec2::new(0.10 * h, 0.0),
            Vec2::new(0.16 * h, 0.035 * h),
            tolerance,
        )?,
    ))?;
    rig.add_attachment(region_attachment(
        StableId::new("att_accessory_charm"),
        "accessory_charm",
        ellipse_mesh(
            Vec2::new(0.06 * h, 0.045 * h),
            Vec2::new(0.035 * h, 0.045 * h),
            tolerance,
        )?,
    ))?;
    // Raster placeholder quad: plain rect (identity-UV contract,
    // see raster_placeholder_contract); deliberately unrounded so
    // it reads as a declared stand-in, not finished art.
    rig.add_attachment(region_attachment(
        StableId::new(ACCESSORY_RASTER_ATTACHMENT_ID),
        "accessory_raster_placeholder",
        mesh_from_path(
            &Path2D::rect_centered(Vec2::new(0.06 * h, 0.05 * h), Vec2::new(0.09 * h, 0.09 * h)),
            tolerance,
        )?,
    ))?;

    // Outermost pieces for the skinned merge (choice A).
    let mut pieces = body_pieces;
    let torso_mesh = torso_garment_piece(choice.torso, torso_len, h, build, tolerance)?;
    pieces.push((chest.id.clone(), torso_mesh));
    match choice.sleeve {
        SleeveStyle::Bare => {}
        SleeveStyle::Short => {
            for side in [Side::Left, Side::Right] {
                let b = role_bone(skeleton, BoneRoleKind::UpperArm, side, "UpperArm")?;
                pieces.push((
                    b.id.clone(),
                    sleeve_short_piece(upper_len_left, h, build, tolerance)?,
                ));
            }
        }
        SleeveStyle::Long => {
            for side in [Side::Left, Side::Right] {
                let up = role_bone(skeleton, BoneRoleKind::UpperArm, side, "UpperArm")?;
                let fo = role_bone(skeleton, BoneRoleKind::Forearm, side, "Forearm")?;
                pieces.push((
                    up.id.clone(),
                    sleeve_piece(false, upper_len_left, h, build, tolerance)?,
                ));
                pieces.push((
                    fo.id.clone(),
                    sleeve_piece(true, forearm_len, h, build, tolerance)?,
                ));
            }
        }
    }
    match choice.pants {
        PantsStyle::Shorts => {
            for side in [Side::Left, Side::Right] {
                let th = role_bone(skeleton, BoneRoleKind::Thigh, side, "Thigh")?;
                pieces.push((
                    th.id.clone(),
                    pants_piece(false, Some(0.55), thigh_len, h, build, tolerance)?,
                ));
            }
        }
        PantsStyle::Cropped => {
            for side in [Side::Left, Side::Right] {
                let th = role_bone(skeleton, BoneRoleKind::Thigh, side, "Thigh")?;
                let sh = role_bone(skeleton, BoneRoleKind::Shin, side, "Shin")?;
                pieces.push((
                    th.id.clone(),
                    pants_piece(false, None, thigh_len, h, build, tolerance)?,
                ));
                pieces.push((
                    sh.id.clone(),
                    pants_piece(true, Some(0.50), shin_len, h, build, tolerance)?,
                ));
            }
        }
        PantsStyle::Long => {
            for side in [Side::Left, Side::Right] {
                let th = role_bone(skeleton, BoneRoleKind::Thigh, side, "Thigh")?;
                let sh = role_bone(skeleton, BoneRoleKind::Shin, side, "Shin")?;
                pieces.push((
                    th.id.clone(),
                    pants_piece(false, None, thigh_len, h, build, tolerance)?,
                ));
                pieces.push((
                    sh.id.clone(),
                    pants_piece(true, None, shin_len, h, build, tolerance)?,
                ));
            }
        }
    }
    match choice.headwear {
        HeadwearStyle::Hair => {
            pieces.push((
                head.id.clone(),
                ellipse_mesh(
                    Vec2::new(0.0, 0.096 * h),
                    Vec2::new(0.079 * h, 0.052 * h),
                    tolerance,
                )?,
            ));
        }
        HeadwearStyle::Cap => {
            pieces.push((
                head.id.clone(),
                rounded_mesh(
                    Vec2::new(0.0, 0.104 * h),
                    Vec2::new(0.165 * h, 0.080 * h),
                    tolerance,
                )?,
            ));
        }
        HeadwearStyle::Bare => {}
    }
    Ok((rig, pieces))
}

fn showing(attachment: StableId, tint: Color) -> SkinEntry {
    SkinEntry {
        attachment: Some(attachment),
        tint: Some(tint),
        draw_order: None,
    }
}

/// One skin for an appearance choice: every slot gets an explicit
/// entry (attachment + palette tint, or hidden), so the skin is
/// self-describing in the Studio without inheritance rules.
fn build_skin(
    skeleton: &Skeleton,
    slot_rig: &SlotRig,
    id: &str,
    name: &str,
    choice: AppearanceChoice,
) -> Skin {
    let palette = palette_at(choice.palette_index);
    let mut skin = Skin::new(StableId::new(id), name.to_string());
    for slot in &slot_rig.slots {
        let sid = slot.id.as_str();
        let entry = if let Some(bone) = skeleton.bone(&slot.bone) {
            if sid == ACCESSORY_SLOT_ID {
                showing(choice.accessory.attachment(), palette.accent)
            } else if sid == HEADWEAR_SLOT_ID {
                match choice.headwear {
                    HeadwearStyle::Hair => {
                        showing(StableId::new("att_headwear_hair"), palette.hair)
                    }
                    HeadwearStyle::Cap => {
                        showing(StableId::new("att_headwear_cap"), palette.accent)
                    }
                    HeadwearStyle::Bare => SkinEntry::hidden(),
                }
            } else if sid == TORSO_GARMENT_SLOT_ID {
                showing(choice.torso.attachment(), palette.top)
            } else if sid.starts_with("slot_garment_pants_thigh_") {
                let att = match choice.pants {
                    PantsStyle::Shorts => "att_garment_pants_thigh_shorts",
                    PantsStyle::Long | PantsStyle::Cropped => "att_garment_pants_thigh_long",
                };
                showing(StableId::new(att), palette.pants)
            } else if sid.starts_with("slot_garment_pants_shin_") {
                match choice.pants {
                    PantsStyle::Long => {
                        showing(StableId::new("att_garment_pants_shin_long"), palette.pants)
                    }
                    PantsStyle::Cropped => showing(
                        StableId::new("att_garment_pants_shin_cropped"),
                        palette.pants,
                    ),
                    PantsStyle::Shorts => SkinEntry::hidden(),
                }
            } else if sid.starts_with("slot_garment_sleeve_upper_arm_") {
                match choice.sleeve {
                    SleeveStyle::Bare => SkinEntry::hidden(),
                    SleeveStyle::Short => {
                        showing(StableId::new("att_garment_sleeve_short"), palette.sleeve)
                    }
                    SleeveStyle::Long => showing(
                        StableId::new("att_garment_sleeve_long_upper"),
                        palette.sleeve,
                    ),
                }
            } else if sid.starts_with("slot_garment_sleeve_forearm_") {
                match choice.sleeve {
                    SleeveStyle::Long => showing(
                        StableId::new("att_garment_sleeve_long_forearm"),
                        palette.sleeve,
                    ),
                    _ => SkinEntry::hidden(),
                }
            } else {
                // Body slot on `bone` (slot_body_<bone id>).
                let tint = match bone.role {
                    BoneRoleKind::Foot => palette.shoes,
                    BoneRoleKind::Root => palette.pants,
                    _ => palette.skin,
                };
                showing(body_attachment_id(bone), tint)
            }
        } else {
            SkinEntry::hidden()
        };
        skin.set_entry(slot.id.clone(), entry);
    }
    skin
}

/// Skin ids of the two blueprint skins (A = seeded, B = alternate).
pub const BLUEPRINT_SKIN_A_ID: &str = "skin_blueprint_a";
/// Skin ids of the two blueprint skins (A = seeded, B = alternate).
pub const BLUEPRINT_SKIN_B_ID: &str = "skin_blueprint_b";

/// Merge bone-local pieces into one rig-space bind mesh (each
/// piece transformed by its bone's rest FK affine) and seed C07
/// auto-weights; validates against the skeleton before returning.
fn build_skinned_mesh(
    skeleton: &Skeleton,
    world: &std::collections::BTreeMap<StableId, crate::geometry::Affine2D>,
    pieces: &[(StableId, MeshGeometry)],
) -> Result<SkinnedMesh, CharacterBlueprintError> {
    let mut vertices: Vec<Vec2> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    for (bone_id, mesh) in pieces {
        let affine = world[bone_id];
        let moved = affine.apply_to_mesh(mesh);
        let base = vertices.len() as u32;
        vertices.extend(moved.vertices);
        indices.extend(moved.indices.iter().map(|i| i + base));
    }
    let merged = MeshGeometry { vertices, indices };
    let skinned = SkinnedMesh::auto(
        format!("{}_blueprint_mesh", skeleton.name),
        skeleton,
        merged,
    )?;
    skinned.validate_against(skeleton)?;
    Ok(skinned)
}

/// What one blueprint generation chose (the report half of
/// [`CharacterBlueprintOutcome`]; the state is the other half).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CharacterBlueprintReport {
    /// Seed the appearance was drawn from.
    pub seed: u64,
    /// Palette index applied to the active skin.
    pub palette_index: usize,
    /// Torso garment style name (`vest`/`tunic`/`robe`).
    pub torso_garment: String,
    /// Sleeve style name (`bare`/`short`/`long`).
    pub sleeve: String,
    /// Pants style name (`long`/`cropped`/`shorts`).
    pub pants: String,
    /// Headwear style name (`hair`/`cap`/`bare`).
    pub headwear: String,
    /// Accessory attachment the active skin shows.
    pub accessory_attachment: StableId,
    /// The stable raster placeholder contract for the accessory
    /// slot (texture id + UV convention; C14 owns real UVs).
    pub raster: RasterPlaceholderContract,
}

/// UV convention declared for raster placeholder attachments:
/// `uv = (x, y)` of the local vertex position (identity XY), the
/// only convention `MeshGeometry` (no UV channel) can honor today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RasterUvContract {
    /// uv equals the attachment-local vertex xy, verbatim.
    IdentityLocalXy,
}

/// Stable placeholder contract binding the accessory raster quad
/// to its future texture: slot, attachment and texture ids plus
/// the UV convention. Substituting [`ACCESSORY_SLOT_ID`]'s skin
/// entry to [`ACCESSORY_RASTER_ATTACHMENT_ID`] (by id, via
/// [`substitute_slot_attachment`]) is how a raster appearance
/// enters a generated character today; sampling is C14.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RasterPlaceholderContract {
    /// Slot the placeholder occupies.
    pub slot_id: StableId,
    /// Placeholder attachment in the catalog.
    pub attachment_id: StableId,
    /// Texture id the placeholder will sample (declared only).
    pub texture_id: StableId,
    /// UV convention of the placeholder mesh.
    pub uv: RasterUvContract,
}

/// The raster placeholder contract every generated blueprint
/// carries (constant by design — one placeholder, stable ids).
pub fn raster_placeholder_contract() -> RasterPlaceholderContract {
    RasterPlaceholderContract {
        slot_id: StableId::new(ACCESSORY_SLOT_ID),
        attachment_id: StableId::new(ACCESSORY_RASTER_ATTACHMENT_ID),
        texture_id: StableId::new(ACCESSORY_RASTER_TEXTURE_ID),
        uv: RasterUvContract::IdentityLocalXy,
    }
}

/// Texture id declared for `attachment_id`, when it is the raster
/// placeholder; `None` for ordinary vector attachments.
pub fn raster_texture_for_attachment(attachment_id: &StableId) -> Option<StableId> {
    if attachment_id.as_str() == ACCESSORY_RASTER_ATTACHMENT_ID {
        Some(StableId::new(ACCESSORY_RASTER_TEXTURE_ID))
    } else {
        None
    }
}

/// Generated blueprint: the complete C12 studio state plus the
/// report of what was chosen. Regeneration returns a fresh
/// candidate; nothing here mutates any document until the caller
/// applies `state` (e.g. via `Command::SetRigStudioState`).
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterBlueprintOutcome {
    /// Complete, validated studio state ready to apply/edit.
    pub state: RigStudioState,
    /// Seeded appearance choices behind `state`.
    pub report: CharacterBlueprintReport,
}

/// Generate a complete character from `params`: C10 biped skeleton
/// + C06 appearance slot rig (body/garment/headwear/accessory
/// layers, two skins) + C07 skinned mesh from real C03 pieces +
/// C11 idle/walk clips baked at 30 fps (walk active), assembled as
/// a validated C12 [`RigStudioState`]. Pure and deterministic:
/// same seed + parameters ⇒ identical state. The result is a
/// candidate — applying it to a document (undoable
/// `SetRigStudioState`) is the caller's explicit step.
pub fn generate_character_blueprint(
    params: &CharacterBlueprintParams,
) -> Result<CharacterBlueprintOutcome, CharacterBlueprintError> {
    let seed = params.seed.ok_or(CharacterBlueprintError::MissingSeed)?;
    if params.template != RigTemplateKind::Biped {
        return Err(CharacterBlueprintError::UnsupportedTemplate(
            params.template,
        ));
    }
    if !params.build.is_finite() || !(0.5..=2.0).contains(&params.build) {
        return Err(CharacterBlueprintError::InvalidBuild(params.build));
    }
    if let Some(p) = params.palette {
        if p >= PALETTE_COUNT {
            return Err(CharacterBlueprintError::InvalidPaletteIndex(p));
        }
    }
    validate_params(params.template, &params.rig_params)?;

    // Declared draw order: palette (unless overridden), torso,
    // sleeve, pants, headwear, accessory.
    let mut rng = SplitMix64::new(seed);
    let palette_index = match params.palette {
        Some(p) => p,
        None => rng.below(PALETTE_COUNT),
    };
    let choice = AppearanceChoice {
        palette_index,
        torso: TorsoStyle::from_index(rng.below(3)),
        sleeve: SleeveStyle::from_index(rng.below(3)),
        pants: PantsStyle::from_index(rng.below(3)),
        headwear: HeadwearStyle::from_index(rng.below(3)),
        accessory: AccessoryStyle::from_index(rng.below(3)),
    };

    // C10 skeleton/limits/IK via the C12 studio constructor; its
    // toy mesh and minimal slot rig are replaced below by the
    // real appearance layers (bone ids/hierarchy untouched).
    let mut state = RigStudioState::from_template(params.template, &params.rig_params, seed)?;
    let world = evaluate_fk(&state.skeleton, None)?;
    let (mut slot_rig, pieces) = build_appearance_rig(
        &state.skeleton,
        &world,
        params.rig_params.size,
        params.build,
        choice,
    )?;
    slot_rig.add_skin(build_skin(
        &state.skeleton,
        &slot_rig,
        BLUEPRINT_SKIN_A_ID,
        "blueprint_a",
        choice,
    ))?;
    slot_rig.add_skin(build_skin(
        &state.skeleton,
        &slot_rig,
        BLUEPRINT_SKIN_B_ID,
        "blueprint_b",
        choice.alternate(),
    ))?;
    state.slot_rig = slot_rig;
    state.active_skin = StableId::new(BLUEPRINT_SKIN_A_ID);
    state.skinned_mesh = Some(build_skinned_mesh(&state.skeleton, &world, &pieces)?);

    // C11 → C08 baked clips: idle breathing + walk gait (active).
    let idle = MotionGenerator::idle(
        &state.skeleton,
        Some(&state.joint_limits),
        IdleParams::default(),
    )?
    .bake("idle", 30.0)?;
    state.clips.push(idle);
    state.generate_walk_clip("walk")?;
    // TASK-235: direct flat-field edits above are folded into
    // the v2 definition/instance registry before validation.
    state.sync_or_migrate();
    state.validate()?;

    let sleeve_name = match choice.sleeve {
        SleeveStyle::Bare => "bare",
        SleeveStyle::Short => "short",
        SleeveStyle::Long => "long",
    };
    let headwear_name = match choice.headwear {
        HeadwearStyle::Hair => "hair",
        HeadwearStyle::Cap => "cap",
        HeadwearStyle::Bare => "bare",
    };
    Ok(CharacterBlueprintOutcome {
        state,
        report: CharacterBlueprintReport {
            seed,
            palette_index: choice.palette_index,
            torso_garment: choice.torso.name().to_string(),
            sleeve: sleeve_name.to_string(),
            pants: choice.pants.name().to_string(),
            headwear: headwear_name.to_string(),
            accessory_attachment: choice.accessory.attachment(),
            raster: raster_placeholder_contract(),
        },
    })
}

/// Substitute the attachment shown in one slot of the active skin
/// (the rig-safe appearance swap: skeleton, bone/slot ids and FK
/// are untouched; only the skin entry changes). `None` hides the
/// slot. Unknown slot/attachment ids fail loud and leave the
/// state untouched; the tint/order overrides already on the entry
/// are preserved. This is how the accessory placeholder is
/// replaced by id — vector variant or raster quad alike.
pub fn substitute_slot_attachment(
    state: &mut RigStudioState,
    slot_id: &StableId,
    attachment: Option<StableId>,
) -> Result<(), CharacterBlueprintError> {
    if state.slot_rig.slot(slot_id).is_none() {
        return Err(CharacterBlueprintError::Invalid(format!(
            "unknown slot '{slot_id}'"
        )));
    }
    if let Some(att) = &attachment {
        if state.slot_rig.attachment(att).is_none() {
            return Err(CharacterBlueprintError::Invalid(format!(
                "unknown attachment '{att}' (not in the slot rig catalog)"
            )));
        }
    }
    let active = state.active_skin.clone();
    let skin = state
        .slot_rig
        .skin_mut(&active)
        .ok_or_else(|| CharacterBlueprintError::Invalid(format!("unknown skin '{active}'")))?;
    let mut entry = skin.entry(slot_id).cloned().unwrap_or_default();
    entry.attachment = attachment;
    skin.set_entry(slot_id.clone(), entry);
    state.sync_or_migrate();
    state.validate()?;
    Ok(())
}

/// Convenience: apply a generated blueprint to a document through
/// the same `extension_data` write `Command::SetRigStudioState`
/// performs (the command/processor path is the undoable gate;
/// this helper is for headless composition and tests).
pub fn apply_blueprint_to_document(doc: &mut SceneDocument, outcome: &CharacterBlueprintOutcome) {
    doc.set_rig_studio(Some(outcome.state.clone()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::hash::{Hash, Hasher};

    fn sid(s: &str) -> StableId {
        StableId::new(s)
    }

    fn bp(seed: u64) -> CharacterBlueprintOutcome {
        generate_character_blueprint(&CharacterBlueprintParams::biped(seed)).unwrap()
    }

    fn bone_ids(state: &RigStudioState) -> Vec<StableId> {
        state.skeleton.bones.iter().map(|b| b.id.clone()).collect()
    }

    fn slot_ids(state: &RigStudioState) -> Vec<StableId> {
        state.slot_rig.slots.iter().map(|s| s.id.clone()).collect()
    }

    fn rest_fk(
        state: &RigStudioState,
    ) -> std::collections::BTreeMap<StableId, crate::geometry::Affine2D> {
        evaluate_fk(&state.skeleton, None).unwrap()
    }

    fn active_entry<'a>(state: &'a RigStudioState, slot: &StableId) -> &'a SkinEntry {
        state
            .slot_rig
            .skin(&state.active_skin)
            .unwrap()
            .entry(slot)
            .expect("active skin entry")
    }

    #[test]
    fn generates_valid_biped_bundle_with_layers_mesh_and_clips() {
        let out = bp(42);
        let state = &out.state;
        state.validate().unwrap();
        // C10 roles present.
        for role in [
            BoneRoleKind::Chest,
            BoneRoleKind::Head,
            BoneRoleKind::Hand,
            BoneRoleKind::Foot,
        ] {
            assert!(!state.skeleton.bones_by_role(role).is_empty(), "{role:?}");
        }
        // ≥3 garment layers in distinct slots.
        for slot in [
            TORSO_GARMENT_SLOT_ID,
            "slot_garment_pants_thigh_left",
            "slot_garment_sleeve_upper_arm_left",
            HEADWEAR_SLOT_ID,
            ACCESSORY_SLOT_ID,
        ] {
            assert!(state.slot_rig.slot(&sid(slot)).is_some(), "missing {slot}");
        }
        // Real appearance mesh, not the C12 one-vertex-per-bone toy.
        let mesh = state.skinned_mesh.as_ref().unwrap();
        assert!(
            mesh.mesh.vertices.len() > state.skeleton.bones.len(),
            "mesh vertices {} must exceed bone count {}",
            mesh.mesh.vertices.len(),
            state.skeleton.bones.len()
        );
        assert!(!mesh.mesh.indices.is_empty());
        mesh.validate_against(&state.skeleton).unwrap();
        // Idle + walk baked, walk active.
        let names: Vec<&str> = state.clips.iter().map(|c| c.name.as_str()).collect();
        assert!(
            names.contains(&"idle") && names.contains(&"walk"),
            "{names:?}"
        );
        assert_eq!(state.active_clip.as_deref(), Some("walk"));
        // Two skins, A active.
        assert_eq!(state.slot_rig.skins.len(), 2);
        assert_eq!(state.active_skin, sid(BLUEPRINT_SKIN_A_ID));
        assert_eq!(out.report.seed, 42);
        assert_eq!(out.report.raster, raster_placeholder_contract());
    }

    #[test]
    fn determinism_same_seed_identical_state_hash() {
        let a = bp(7);
        let b = bp(7);
        assert_eq!(a.state, b.state);
        let bytes_a = serde_json::to_vec(&a.state).unwrap();
        let bytes_b = serde_json::to_vec(&b.state).unwrap();
        assert_eq!(bytes_a, bytes_b);
        let mut h = std::collections::hash_map::DefaultHasher::new();
        bytes_a.hash(&mut h);
        let hash_a = h.finish();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        bytes_b.hash(&mut h);
        assert_eq!(hash_a, h.finish());
        assert_eq!(a.report, b.report);
    }

    #[test]
    fn variant_by_seed_changes_appearance_not_structure() {
        let outcomes: Vec<_> = (1..=8u64).map(bp).collect();
        let palettes: HashSet<usize> = outcomes.iter().map(|o| o.report.palette_index).collect();
        let torsos: HashSet<&str> = outcomes
            .iter()
            .map(|o| o.report.torso_garment.as_str())
            .collect();
        assert!(palettes.len() > 1, "seed must vary palette: {palettes:?}");
        assert!(torsos.len() > 1, "seed must vary garments: {torsos:?}");
        // Structure identical across seeds: bones, slots, rest FK.
        let first = &outcomes[0].state;
        for other in &outcomes[1..] {
            assert_eq!(bone_ids(&other.state), bone_ids(first));
            assert_eq!(slot_ids(&other.state), slot_ids(first));
            assert_eq!(rest_fk(&other.state), rest_fk(first));
        }
        // At least one seed pair differs in the active skin tints.
        let tint_of = |o: &CharacterBlueprintOutcome| {
            active_entry(&o.state, &sid(TORSO_GARMENT_SLOT_ID))
                .tint
                .expect("garment tint")
        };
        assert!(
            outcomes.iter().any(|o| tint_of(o) != tint_of(&outcomes[0])),
            "expected a palette variant among seeds 1..=8"
        );
    }

    #[test]
    fn appearance_substitution_preserves_rig_ids_and_fk() {
        let mut state = bp(42).state;
        let fk_before = rest_fk(&state);
        let bones_before = bone_ids(&state);
        let slots_before = slot_ids(&state);
        let torso_before = active_entry(&state, &sid(TORSO_GARMENT_SLOT_ID))
            .attachment
            .clone()
            .unwrap();
        // Swap the torso garment for a different catalog variant.
        let other = [
            "att_garment_torso_vest",
            "att_garment_torso_tunic",
            "att_garment_torso_robe",
        ]
        .iter()
        .find(|id| sid(id) != torso_before)
        .unwrap()
        .to_string();
        substitute_slot_attachment(&mut state, &sid(TORSO_GARMENT_SLOT_ID), Some(sid(&other)))
            .unwrap();
        assert_eq!(
            active_entry(&state, &sid(TORSO_GARMENT_SLOT_ID)).attachment,
            Some(sid(&other))
        );
        // Skin swap to B also leaves the rig untouched.
        state.set_active_skin(&sid(BLUEPRINT_SKIN_B_ID)).unwrap();
        assert_eq!(rest_fk(&state), fk_before);
        assert_eq!(bone_ids(&state), bones_before);
        assert_eq!(slot_ids(&state), slots_before);
        state.validate().unwrap();
    }

    #[test]
    fn accessory_placeholder_substitutable_by_id_with_raster_contract() {
        let mut state = bp(3).state;
        // Catalog carries the raster placeholder attachment.
        let raster = sid(ACCESSORY_RASTER_ATTACHMENT_ID);
        assert!(state.slot_rig.attachment(&raster).is_some());
        let contract = raster_placeholder_contract();
        assert_eq!(contract.slot_id, sid(ACCESSORY_SLOT_ID));
        assert_eq!(
            raster_texture_for_attachment(&raster),
            Some(contract.texture_id.clone())
        );
        assert_eq!(
            raster_texture_for_attachment(&sid("att_accessory_satchel")),
            None
        );
        // Substitute the accessory by id (vector -> raster quad),
        // FK/ids intact, then hide and restore by id.
        let fk_before = rest_fk(&state);
        substitute_slot_attachment(&mut state, &sid(ACCESSORY_SLOT_ID), Some(raster.clone()))
            .unwrap();
        assert_eq!(
            active_entry(&state, &sid(ACCESSORY_SLOT_ID)).attachment,
            Some(raster)
        );
        assert_eq!(rest_fk(&state), fk_before);
        substitute_slot_attachment(&mut state, &sid(ACCESSORY_SLOT_ID), None).unwrap();
        assert_eq!(
            active_entry(&state, &sid(ACCESSORY_SLOT_ID)).attachment,
            None
        );
        // Unknown attachment / slot fail loud.
        assert!(matches!(
            substitute_slot_attachment(&mut state, &sid(ACCESSORY_SLOT_ID), Some(sid("att_nope"))),
            Err(CharacterBlueprintError::Invalid(_))
        ));
        assert!(matches!(
            substitute_slot_attachment(&mut state, &sid("slot_nope"), None),
            Err(CharacterBlueprintError::Invalid(_))
        ));
        state.validate().unwrap();
    }

    #[test]
    fn human_edits_apply_on_generated_state_without_regenerating() {
        let outcome = bp(11);
        let mut doc = SceneDocument::default();
        apply_blueprint_to_document(&mut doc, &outcome);
        let mut state = doc.rig_studio().expect("applied blueprint state");
        assert_eq!(state, outcome.state);
        // C12-style weight edit on the generated mesh.
        let dominant = state.skinned_mesh.as_ref().unwrap().weights[0]
            .influences
            .iter()
            .max_by(|a, b| a.weight.total_cmp(&b.weight))
            .unwrap()
            .bone
            .clone();
        state.set_vertex_weight(0, &dominant, 3.0).unwrap();
        let sum: f32 = state.skinned_mesh.as_ref().unwrap().weights[0]
            .influences
            .iter()
            .map(|i| i.weight)
            .sum();
        assert!((sum - 1.0).abs() < 1e-4, "weights sum to {sum}");
        // C12-style curve-key edit on the baked walk clip.
        let track = outcome
            .state
            .clips
            .iter()
            .find(|c| c.name == "walk")
            .unwrap()
            .tracks
            .iter()
            .find(|t| !t.rotation.is_empty())
            .unwrap()
            .clone();
        let (bone, before) = (track.bone.clone(), track.rotation[0].rotation_rad);
        state
            .edit_clip_rotation_key("walk", &bone, 0, before + 0.25)
            .unwrap();
        state.validate().unwrap();
        assert_ne!(state, outcome.state);
        // Regenerating another seed is a fresh candidate: the
        // applied document keeps the first (edited) state intact.
        let other = bp(12);
        assert_eq!(doc.rig_studio().unwrap(), outcome.state);
        assert_ne!(other.state, outcome.state);
    }

    #[test]
    fn errors_are_typed_and_loud() {
        // Missing seed (explicit Option, never a silent default).
        assert_eq!(
            generate_character_blueprint(&CharacterBlueprintParams::default()),
            Err(CharacterBlueprintError::MissingSeed)
        );
        // Unsupported template.
        let mut p = CharacterBlueprintParams::biped(1);
        p.template = RigTemplateKind::Quadruped;
        assert_eq!(
            generate_character_blueprint(&p),
            Err(CharacterBlueprintError::UnsupportedTemplate(
                RigTemplateKind::Quadruped
            ))
        );
        // Invalid build values.
        for build in [f32::NAN, 0.0, 0.49, 2.01] {
            let mut p = CharacterBlueprintParams::biped(1);
            p.build = build;
            assert!(
                matches!(
                    generate_character_blueprint(&p),
                    Err(CharacterBlueprintError::InvalidBuild(_))
                ),
                "build {build} must be rejected"
            );
        }
        // Invalid palette override.
        let mut p = CharacterBlueprintParams::biped(1);
        p.palette = Some(PALETTE_COUNT);
        assert_eq!(
            generate_character_blueprint(&p),
            Err(CharacterBlueprintError::InvalidPaletteIndex(PALETTE_COUNT))
        );
        // Invalid rig size bubbles as the C10 typed error.
        let mut p = CharacterBlueprintParams::biped(1);
        p.rig_params.size = 0.0;
        assert!(matches!(
            generate_character_blueprint(&p),
            Err(CharacterBlueprintError::RigTemplate(
                RigTemplateError::InvalidSize(_)
            ))
        ));
    }
}
