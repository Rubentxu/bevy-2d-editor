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
//! Two templates are characterized (TASK-241): the biped above
//! (clothing layers are humanoid roles) and the quadruped
//! *creature* (coat/marking/ornament appearance over the C10
//! quadruped, idle+walk baked by the same C11 generators). Other
//! templates fail loud with
//! [`CharacterBlueprintError::UnsupportedTemplate`] instead of
//! emitting a half-dressed rig. Both generations also compose
//! *physics by reference*: one baked [`AuthoredCollider`]
//! (capsule per bone segment, rest-pose world space) per bone,
//! returned in [`CharacterBlueprintOutcome::colliders`] with
//! explicit bone→collider bindings, ready for the existing
//! Physics Studio store in the same document — the blueprint adds
//! no character model, physics model or registry of its own.
//! Variants share the one rig *definition* (TASK-235):
//! [`add_blueprint_variant`] registers a new instance of the
//! generated definition with its own skin/clips/pose.
//!
//! TASK-785 adds the high-level recipe path on top: a
//! [`CharacterRecipe`] (installed kit id + version, template,
//! parameters, seed) is the one authoring unit —
//! [`instantiate_character_from_recipe`] generates the blueprint
//! and merges it into a document state atomically, stamping a
//! [`CharacterOrigin`] (kit, version, seed, effective inputs,
//! output fingerprint) on the new editable instance. Installed
//! kit, recipe, blueprint candidate and instance stay distinct
//! artifacts; identity is the kit id, never a display name.
//! Registration
//! as the C09 native generators `gen.character.biped` and
//! `gen.character.creature` lives in `editor-application`; the
//! generated state is edited through the ordinary Rig Studio /
//! Physics Studio mutators (the GUI surfaces themselves are
//! NOT_RUN — declared, see the TASK-241 report).

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::composition::RigAttachment;
use crate::document::{Color, SceneDocument, Vec2};
use crate::geometry::{CornerRadii, GeometryError, MeshGeometry, Path2D, Silhouette};
use crate::ids::StableId;
use crate::physics::{
    AuthoredCollider, BakeOptions, ColliderRole, ColliderSource, CollisionFilter, LAYER_ALL,
    LAYER_PLAYER, PhysicsError, PhysicsMaterial, PhysicsStudioState,
};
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
/// C09 native generator id for the quadruped creature blueprint
/// (TASK-241; same candidate shape as the biped: a `RigStudioState`).
pub const CREATURE_GENERATOR_ID: &str = "gen.character.creature";
/// C09 native dispatch key for the creature blueprint.
pub const CREATURE_NATIVE_ENTRY: &str = "character_creature";
/// Stable id of the creature head-ornament slot (ears/horns/bare,
/// anchored on the head; skin-swappable exactly like headwear).
pub const HEAD_ORNAMENT_SLOT_ID: &str = "slot_head_ornament";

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
    /// Only the biped and quadruped (creature) templates carry
    /// blueprint appearance layers today.
    #[error("character blueprint template '{}' is not supported (biped and quadruped creature only)", .0.slug())]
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
    /// Composing/baking the blueprint physics colliders failed.
    #[error("physics: {0}")]
    Physics(#[from] PhysicsError),
    /// A substitution names a slot/attachment the state lacks.
    #[error("invalid character blueprint edit: {0}")]
    Invalid(String),
    /// The high-level recipe is internally inconsistent (kit /
    /// template mismatch, empty kit version). Identity is always
    /// the kit id, never a display name, so two kits sharing a
    /// display name can never silently swap definitions.
    #[error("invalid character recipe: {0}")]
    InvalidRecipe(String),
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

    /// Baseline creature (quadruped template) params at the model
    /// default size carrying `seed` (palette, coat marking and
    /// head ornament seeded, build 1.0).
    pub fn creature(seed: u64) -> Self {
        Self {
            template: RigTemplateKind::Quadruped,
            rig_params: RigTemplateKind::Quadruped.default_params(),
            seed: Some(seed),
            build: 1.0,
            palette: None,
        }
    }
}

fn default_blueprint_build() -> f32 {
    1.0
}

/// One high-level character recipe (TASK-785): the single
/// authoring unit a Gallery entry, SDK caller or bridge hands to
/// [`instantiate_character_from_recipe`] — installed kit identity
/// plus template, proportional parameters and seed. Callers never
/// assemble a character bone by bone; the recipe either generates
/// a complete blueprint or fails typed with nothing written.
///
/// The four artifacts stay distinct: the *installed kit* is the
/// C09 generator package (`gen.character.biped`, …), published
/// through the gallery/generator registries; the *recipe* is this
/// value (kit + version + template + parameters + seed); the
/// *blueprint* is the pure generated candidate
/// ([`CharacterBlueprintOutcome`]); the *instance* is the
/// editable rig instance stamped with [`CharacterOrigin`] inside
/// a document's [`RigStudioState`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CharacterRecipe {
    /// Installed generator kit id providing the template
    /// (`gen.character.biped` / `gen.character.creature`).
    /// Identity is this id alone — never a display name.
    pub kit_id: String,
    /// Installed kit version observed at recipe build time.
    pub kit_version: String,
    /// Gallery entry the recipe was built from, when any
    /// (`gallery.character-biped`, …).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gallery_entry_id: Option<String>,
    /// Rig template the kit provides (biped or quadruped).
    pub template: RigTemplateKind,
    /// Proportional rig parameters (C10): size, segments, …
    pub rig_params: RigTemplateParams,
    /// Piece-width multiplier (finite, 0.5..=2.0; see
    /// [`CharacterBlueprintParams::build`]).
    #[serde(default = "default_blueprint_build")]
    pub build: f32,
    /// Palette override; `None` lets the seed pick the palette.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<usize>,
    /// Mandatory generation seed (always present in a recipe;
    /// seedless preview attempts fail before one is built).
    pub seed: u64,
}

impl CharacterRecipe {
    /// Biped recipe for the installed
    /// [`CHARACTER_GENERATOR_ID`] kit at `kit_version`.
    pub fn biped(kit_version: &str, seed: u64, rig_params: RigTemplateParams) -> Self {
        Self {
            kit_id: CHARACTER_GENERATOR_ID.to_string(),
            kit_version: kit_version.to_string(),
            gallery_entry_id: None,
            template: RigTemplateKind::Biped,
            rig_params,
            build: 1.0,
            palette: None,
            seed,
        }
    }

    /// Creature (quadruped) recipe for the installed
    /// [`CREATURE_GENERATOR_ID`] kit at `kit_version`.
    pub fn creature(kit_version: &str, seed: u64, rig_params: RigTemplateParams) -> Self {
        Self {
            kit_id: CREATURE_GENERATOR_ID.to_string(),
            kit_version: kit_version.to_string(),
            gallery_entry_id: None,
            template: RigTemplateKind::Quadruped,
            rig_params,
            build: 1.0,
            palette: None,
            seed,
        }
    }

    /// Kit id that must provide `template`, or `None` when the
    /// template carries no character blueprint today.
    pub fn kit_for_template(template: RigTemplateKind) -> Option<&'static str> {
        match template {
            RigTemplateKind::Biped => Some(CHARACTER_GENERATOR_ID),
            RigTemplateKind::Quadruped => Some(CREATURE_GENERATOR_ID),
            _ => None,
        }
    }

    /// Reject a recipe whose kit does not provide its template
    /// (or whose kit version is empty) before anything is
    /// generated. A same-named kit under a different id is a
    /// different kit: the mismatch fails loud instead of
    /// generating with the wrong definition.
    pub fn validate(&self) -> Result<(), CharacterBlueprintError> {
        let Some(expected) = Self::kit_for_template(self.template) else {
            return Err(CharacterBlueprintError::UnsupportedTemplate(self.template));
        };
        if self.kit_id != expected {
            return Err(CharacterBlueprintError::InvalidRecipe(format!(
                "kit '{}' does not provide template '{}' (expected '{expected}')",
                self.kit_id,
                self.template.slug()
            )));
        }
        if self.kit_version.trim().is_empty() {
            return Err(CharacterBlueprintError::InvalidRecipe(format!(
                "kit '{expected}' recipe carries an empty kit version"
            )));
        }
        if self
            .gallery_entry_id
            .as_ref()
            .is_some_and(|id| id.trim().is_empty())
        {
            return Err(CharacterBlueprintError::InvalidRecipe(
                "gallery entry id must be non-empty when present".to_string(),
            ));
        }
        Ok(())
    }

    /// The pure-model parameters this recipe generates with.
    pub fn blueprint_params(&self) -> CharacterBlueprintParams {
        CharacterBlueprintParams {
            template: self.template,
            rig_params: self.rig_params,
            seed: Some(self.seed),
            build: self.build,
            palette: self.palette,
        }
    }
}

/// Verifiable origin record stamped on every instance generated
/// from a [`CharacterRecipe`] (TASK-785): kit, version, template,
/// seed, effective inputs and the blueprint output fingerprint
/// (the canonical-JSON SHA-256 [`rig_revision`] of the standalone
/// generated candidate). Regenerating the recipe must reproduce
/// the same fingerprint; a different fingerprint means different
/// inputs or a different generator — never a silent swap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CharacterOrigin {
    /// Gallery entry the recipe came from, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gallery_entry_id: Option<String>,
    /// Installed kit id that provided the template.
    pub kit_id: String,
    /// Installed kit version at generation time.
    pub kit_version: String,
    /// Template slug (`biped` / `quadruped`).
    pub template: String,
    /// Generation seed.
    pub seed: u64,
    /// Effective rig size the blueprint was generated with.
    pub size: f32,
    /// Effective segment count the blueprint was generated with.
    pub segments: u32,
    /// Effective build multiplier.
    pub build: f32,
    /// Palette override in effect, when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<usize>,
    /// `rig_revision` of the standalone generated blueprint
    /// candidate (SHA-256 of its canonical JSON).
    pub output_fingerprint: String,
}

impl CharacterOrigin {
    /// The origin record a recipe produces for a generated
    /// candidate with the given output fingerprint.
    pub fn from_recipe(recipe: &CharacterRecipe, output_fingerprint: &str) -> Self {
        Self {
            gallery_entry_id: recipe.gallery_entry_id.clone(),
            kit_id: recipe.kit_id.clone(),
            kit_version: recipe.kit_version.clone(),
            template: recipe.template.slug().to_string(),
            seed: recipe.seed,
            size: recipe.rig_params.size,
            segments: recipe.rig_params.segments,
            build: recipe.build,
            palette: recipe.palette,
            output_fingerprint: output_fingerprint.to_string(),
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
    /// Template slug that produced this report (`biped` /
    /// `quadruped`). TASK-241 additive field; empty in reports
    /// persisted before it existed.
    #[serde(default)]
    pub template_slug: String,
    /// Creature coat-marking style (`none`/`patch`/`saddle`);
    /// `"none"` for bipeds, whose layers are the garment fields
    /// above. TASK-241 additive field.
    #[serde(default)]
    pub coat_marking: String,
    /// Creature head-ornament style (`ears`/`horns`/`bare`);
    /// `"none"` for bipeds (their headwear field above covers
    /// it). TASK-241 additive field.
    #[serde(default)]
    pub head_ornament: String,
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

/// One bone→collider composition binding (TASK-241): the
/// collider a blueprint baked for `bone`, referenced by stable
/// id in the document's existing Physics Studio store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintColliderBinding {
    /// Skeleton bone the collider was composed from.
    pub bone: StableId,
    /// [`AuthoredCollider`] id bound to that bone.
    pub collider: StableId,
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
    /// Physics composed by reference (TASK-241): one baked
    /// capsule collider per skeleton bone, in rest-pose world
    /// space, with deterministic ids. Apply them through the
    /// existing Physics Studio store (see
    /// [`apply_blueprint_to_document`]); editing/rebaking them
    /// stays ordinary Physics Studio authoring.
    pub colliders: Vec<AuthoredCollider>,
    /// Bone→collider bindings parallel to `colliders` (same
    /// order): which composed collider belongs to which bone.
    pub collider_bindings: Vec<BlueprintColliderBinding>,
}

// ─────────────────────────────────────────────────────────────────────────
// Creature (quadruped) appearance (TASK-241)
// ─────────────────────────────────────────────────────────────────────────

/// Seeded coat-marking styles for the creature torso bones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CoatMarking {
    None,
    Patch,
    Saddle,
}

impl CoatMarking {
    fn from_index(i: usize) -> Self {
        match i % 3 {
            0 => Self::None,
            1 => Self::Patch,
            _ => Self::Saddle,
        }
    }
    fn rotated(self) -> Self {
        Self::from_index(self as usize + 1)
    }
    fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Patch => "patch",
            Self::Saddle => "saddle",
        }
    }
}

/// Seeded head-ornament styles for the creature (paired ears or
/// horns above the head; `Bare` shows nothing).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeadOrnament {
    Ears,
    Horns,
    Bare,
}

impl HeadOrnament {
    fn from_index(i: usize) -> Self {
        match i % 3 {
            0 => Self::Ears,
            1 => Self::Horns,
            _ => Self::Bare,
        }
    }
    fn rotated(self) -> Self {
        Self::from_index(self as usize + 1)
    }
    fn name(self) -> &'static str {
        match self {
            Self::Ears => "ears",
            Self::Horns => "horns",
            Self::Bare => "bare",
        }
    }
    fn attachment(self) -> Option<StableId> {
        match self {
            Self::Ears => Some(StableId::new("att_head_ornament_ears")),
            Self::Horns => Some(StableId::new("att_head_ornament_horns")),
            Self::Bare => None,
        }
    }
}

/// The seeded creature choice for one skin: palette + marking +
/// ornament. Draw order (declared): palette (unless overridden),
/// coat marking, head ornament.
#[derive(Debug, Clone, Copy, PartialEq)]
struct CreatureChoice {
    palette_index: usize,
    marking: CoatMarking,
    ornament: HeadOrnament,
}

impl CreatureChoice {
    fn alternate(self) -> Self {
        Self {
            palette_index: (self.palette_index + 3) % PALETTE_COUNT,
            marking: self.marking.rotated(),
            ornament: self.ornament.rotated(),
        }
    }
}

fn marking_slot_id(bone: &Bone) -> StableId {
    StableId::new(format!("slot_marking_{}", bone.id.as_str()))
}

fn marking_attachment_id(bone: &Bone, saddle: bool) -> StableId {
    if saddle {
        StableId::new(format!("att_marking_saddle_{}", bone.id.as_str()))
    } else {
        StableId::new(format!("att_marking_{}", bone.id.as_str()))
    }
}

/// Bones carrying coat markings (the torso line, root included).
fn is_marking_bone(bone: &Bone) -> bool {
    matches!(
        bone.role,
        BoneRoleKind::Root | BoneRoleKind::Spine | BoneRoleKind::Chest
    )
}

/// Creature bare-body piece for one bone, in bone-local space.
/// Centre bones are y-up (length toward the parent spans −y);
/// leg/tail frames run along +x toward the child (C10 quadruped,
/// same convention as the biped limbs). `h` is the rig `size`.
fn creature_body_piece(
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
            Vec2::new(0.0, -0.040 * h),
            Vec2::new(0.26 * h * build, 0.17 * h),
            tolerance,
        ),
        R::Spine | R::Chest => {
            let len = dist_to_parent(skeleton, world, bone);
            let width = if bone.role == R::Chest {
                0.24 * h
            } else {
                0.22 * h
            };
            rounded_mesh(
                Vec2::new(0.0, -len * 0.5 + 0.008 * h),
                Vec2::new(width * build, len * 1.10),
                tolerance,
            )
        }
        R::Neck => rounded_mesh(
            Vec2::new(0.0, 0.035 * h),
            Vec2::new(0.11 * h * build, 0.10 * h),
            tolerance,
        ),
        R::Head => ellipse_mesh(
            Vec2::new(0.0, 0.060 * h),
            Vec2::new(0.082 * h, 0.072 * h),
            tolerance,
        ),
        R::UpperLeg => along(dist_to_first_child(skeleton, world, bone), 0.105 * h),
        R::LowerLeg => along(dist_to_first_child(skeleton, world, bone), 0.078 * h),
        // Paw frame: +x runs down the leg, +y forward (C10).
        R::Paw => rounded_mesh(
            Vec2::new(0.035 * h, 0.028 * h),
            Vec2::new(0.075 * h, 0.125 * h),
            tolerance,
        ),
        R::Tail => {
            let len = dist_to_first_child(skeleton, world, bone);
            let len = if len > 0.0 { len } else { 0.13 * h };
            along(len, 0.050 * h)
        }
        _ => Err(CharacterBlueprintError::MissingRole(
            "characterized creature role",
        )),
    }
}

/// Coat-marking patch on a torso bone (centre frame): `saddle`
/// variants span most of the torso piece, patches sit smaller
/// inside it.
fn marking_piece(
    skeleton: &Skeleton,
    world: &std::collections::BTreeMap<StableId, crate::geometry::Affine2D>,
    bone: &Bone,
    saddle: bool,
    h: f32,
    build: f32,
    tolerance: f32,
) -> Result<MeshGeometry, CharacterBlueprintError> {
    let len = dist_to_parent(skeleton, world, bone);
    let len = if len > 0.0 { len } else { 0.12 * h };
    let (width, height) = if saddle {
        (0.20 * h * build, (len * 0.95).max(0.08 * h))
    } else {
        (0.14 * h * build, (len * 0.60).max(0.05 * h))
    };
    rounded_mesh(
        Vec2::new(0.0, -len * 0.45),
        Vec2::new(width, height),
        tolerance,
    )
}

/// Paired head-ornament mesh (two ellipses merged into one
/// attachment): wider/rounder for ears, taller/thinner for horns.
fn head_ornament_mesh(
    style: HeadOrnament,
    h: f32,
    tolerance: f32,
) -> Result<Option<MeshGeometry>, CharacterBlueprintError> {
    let (dx, dy, rx, ry) = match style {
        HeadOrnament::Ears => (0.065 * h, 0.125 * h, 0.028 * h, 0.045 * h),
        HeadOrnament::Horns => (0.055 * h, 0.135 * h, 0.020 * h, 0.050 * h),
        HeadOrnament::Bare => return Ok(None),
    };
    Ok(Some(merge_meshes(vec![
        ellipse_mesh(Vec2::new(-dx, dy), Vec2::new(rx, ry), tolerance)?,
        ellipse_mesh(Vec2::new(dx, dy), Vec2::new(rx, ry), tolerance)?,
    ])))
}

/// Build the creature appearance slot rig: body slots on every
/// bone, coat-marking slots on the torso line, one head-ornament
/// slot, and the full attachment catalog (body pieces, patch +
/// saddle marking variants per torso bone, ears + horns). Also
/// returns choice-A outermost pieces for the skinned merge.
fn build_creature_appearance_rig(
    skeleton: &Skeleton,
    world: &std::collections::BTreeMap<StableId, crate::geometry::Affine2D>,
    h: f32,
    build: f32,
    choice: CreatureChoice,
) -> Result<(SlotRig, Vec<(StableId, MeshGeometry)>), CharacterBlueprintError> {
    let tolerance = (h * 0.003).max(1e-3);
    let white = Color::new(1.0, 1.0, 1.0, 1.0);
    let mut rig = SlotRig::new(format!("{}_appearance", skeleton.name));
    let mut order = 10i32;
    let mut next_order = || {
        let v = order;
        order += 10;
        v
    };

    let mut pieces: Vec<(StableId, MeshGeometry)> = Vec::new();
    for bone in &skeleton.bones {
        rig.add_slot(Slot::new(
            body_slot_id(bone),
            format!("Body {}", bone.name),
            bone.id.clone(),
            next_order(),
            white,
        ))?;
        let mesh = creature_body_piece(skeleton, world, bone, h, build, tolerance)?;
        pieces.push((bone.id.clone(), mesh.clone()));
        rig.add_attachment(region_attachment(
            body_attachment_id(bone),
            &format!("body_{}", bone.id.as_str()),
            mesh,
        ))?;
    }

    let head = role_bone(skeleton, BoneRoleKind::Head, Side::Center, "Head")?;

    // Coat-marking slots, then the head-ornament slot.
    for bone in skeleton.bones.iter().filter(|b| is_marking_bone(b)) {
        rig.add_slot(Slot::new(
            marking_slot_id(bone),
            format!("Marking {}", bone.name),
            bone.id.clone(),
            next_order(),
            white,
        ))?;
    }
    rig.add_slot(Slot::new(
        StableId::new(HEAD_ORNAMENT_SLOT_ID),
        "Head ornament",
        head.id.clone(),
        next_order(),
        white,
    ))?;

    // Marking catalog (patch + saddle per torso bone) + ornaments.
    for bone in skeleton.bones.iter().filter(|b| is_marking_bone(b)) {
        rig.add_attachment(region_attachment(
            marking_attachment_id(bone, false),
            &format!("marking_{}", bone.id.as_str()),
            marking_piece(skeleton, world, bone, false, h, build, tolerance)?,
        ))?;
        rig.add_attachment(region_attachment(
            marking_attachment_id(bone, true),
            &format!("marking_saddle_{}", bone.id.as_str()),
            marking_piece(skeleton, world, bone, true, h, build, tolerance)?,
        ))?;
    }
    for style in [HeadOrnament::Ears, HeadOrnament::Horns] {
        let mesh =
            head_ornament_mesh(style, h, tolerance)?.expect("ears/horns always carry a mesh");
        rig.add_attachment(region_attachment(
            style.attachment().expect("style attachment"),
            &format!("head_ornament_{}", style.name()),
            mesh,
        ))?;
    }

    // Outer pieces for the skinned merge (choice A): body pieces
    // already pushed; add the marking/ornament layers on top.
    match choice.marking {
        CoatMarking::None => {}
        CoatMarking::Patch | CoatMarking::Saddle => {
            let saddle = choice.marking == CoatMarking::Saddle;
            for bone in skeleton.bones.iter().filter(|b| is_marking_bone(b)) {
                pieces.push((
                    bone.id.clone(),
                    marking_piece(skeleton, world, bone, saddle, h, build, tolerance)?,
                ));
            }
        }
    }
    if let Some(mesh) = head_ornament_mesh(choice.ornament, h, tolerance)? {
        pieces.push((head.id.clone(), mesh));
    }
    Ok((rig, pieces))
}

/// One creature skin for a choice: every slot gets an explicit
/// entry (attachment + palette tint, or hidden).
fn build_creature_skin(
    skeleton: &Skeleton,
    slot_rig: &SlotRig,
    id: &str,
    name: &str,
    choice: CreatureChoice,
) -> Skin {
    let palette = palette_at(choice.palette_index);
    let mut skin = Skin::new(StableId::new(id), name.to_string());
    for slot in &slot_rig.slots {
        let entry = if slot.id.as_str() == HEAD_ORNAMENT_SLOT_ID {
            match choice.ornament {
                HeadOrnament::Ears => {
                    showing(StableId::new("att_head_ornament_ears"), palette.accent)
                }
                HeadOrnament::Horns => {
                    showing(StableId::new("att_head_ornament_horns"), palette.hair)
                }
                HeadOrnament::Bare => SkinEntry::hidden(),
            }
        } else if let Some(bone) = skeleton.bone(&slot.bone) {
            if slot.id == marking_slot_id(bone) {
                match choice.marking {
                    CoatMarking::None => SkinEntry::hidden(),
                    CoatMarking::Patch => showing(marking_attachment_id(bone, false), palette.hair),
                    CoatMarking::Saddle => {
                        showing(marking_attachment_id(bone, true), palette.accent)
                    }
                }
            } else {
                let tint = match bone.role {
                    BoneRoleKind::Root | BoneRoleKind::Spine | BoneRoleKind::Chest => palette.top,
                    BoneRoleKind::Paw => palette.shoes,
                    BoneRoleKind::UpperLeg | BoneRoleKind::LowerLeg => palette.pants,
                    BoneRoleKind::Tail => palette.hair,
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

/// Creature generation (TASK-241): quadruped skeleton + coat
/// appearance layers + skinned mesh + idle/walk clips + composed
/// colliders, through the same seams as the biped path.
fn generate_creature(
    params: &CharacterBlueprintParams,
    seed: u64,
) -> Result<CharacterBlueprintOutcome, CharacterBlueprintError> {
    // Declared draw order: palette (unless overridden), marking,
    // ornament. Bones/structure never depend on the seed.
    let mut rng = SplitMix64::new(seed);
    let palette_index = match params.palette {
        Some(p) => p,
        None => rng.below(PALETTE_COUNT),
    };
    let choice = CreatureChoice {
        palette_index,
        marking: CoatMarking::from_index(rng.below(3)),
        ornament: HeadOrnament::from_index(rng.below(3)),
    };

    let mut state = RigStudioState::from_template(params.template, &params.rig_params, seed)?;
    // TASK-258: generation reads/writes the canonical
    // registries (the from-template definition + instance),
    // never the derived flat view.
    let (def_id, inst_id) = (
        state.definitions[0].id.clone(),
        state.instances[0].id.clone(),
    );
    let skeleton = state.definition(&def_id)?.skeleton.clone();
    let joint_limits = state.definition(&def_id)?.joint_limits.clone();
    let world = evaluate_fk(&skeleton, None)?;
    let (mut slot_rig, pieces) = build_creature_appearance_rig(
        &skeleton,
        &world,
        params.rig_params.size,
        params.build,
        choice,
    )?;
    slot_rig.add_skin(build_creature_skin(
        &skeleton,
        &slot_rig,
        BLUEPRINT_SKIN_A_ID,
        "blueprint_a",
        choice,
    ))?;
    slot_rig.add_skin(build_creature_skin(
        &skeleton,
        &slot_rig,
        BLUEPRINT_SKIN_B_ID,
        "blueprint_b",
        choice.alternate(),
    ))?;
    state.definition_mut(&def_id)?.slot_rig = slot_rig;
    state.instance_mut(&inst_id)?.active_skin = StableId::new(BLUEPRINT_SKIN_A_ID);
    let mesh = build_skinned_mesh(&skeleton, &world, &pieces)?;
    state.definition_mut(&def_id)?.skinned_mesh = Some(mesh);

    let idle = MotionGenerator::idle(&skeleton, Some(&joint_limits), IdleParams::default())?
        .bake("idle", 30.0)?;
    state.instance_mut(&inst_id)?.clips.push(idle);
    state.generate_walk_clip("walk")?;
    state.refresh_compat_view();
    state.validate()?;
    let (colliders, collider_bindings) =
        blueprint_colliders(&skeleton, params.rig_params.size, params.build)?;

    Ok(CharacterBlueprintOutcome {
        state,
        report: CharacterBlueprintReport {
            seed,
            palette_index: choice.palette_index,
            // Biped-centric legacy fields carry their closest
            // creature analogues (marking/ornament, documented
            // in the module docs); the honest creature choices
            // are the TASK-241 fields below.
            torso_garment: choice.marking.name().to_string(),
            sleeve: "none".to_string(),
            pants: "none".to_string(),
            headwear: choice.ornament.name().to_string(),
            accessory_attachment: choice
                .ornament
                .attachment()
                .unwrap_or_else(|| StableId::new("att_head_ornament_none")),
            raster: raster_placeholder_contract(),
            template_slug: RigTemplateKind::Quadruped.slug().to_string(),
            coat_marking: choice.marking.name().to_string(),
            head_ornament: choice.ornament.name().to_string(),
        },
        colliders,
        collider_bindings,
    })
}

/// Concatenate meshes (vertex offset per piece) — the small
/// local merge the creature ornament pieces (paired ears/horns)
/// need; indices are rebased, geometry untouched.
fn merge_meshes(meshes: Vec<MeshGeometry>) -> MeshGeometry {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for mesh in meshes {
        let base = vertices.len() as u32;
        vertices.extend(mesh.vertices);
        indices.extend(mesh.indices.iter().map(|i| i + base));
    }
    MeshGeometry { vertices, indices }
}

/// Capsule radius (fraction of rig `size`) composed for a bone
/// role, before the blueprint `build` width multiplier. Torso
/// bones carry the body volume; limbs taper distally.
fn collider_radius_frac(role: BoneRoleKind) -> f32 {
    use BoneRoleKind as R;
    match role {
        R::Root => 0.095,
        R::Spine => 0.105,
        R::Chest => 0.115,
        R::Neck => 0.055,
        R::Head => 0.072,
        R::UpperArm => 0.042,
        R::Forearm => 0.038,
        R::Hand => 0.032,
        R::Thigh => 0.058,
        R::Shin => 0.045,
        R::Foot => 0.036,
        R::UpperLeg => 0.062,
        R::LowerLeg => 0.048,
        R::Paw => 0.038,
        R::Tail => 0.028,
        _ => 0.040,
    }
}

/// Compose the blueprint's physics by reference (TASK-241): one
/// baked capsule [`AuthoredCollider`] per skeleton bone, from the
/// bone's rest world origin toward its first child's (leaf bones
/// run a short local stub; the head is a circle at its piece
/// centre). Ids are deterministic (`collider_blueprint_<bone>`),
/// so reapplying a regenerated blueprint upserts the same
/// colliders in the Physics Studio store instead of duplicating
/// them. The returned bindings name the bone each collider was
/// composed from. The whole set validates as a
/// [`PhysicsStudioState`] before returning.
pub fn blueprint_colliders(
    skeleton: &Skeleton,
    size: f32,
    build: f32,
) -> Result<(Vec<AuthoredCollider>, Vec<BlueprintColliderBinding>), CharacterBlueprintError> {
    if !size.is_finite() || size <= 0.0 {
        return Err(CharacterBlueprintError::Invalid(format!(
            "blueprint collider size must be finite and > 0 (got {size})"
        )));
    }
    if !build.is_finite() || !(0.5..=2.0).contains(&build) {
        return Err(CharacterBlueprintError::InvalidBuild(build));
    }
    let world = evaluate_fk(skeleton, None)?;
    let material = PhysicsMaterial::new(0.5, 0.0, 1.0)?;
    let filter = CollisionFilter::new(LAYER_PLAYER, LAYER_ALL)?;
    let mut colliders = Vec::with_capacity(skeleton.bones.len());
    let mut bindings = Vec::with_capacity(skeleton.bones.len());
    for bone in &skeleton.bones {
        let affine = world[&bone.id];
        let origin = affine.apply(Vec2::new(bone.rest.pivot.x, bone.rest.pivot.y));
        let (a, b) = if bone.role == BoneRoleKind::Head {
            // Circle at the head piece centre (the head body piece
            // sits 0.06*size above its pivot on both templates).
            let centre = affine.apply(Vec2::new(
                bone.rest.pivot.x,
                bone.rest.pivot.y + 0.06 * size,
            ));
            (centre, centre)
        } else if let Some(child) = skeleton.children_of(&bone.id).into_iter().next() {
            (origin, bone_origin(&world, child))
        } else {
            // Leaf stub along the bone-local +x (foot toes go
            // +y in the biped foot frame, handled by the offset).
            let stub = if bone.role == BoneRoleKind::Foot {
                Vec2::new(0.03 * size, 0.06 * size)
            } else {
                Vec2::new(0.10 * size, 0.0)
            };
            (
                origin,
                affine.apply(Vec2::new(
                    bone.rest.pivot.x + stub.x,
                    bone.rest.pivot.y + stub.y,
                )),
            )
        };
        let collider_id = StableId::new(format!("collider_blueprint_{}", bone.id.as_str()));
        let collider = AuthoredCollider::bake(
            collider_id.clone(),
            None,
            ColliderRole::Solid,
            material,
            filter,
            ColliderSource::Capsule {
                a,
                b,
                radius: collider_radius_frac(bone.role) * size * build,
                segments_per_cap: 6,
            },
            BakeOptions::default(),
        )?;
        bindings.push(BlueprintColliderBinding {
            bone: bone.id.clone(),
            collider: collider_id,
        });
        colliders.push(collider);
    }
    PhysicsStudioState {
        version: crate::physics::PHYSICS_STUDIO_FORMAT_VERSION,
        colliders: colliders.clone(),
    }
    .validate()?;
    Ok((colliders, bindings))
}

/// Generate a complete character from `params`: C10 skeleton
/// (biped or quadruped creature) + C06 appearance slot rig
/// (body/garment-or-coat layers, two skins) + C07 skinned mesh
/// from real C03 pieces + C11 idle/walk clips baked at 30 fps
/// (walk active), assembled as a validated C12
/// [`RigStudioState`], plus the composed physics colliders (see
/// [`CharacterBlueprintOutcome::colliders`]). Pure and
/// deterministic: same seed + parameters ⇒ identical outcome.
/// The result is a candidate — applying it to a document
/// (undoable `SetRigStudioState`, plus the Physics Studio store)
/// is the caller's explicit step.
pub fn generate_character_blueprint(
    params: &CharacterBlueprintParams,
) -> Result<CharacterBlueprintOutcome, CharacterBlueprintError> {
    let seed = params.seed.ok_or(CharacterBlueprintError::MissingSeed)?;
    if !params.build.is_finite() || !(0.5..=2.0).contains(&params.build) {
        return Err(CharacterBlueprintError::InvalidBuild(params.build));
    }
    if let Some(p) = params.palette {
        if p >= PALETTE_COUNT {
            return Err(CharacterBlueprintError::InvalidPaletteIndex(p));
        }
    }
    validate_params(params.template, &params.rig_params)?;
    match params.template {
        RigTemplateKind::Biped => generate_biped(params, seed),
        RigTemplateKind::Quadruped => generate_creature(params, seed),
        other => Err(CharacterBlueprintError::UnsupportedTemplate(other)),
    }
}

/// Biped generation (the original TASK-219 path, unchanged
/// appearance behaviour; TASK-241 adds the composed colliders).
fn generate_biped(
    params: &CharacterBlueprintParams,
    seed: u64,
) -> Result<CharacterBlueprintOutcome, CharacterBlueprintError> {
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
    // TASK-258: generation reads/writes the canonical
    // registries (the from-template definition + instance),
    // never the derived flat view.
    let (def_id, inst_id) = (
        state.definitions[0].id.clone(),
        state.instances[0].id.clone(),
    );
    let skeleton = state.definition(&def_id)?.skeleton.clone();
    let joint_limits = state.definition(&def_id)?.joint_limits.clone();
    let world = evaluate_fk(&skeleton, None)?;
    let (mut slot_rig, pieces) = build_appearance_rig(
        &skeleton,
        &world,
        params.rig_params.size,
        params.build,
        choice,
    )?;
    slot_rig.add_skin(build_skin(
        &skeleton,
        &slot_rig,
        BLUEPRINT_SKIN_A_ID,
        "blueprint_a",
        choice,
    ))?;
    slot_rig.add_skin(build_skin(
        &skeleton,
        &slot_rig,
        BLUEPRINT_SKIN_B_ID,
        "blueprint_b",
        choice.alternate(),
    ))?;
    state.definition_mut(&def_id)?.slot_rig = slot_rig;
    state.instance_mut(&inst_id)?.active_skin = StableId::new(BLUEPRINT_SKIN_A_ID);
    let mesh = build_skinned_mesh(&skeleton, &world, &pieces)?;
    state.definition_mut(&def_id)?.skinned_mesh = Some(mesh);

    // C11 → C08 baked clips: idle breathing + walk gait (active).
    let idle = MotionGenerator::idle(&skeleton, Some(&joint_limits), IdleParams::default())?
        .bake("idle", 30.0)?;
    state.instance_mut(&inst_id)?.clips.push(idle);
    state.generate_walk_clip("walk")?;
    state.refresh_compat_view();
    state.validate()?;
    let (colliders, collider_bindings) =
        blueprint_colliders(&skeleton, params.rig_params.size, params.build)?;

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
            template_slug: RigTemplateKind::Biped.slug().to_string(),
            coat_marking: "none".to_string(),
            head_ornament: "none".to_string(),
        },
        colliders,
        collider_bindings,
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
    // TASK-258: slots/skins live on the canonical selected
    // definition; the active skin on the selected instance.
    let Some((def_id, active)) = state
        .selected_pair()
        .map(|(def, inst)| (def.id.clone(), inst.active_skin.clone()))
    else {
        return Err(CharacterBlueprintError::Invalid(
            "blueprint state carries no canonical rig selection".to_string(),
        ));
    };
    if state.definition(&def_id)?.slot_rig.slot(slot_id).is_none() {
        return Err(CharacterBlueprintError::Invalid(format!(
            "unknown slot '{slot_id}'"
        )));
    }
    if let Some(att) = &attachment {
        if state
            .definition(&def_id)?
            .slot_rig
            .attachment(att)
            .is_none()
        {
            return Err(CharacterBlueprintError::Invalid(format!(
                "unknown attachment '{att}' (not in the slot rig catalog)"
            )));
        }
    }
    {
        let def = state.definition_mut(&def_id)?;
        let skin = def
            .slot_rig
            .skin_mut(&active)
            .ok_or_else(|| CharacterBlueprintError::Invalid(format!("unknown skin '{active}'")))?;
        let mut entry = skin.entry(slot_id).cloned().unwrap_or_default();
        entry.attachment = attachment;
        skin.set_entry(slot_id.clone(), entry);
    }
    state.refresh_compat_view();
    state.validate()?;
    Ok(())
}

/// Register a *variant* of a generated blueprint (TASK-241):
/// a new rig instance sharing the blueprint's one definition
/// (TASK-235 — the skeleton/slot rig/skinned mesh are registered
/// once, never copied), showing `skin_id` instead of the source
/// instance's skin and carrying copies of the source instance's
/// clips (clips are per-instance state; each variant then edits
/// its own timeline independently). The new instance is selected
/// afterwards, like [`RigStudioState::add_instance`]. An unknown
/// skin or a duplicate instance id fails loud and leaves `state`
/// untouched (snapshot/restore, same contract as
/// [`substitute_slot_attachment`]).
pub fn add_blueprint_variant(
    state: &mut RigStudioState,
    instance_id: StableId,
    skin_id: &StableId,
) -> Result<StableId, CharacterBlueprintError> {
    let snapshot = state.clone();
    match add_blueprint_variant_inner(state, &instance_id, skin_id) {
        Ok(()) => Ok(instance_id),
        Err(error) => {
            *state = snapshot;
            Err(error)
        }
    }
}

fn add_blueprint_variant_inner(
    state: &mut RigStudioState,
    instance_id: &StableId,
    skin_id: &StableId,
) -> Result<(), CharacterBlueprintError> {
    // Source = currently selected instance (fallback: first).
    let source = state
        .selected_instance
        .clone()
        .and_then(|id| state.instances.iter().find(|i| i.id == id).cloned())
        .or_else(|| state.instances.first().cloned())
        .ok_or_else(|| {
            CharacterBlueprintError::Invalid(
                "blueprint state carries no rig instance to variant from".to_string(),
            )
        })?;
    let definition_id = source.definition_id.clone();
    let definition = state.definition(&definition_id)?.clone();
    if !definition.slot_rig.skins.iter().any(|s| &s.id == skin_id) {
        return Err(CharacterBlueprintError::Invalid(format!(
            "unknown blueprint skin '{skin_id}' in definition '{definition_id}'"
        )));
    }
    state.add_instance(&definition_id, instance_id.clone())?;
    // add_instance selected the new instance (TASK-258): the
    // variant's canonical entry is its working state from here.
    state.set_active_skin(skin_id)?;
    {
        let inst = state.instance_mut(instance_id)?;
        inst.clips.extend(source.clips.iter().cloned());
        inst.active_clip = source.active_clip.clone();
        // TASK-785: a variant of a recipe-generated instance keeps
        // the same verifiable origin (same definition, same output).
        inst.character_origin = source.character_origin.clone();
    }
    state.refresh_compat_view();
    state.validate()?;
    Ok(())
}

/// Convenience: apply a generated blueprint to a document through
/// the same `extension_data` writes `Command::SetRigStudioState`
/// / `SetPhysicsStudioState` perform (the command/processor path
/// is the undoable gate; this helper is for headless composition
/// and tests). The composed colliders are *upserted* into the
/// document's existing Physics Studio store by their
/// deterministic ids, so reapplying a regenerated blueprint
/// replaces its colliders instead of duplicating them; unrelated
/// colliders already in the document are preserved.
pub fn apply_blueprint_to_document(doc: &mut SceneDocument, outcome: &CharacterBlueprintOutcome) {
    doc.set_rig_studio(Some(outcome.state.clone()));
    let mut physics = doc.physics_studio().unwrap_or_default();
    for collider in &outcome.colliders {
        // Generated colliders validated as a set at composition
        // time, so upsert cannot reject them; a hand-mutated
        // outcome collider fails loud here instead of vanishing.
        physics
            .upsert_collider(collider.clone())
            .expect("blueprint colliders validated at composition");
    }
    doc.set_physics_studio(Some(physics));
}

/// Outcome of [`instantiate_character_from_recipe`]: the next
/// validated studio state plus the identities it created.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterInstantiation {
    /// Next studio state (generated instance selected, origin
    /// stamped). The caller commits it (e.g. through the
    /// `SetRigStudioState` envelope); this function writes
    /// nothing itself.
    pub state: RigStudioState,
    /// Definition the new instance references (reused when an
    /// identical blueprint definition is already registered,
    /// fingerprint-suffixed otherwise — never overwritten).
    pub definition_id: StableId,
    /// New instance identity (derived from the output
    /// fingerprint, uniquified against the current state).
    pub instance_id: StableId,
    /// Origin record stamped on the new instance.
    pub origin: CharacterOrigin,
}

/// Place a generated definition into `next` without ever
/// overwriting a different definition registered under the same
/// id: an equal definition is reused; a colliding id gains the
/// output-fingerprint suffix (then a counter). Returns the id
/// the instance must reference.
fn place_generated_definition(
    next: &mut RigStudioState,
    generated: &crate::rig_studio::RigDefinition,
    fingerprint: &str,
) -> StableId {
    let base = generated.id.as_str().to_string();
    let short: String = fingerprint.chars().take(8).collect();
    let mut candidate = base.clone();
    let mut suffix = 1u32;
    // Definition equality ignores the id itself: a suffixed
    // placement of the same generated content must be recognized
    // as reusable on a later instantiation of the same recipe.
    let same_content = |existing: &crate::rig_studio::RigDefinition| {
        existing.skeleton == generated.skeleton
            && existing.slot_rig == generated.slot_rig
            && existing.joint_limits == generated.joint_limits
            && existing.skinned_mesh == generated.skinned_mesh
    };
    loop {
        match next
            .definitions
            .iter()
            .find(|existing| existing.id.as_str() == candidate)
        {
            Some(existing) if same_content(existing) => return existing.id.clone(),
            Some(_) => {
                suffix += 1;
                candidate = if suffix == 2 {
                    format!("{base}_r{short}")
                } else {
                    format!("{base}_r{short}_{suffix}")
                };
            }
            None => {
                let mut placed = generated.clone();
                placed.id = StableId::new(candidate.clone());
                next.definitions.push(placed);
                return StableId::new(candidate);
            }
        }
    }
}

/// Derive a fresh instance id for a generated blueprint:
/// `character_<fingerprint-prefix>`, uniquified with a numeric
/// suffix against the instances already registered.
fn derive_character_instance_id(state: &RigStudioState, fingerprint: &str) -> StableId {
    let short: String = fingerprint.chars().take(8).collect();
    let base = format!("character_{short}");
    let mut candidate = base.clone();
    let mut suffix = 1u32;
    while state
        .instances
        .iter()
        .any(|inst| inst.id.as_str() == candidate)
    {
        suffix += 1;
        candidate = format!("{base}_{suffix}");
    }
    StableId::new(candidate)
}

/// Instantiate one high-level [`CharacterRecipe`] into a studio
/// state (TASK-785): generate the blueprint candidate, then
/// merge its definition + instance into `current` (or start from
/// the candidate when `current` is `None`), stamp the
/// [`CharacterOrigin`] on the new instance and select it.
///
/// Pure and atomic: `current` is borrowed, every failure
/// (recipe mismatch, generation rejection, final validation)
/// returns `Err` before any state is handed back, so a refused
/// instantiation — including one whose optional inputs are
/// absent (seedless palette override, unknown kit) — leaves the
/// caller's state byte-identical with no partial definition or
/// instance. Re-instantiating the same recipe reuses the equal
/// definition (TASK-235 sharing) and adds an independent
/// instance; a different recipe never replaces an existing
/// definition, even under a colliding skeleton-derived id.
///
/// The composed physics colliders of the candidate are not
/// applied here (the rig envelope commits rig state only);
/// headless callers use [`apply_blueprint_to_document`] for the
/// combined rig + Physics Studio write.
pub fn instantiate_character_from_recipe(
    current: Option<&RigStudioState>,
    recipe: &CharacterRecipe,
) -> Result<CharacterInstantiation, CharacterBlueprintError> {
    recipe.validate()?;
    let outcome = generate_character_blueprint(&recipe.blueprint_params())?;
    let fingerprint = crate::rig_contract::rig_revision(&outcome.state);
    let origin = CharacterOrigin::from_recipe(recipe, &fingerprint);
    let generated_def = outcome.state.definitions.first().cloned().ok_or_else(|| {
        CharacterBlueprintError::Invalid(
            "generated blueprint carries no rig definition".to_string(),
        )
    })?;
    let generated_inst = outcome.state.instances.first().cloned().ok_or_else(|| {
        CharacterBlueprintError::Invalid("generated blueprint carries no rig instance".to_string())
    })?;

    let mut next = match current {
        None => outcome.state.clone(),
        Some(existing) => {
            let mut merged = existing.clone().normalized();
            let definition_id =
                place_generated_definition(&mut merged, &generated_def, &fingerprint);
            let instance_id = derive_character_instance_id(&merged, &fingerprint);
            let mut inst = generated_inst.clone();
            inst.id = instance_id.clone();
            inst.definition_id = definition_id.clone();
            inst.character_origin = Some(origin.clone());
            merged.instances.push(inst);
            merged.selected_instance = Some(instance_id.clone());
            merged
        }
    };
    if current.is_none() {
        if let Some(inst) = next.instances.first_mut() {
            inst.character_origin = Some(origin.clone());
        }
    }
    next.refresh_compat_view();
    next.validate()?;
    let (definition_id, instance_id) = match next.selected_pair() {
        Some((def, inst)) => (def.id.clone(), inst.id.clone()),
        None => {
            return Err(CharacterBlueprintError::Invalid(
                "instantiated character state carries no selected instance".to_string(),
            ));
        }
    };
    Ok(CharacterInstantiation {
        state: next,
        definition_id,
        instance_id,
        origin,
    })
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
        // Unsupported template (TASK-241: quadruped is now the
        // supported creature; serpentine stays loud).
        let mut p = CharacterBlueprintParams::biped(1);
        p.template = RigTemplateKind::Serpentine;
        assert_eq!(
            generate_character_blueprint(&p),
            Err(CharacterBlueprintError::UnsupportedTemplate(
                RigTemplateKind::Serpentine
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

    // ── TASK-241: creature, composed physics, shared-rig variants ──

    fn creature(seed: u64) -> CharacterBlueprintOutcome {
        generate_character_blueprint(&CharacterBlueprintParams::creature(seed)).unwrap()
    }

    #[test]
    fn creature_generates_valid_bundle_with_coat_layers_mesh_clips_and_physics() {
        let out = creature(42);
        let state = &out.state;
        state.validate().unwrap();
        for role in [
            BoneRoleKind::Chest,
            BoneRoleKind::Head,
            BoneRoleKind::UpperLeg,
            BoneRoleKind::LowerLeg,
            BoneRoleKind::Paw,
            BoneRoleKind::Tail,
        ] {
            assert!(!state.skeleton.bones_by_role(role).is_empty(), "{role:?}");
        }
        assert!(state.slot_rig.slot(&sid(HEAD_ORNAMENT_SLOT_ID)).is_some());
        assert!(state.slot_rig.slot(&sid("slot_marking_chest")).is_some());
        assert_eq!(state.slot_rig.skins.len(), 2);
        assert_eq!(state.active_skin, sid(BLUEPRINT_SKIN_A_ID));
        let mesh = state.skinned_mesh.as_ref().unwrap();
        assert!(mesh.mesh.vertices.len() > state.skeleton.bones.len());
        mesh.validate_against(&state.skeleton).unwrap();
        let names: Vec<&str> = state.clips.iter().map(|c| c.name.as_str()).collect();
        assert!(
            names.contains(&"idle") && names.contains(&"walk"),
            "{names:?}"
        );
        assert_eq!(state.active_clip.as_deref(), Some("walk"));
        assert_eq!(out.report.template_slug, "quadruped");
        assert!(["none", "patch", "saddle"].contains(&out.report.coat_marking.as_str()));
        assert!(["ears", "horns", "bare"].contains(&out.report.head_ornament.as_str()));
        // Physics composed by reference: one collider per bone,
        // bindings parallel, whole set a valid Physics Studio.
        assert_eq!(out.colliders.len(), state.skeleton.bones.len());
        assert_eq!(out.collider_bindings.len(), state.skeleton.bones.len());
        for (binding, collider) in out.collider_bindings.iter().zip(&out.colliders) {
            assert_eq!(binding.collider, collider.id);
            assert!(state.skeleton.bone(&binding.bone).is_some());
            assert_eq!(
                binding.collider.as_str(),
                format!("collider_blueprint_{}", binding.bone.as_str())
            );
            assert!(collider.area() > 0.0, "collider {} area", collider.id);
        }
        PhysicsStudioState {
            version: crate::physics::PHYSICS_STUDIO_FORMAT_VERSION,
            colliders: out.colliders.clone(),
        }
        .validate()
        .unwrap();
    }

    #[test]
    fn creature_determinism_and_seed_variation_keeps_structure() {
        let a = creature(7);
        let b = creature(7);
        assert_eq!(a.state, b.state);
        assert_eq!(a.colliders, b.colliders);
        assert_eq!(a.report, b.report);
        let outcomes: Vec<_> = (1..=8u64).map(creature).collect();
        let first = &outcomes[0].state;
        for other in &outcomes[1..] {
            assert_eq!(bone_ids(&other.state), bone_ids(first));
            assert_eq!(slot_ids(&other.state), slot_ids(first));
            assert_eq!(rest_fk(&other.state), rest_fk(first));
        }
        let choices: HashSet<(usize, String, String)> = outcomes
            .iter()
            .map(|o| {
                (
                    o.report.palette_index,
                    o.report.coat_marking.clone(),
                    o.report.head_ornament.clone(),
                )
            })
            .collect();
        assert!(
            choices.len() > 1,
            "seed must vary creature appearance: {choices:?}"
        );
    }

    #[test]
    fn composed_physics_applies_upserts_and_rebakes_in_document() {
        let out = bp(42);
        assert_eq!(out.colliders, bp(42).colliders, "physics deterministic");
        let mut doc = SceneDocument::default();
        apply_blueprint_to_document(&mut doc, &out);
        let physics = doc.physics_studio().expect("physics applied");
        assert_eq!(physics.colliders.len(), out.colliders.len());
        assert_eq!(doc.rig_studio().unwrap(), out.state);
        // Reapplying the same blueprint upserts, never duplicates.
        apply_blueprint_to_document(&mut doc, &out);
        assert_eq!(
            doc.physics_studio().unwrap().colliders.len(),
            out.colliders.len()
        );
        // GUI-style edit: widen one capsule source, the baked
        // snapshot stays stale until an explicit rebake.
        let mut physics = doc.physics_studio().unwrap();
        let chest_id = sid("collider_blueprint_chest");
        let area_before = physics.get_collider(&chest_id).unwrap().area();
        {
            let collider = physics
                .colliders
                .iter_mut()
                .find(|c| c.id == chest_id)
                .unwrap();
            if let crate::physics::ColliderSource::Capsule { radius, .. } = &mut collider.source {
                *radius *= 1.5;
            } else {
                panic!("chest collider must be a capsule");
            }
            assert!(collider.is_stale(), "edited source without rebake is stale");
        }
        physics.rebake_collider(&chest_id).unwrap();
        let collider = physics.get_collider(&chest_id).unwrap();
        assert!(!collider.is_stale());
        assert!(
            collider.area() > area_before,
            "rebake must reflect wider capsule"
        );
        // Behaviour: two copies of the same capsule overlap ⇒
        // a Blocking contact through the existing physics rules.
        let twin = AuthoredCollider::bake(
            sid("collider_blueprint_chest_twin"),
            None,
            crate::physics::ColliderRole::Solid,
            crate::physics::PhysicsMaterial::default(),
            crate::physics::CollisionFilter::permissive(crate::physics::LAYER_PLAYER).unwrap(),
            collider.source.clone(),
            crate::physics::BakeOptions::default(),
        )
        .unwrap();
        let contacts = crate::physics::find_contacts(&[collider.clone(), twin]);
        assert_eq!(contacts.len(), 1);
        assert!(contacts[0].is_blocking());
    }

    #[test]
    fn variants_share_one_definition_independent_skin_clips_and_pose() {
        let mut state = bp(42).state;
        let def_id = state.definitions[0].id.clone();
        let source_id = state.instances[0].id.clone();
        let source_clips = state.instances[0].clips.clone();
        add_blueprint_variant(&mut state, sid("hero_b"), &sid(BLUEPRINT_SKIN_B_ID)).unwrap();
        assert_eq!(state.definitions.len(), 1, "one definition registered once");
        assert_eq!(state.instances.len(), 2);
        assert!(state.instances.iter().all(|i| i.definition_id == def_id));
        assert_eq!(state.selected_instance.as_ref(), Some(&sid("hero_b")));
        let variant = state.instance(&sid("hero_b")).unwrap();
        assert_eq!(variant.active_skin, sid(BLUEPRINT_SKIN_B_ID));
        assert_eq!(
            variant.clips, source_clips,
            "variant carries the source clips"
        );
        assert_eq!(variant.active_clip.as_deref(), Some("walk"));
        // Source instance untouched (skin A, original clips).
        let source = state.instance(&source_id).unwrap();
        assert_eq!(source.active_skin, sid(BLUEPRINT_SKIN_A_ID));
        // Pose independence: rotating the variant's forearm
        // moves only the variant's FK.
        let src_fk_before = state.instance_world_positions(&source_id).unwrap();
        state
            .set_bone_rotation(&sid("forearm_left"), 0.6, 0.0)
            .unwrap();
        assert_eq!(
            state.instance_world_positions(&source_id).unwrap(),
            src_fk_before
        );
        assert_ne!(
            state.instance_world_positions(&sid("hero_b")).unwrap()[&sid("hand_left")],
            src_fk_before[&sid("hand_left")]
        );
        // Clip independence: editing the variant's walk key
        // leaves the source instance's clip bytes unchanged.
        let track = state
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
        let source_after = state.instance(&source_id).unwrap();
        assert_eq!(source_after.clips, source_clips);
        // Unknown skin / duplicate id fail loud, state untouched.
        let snapshot = state.clone();
        assert!(matches!(
            add_blueprint_variant(&mut state, sid("hero_c"), &sid("skin_nope")),
            Err(CharacterBlueprintError::Invalid(_))
        ));
        assert_eq!(state, snapshot);
        assert!(
            add_blueprint_variant(&mut state, sid("hero_b"), &sid(BLUEPRINT_SKIN_B_ID)).is_err()
        );
        assert_eq!(state, snapshot);
        state.validate().unwrap();
    }

    #[test]
    fn creature_variant_shares_its_definition_too() {
        let mut state = creature(5).state;
        add_blueprint_variant(&mut state, sid("beast_b"), &sid(BLUEPRINT_SKIN_B_ID)).unwrap();
        assert_eq!(state.definitions.len(), 1);
        assert_eq!(state.instances.len(), 2);
        assert!(
            state
                .instances
                .iter()
                .all(|i| i.definition_id == state.definitions[0].id)
        );
        state.validate().unwrap();
    }
}
