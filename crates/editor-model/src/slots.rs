//! Slots, attachments and skins (TASK-212, composable-studio C06).
//!
//! The drawing layer over the C04/C05 rig
//! ([`Skeleton`](crate::rig::Skeleton), [`evaluate_fk`](crate::rig::evaluate_fk),
//! pipeline [`solve_rig`](crate::rig_ik::solve_rig) output consumed as an
//! ordinary [`Pose`](crate::rig::Pose)): each bone carries named
//! **slots**, each slot holds one active **attachment** per **skin**, and
//! swapping skins changes only what a slot draws — never the rig, the
//! pose, or any identity. Skinning *weighted by vertex* is C07; every
//! attachment here is **rigid**: it follows the single world affine of
//! its bone composed with its C01
//! [`RigAttachment`](crate::composition::RigAttachment) placement.
//!
//! ## Model
//!
//! - [`Slot`]: stable identity, authoring name, the bone it anchors to,
//!   a base draw order and a base tint ([`Color`](crate::document::Color)).
//! - [`Attachment`]: stable identity, name, a [`AttachmentKind`] and the
//!   [`RigAttachment`] placement mapping attachment-local coordinates
//!   into the anchor bone's local (rig) space. Attachments live in one
//!   catalog ([`SlotRig::attachments`]) and are shared across skins by
//!   id — a sword mesh authored once serves every skin that names it.
//! - [`AttachmentKind`]: `Region` (a C03 [`MeshGeometry`]), `Point` (a
//!   local marker position), `Path` (a C03 [`Path2D`]), `Bounding` (a
//!   C03 [`ColliderPolygon`] for collision/detection) and `Clipping`
//!   (a collider polygon plus the slots it clips).
//! - [`Skin`]: a named set of [`SkinEntry`] keyed by slot id. An entry
//!   names the active attachment (`None` hides the slot in this skin)
//!   and may override the slot's tint and/or draw order. Slots absent
//!   from a skin are hidden in it. A skin never references bones or
//!   poses: possessions change, the skeleton does not.
//! - [`SlotRig`]: the versioned container (slots + attachment catalog
//!   + skins), serde roundtripped under [`SLOT_SKIN_FORMAT_VERSION`].
//!
//! ## Evaluation: one function, every profile
//!
//! [`evaluate_slots`] resolves a skin against a skeleton + pose:
//! `world(slot) = FK(bone) ∘ placement(attachment)` with the shared C03
//! [`Affine2D`] composition (headless == preview by construction: the
//! Bevy seam parents slot entities under their bone entities with the
//! placement as the local `Transform`, so native propagation computes
//! the same product — asserted by `editor-bevy --test rig_slots`).
//! Skin swap invariance is structural, not a runtime promise: skin
//! selection is an evaluation *input* read through `&` references, FK
//! is computed from skeleton + pose alone, and this module has no code
//! path that mutates either — the focal test asserts the evaluated FK
//! map, slot/bone ids and pose are bit-identical across a swap.
//!
//! ## Draw order
//!
//! Effective draw order is per-slot (skin entry override wins over the
//! slot base) and must be **unique among the slots visible in a skin**
//! ([`SlotError::DuplicateDrawOrder`] otherwise — ties would make paint
//! order depend on iteration order, so the model refuses them loudly).
//! Evaluation returns slots sorted ascending by effective order; later
//! entries paint on top of earlier ones. The Bevy seam encodes this
//! rank into the slot entity's local `z` so the 2D sorter reproduces
//! the same global order across bones.
//!
//! ## Clipping
//!
//! A visible `Clipping` attachment clips every slot named in its
//! `clipped_slots` (its own slot excluded — self-clipping is an error):
//! a world point of a clipped slot is visible only when it lies inside
//! *every* active clipper's world polygon (intersection semantics for
//! stacked clippers), answered by
//! [`SlotEvaluation::is_point_visible`] with C03 containment. Clipping
//! and bounding attachments themselves draw no pixels. **Pixel-level
//! clipping in Bevy is NOT_RUN in this slice** (declared, never
//! passed): Bevy 0.20 `Mesh2d` + `ColorMaterial` expose no
//! stencil/scissor clip for an arbitrary world polygon — that needs a
//! custom `Material2d` shader pipeline the preview plugin set does not
//! register, and CPU-side concave clipping of region meshes is not
//! implemented here. The model membership above is exact; turning it
//! into fragments is the named follow-up, not a silent gap.
//!
//! ## Shear decision: absorbed, pinned by test
//!
//! `FK(bone) ∘ placement` can shear when an ancestor bone scales
//! non-uniformly and an intermediate bone rotates (a TRS chain whose
//! product is not a TRS). This slice **absorbs** shear: the slot world
//! affine is the full composed [`Affine2D`], mirroring how the bones
//! themselves already compose under C04 FK and how Bevy's hierarchy
//! propagation composes `Transform`s — rejecting shear only for slots
//! would make attachments stricter than the bones carrying them, and a
//! decomposing re-projection would silently move authored geometry.
//! Consequence, authored knowingly: region/path geometry shears under
//! anisotropic rotated ancestors (the standard FK behaviour). The
//! decision is pinned by a test with hard-coded matrix expectations
//! (`shear_from_nonuniform_ancestor_is_absorbed_not_rejected`) and by
//! the Bevy witness comparing `GlobalTransform` against the pure
//! composed affine under the same rig.
//!
//! ## Format and surface parity
//!
//! All types are serde-serializable with stable ids end to end
//! (roundtrip fixture-tested). No GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode
//! op is wired in this slice — those surfaces are **NOT_RUN**
//! (declared, not silently passed): the human Studio is C12/TASK-218,
//! and the shared contract here (typed model + pure evaluation + Bevy
//! spawn seam) is what that surface will convert through, mirroring
//! the C01–C05 stance. Pixel probes (clipping fragments, overlap paint
//! order) are likewise **NOT_RUN**: the offscreen harness crate does
//! not depend on `editor-bevy` by design, so probing these spawns
//! would require widening the crate graph or duplicating the seam —
//! disproportionate for one probe; the structural Bevy test asserts
//! parentage, composed affines, `z` paint rank and tint materials in a
//! real `App` instead.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::composition::{Placement, RigAttachment};
use crate::document::{Color, Vec2};
use crate::geometry::{
    Affine2D, ColliderPolygon, GeometryError, MeshGeometry, Path2D, PathCommand,
    contour_contains_point, signed_area,
};
use crate::ids::StableId;
use crate::rig::{Pose, RigError, Skeleton, evaluate_fk_with_root};

/// Current serialized format version for [`SlotRig`]. Bump only on a
/// breaking shape change; [`SlotRig::validate_against`] rejects any
/// other version explicitly.
pub const SLOT_SKIN_FORMAT_VERSION: u32 = 1;

fn default_format_version() -> u32 {
    SLOT_SKIN_FORMAT_VERSION
}

/// Errors from slot/skin construction, validation and evaluation.
/// Every variant is loud: unknown references, duplicate draw orders
/// and degenerate geometry fail instead of being guessed at.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum SlotError {
    /// The skeleton/pose failed C04 validation (via FK).
    #[error("rig error: {0}")]
    Rig(#[from] RigError),
    /// A geometry payload failed C03 validation.
    #[error("geometry error: {0}")]
    Geometry(#[from] GeometryError),
    /// The slot rig declares a format version this build rejects.
    #[error("unsupported slot/skin format version: {0} (expected {SLOT_SKIN_FORMAT_VERSION})")]
    UnsupportedVersion(u32),
    /// Two slots share one [`StableId`].
    #[error("duplicate slot id: {0}")]
    DuplicateSlot(StableId),
    /// Two attachments share one [`StableId`].
    #[error("duplicate attachment id: {0}")]
    DuplicateAttachment(StableId),
    /// Two skins share one [`StableId`].
    #[error("duplicate skin id: {0}")]
    DuplicateSkin(StableId),
    /// A slot anchors to a bone the skeleton does not carry.
    #[error("slot {slot} anchors to unknown bone {bone}")]
    UnknownBone {
        /// Slot carrying the dangling anchor.
        slot: StableId,
        /// The missing bone id.
        bone: StableId,
    },
    /// A skin entry (or a lookup) names a slot the set does not carry.
    #[error("unknown slot: {0}")]
    UnknownSlot(StableId),
    /// A skin entry names an attachment the catalog does not carry.
    #[error("skin {skin} slot {slot} references unknown attachment {attachment}")]
    UnknownAttachment {
        /// Skin carrying the dangling reference.
        skin: StableId,
        /// Slot the entry belongs to.
        slot: StableId,
        /// The missing attachment id.
        attachment: StableId,
    },
    /// Evaluation names a skin the set does not carry.
    #[error("unknown skin: {0}")]
    UnknownSkin(StableId),
    /// Two slots share one base draw order, or two visible slots
    /// share one effective draw order in a skin. Paint order must be
    /// a total order. `skin: None` marks a base-order collision.
    #[error("duplicate draw order {order} (skin {skin:?}): slots {first} and {second}")]
    DuplicateDrawOrder {
        /// The colliding effective draw order.
        order: i32,
        /// Skin in which the collision occurs, or `None` for a
        /// base-order collision between slots.
        skin: Option<StableId>,
        /// First slot (authoring order) carrying the order.
        first: StableId,
        /// Second slot carrying the same order.
        second: StableId,
    },
    /// A slot payload is invalid (tint out of range, …).
    #[error("invalid slot {slot}: {detail}")]
    InvalidSlot {
        /// Offending slot.
        slot: StableId,
        /// Human-readable detail.
        detail: String,
    },
    /// An attachment payload is invalid (bad placement, degenerate
    /// geometry, dangling/duplicate clip targets, …).
    #[error("invalid attachment {attachment}: {detail}")]
    InvalidAttachment {
        /// Offending attachment.
        attachment: StableId,
        /// Human-readable detail.
        detail: String,
    },
    /// An active clipping attachment lists its own slot as clipped.
    #[error("clipping slot {slot} (attachment {attachment}) clips itself")]
    ClippingSelfReference {
        /// Slot holding the clipping attachment.
        slot: StableId,
        /// The clipping attachment.
        attachment: StableId,
    },
}

/// One drawing slot: a named anchor on one bone with a base draw
/// order and tint. Skins override attachment/tint/order per slot;
/// the slot's own id and bone never change across skins.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    /// Stable identity of the slot (the only slot id; swaps never mint).
    pub id: StableId,
    /// Human-readable slot name (display only; never used as a key).
    pub name: String,
    /// Bone this slot anchors to (must exist in the [`Skeleton`]).
    pub bone: StableId,
    /// Base paint order (ascending; later paints on top). Must be
    /// unique across slots — see the module draw-order contract.
    pub draw_order: i32,
    /// Base tint; a skin entry tint replaces it wholesale.
    pub tint: Color,
}

impl Slot {
    /// A slot anchored to `bone` with the given base order and tint.
    pub fn new(
        id: StableId,
        name: impl Into<String>,
        bone: StableId,
        draw_order: i32,
        tint: Color,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            bone,
            draw_order,
            tint,
        }
    }

    /// Validate intrinsic payload: tint components finite in `[0, 1]`.
    pub fn validate(&self) -> Result<(), SlotError> {
        validate_tint(&self.tint).map_err(|detail| SlotError::InvalidSlot {
            slot: self.id.clone(),
            detail,
        })
    }
}

fn validate_tint(tint: &Color) -> Result<(), String> {
    for (label, v) in [("r", tint.r), ("g", tint.g), ("b", tint.b), ("a", tint.a)] {
        if !v.is_finite() || !(0.0..=1.0).contains(&v) {
            return Err(format!(
                "tint component {label}={v} must be finite and within [0, 1]"
            ));
        }
    }
    Ok(())
}

/// The drawable (or functional) payload of an [`Attachment`], in
/// attachment-local coordinates: the attachment's
/// [`RigAttachment`](crate::composition::RigAttachment) placement
/// maps these into the anchor bone's local space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttachmentKind {
    /// A filled region: the C03 triangle mesh a consumer renders.
    Region {
        /// Triangle mesh (vertices + `u32` indices), attachment-local.
        mesh: MeshGeometry,
    },
    /// A marker point (grip, socket, sensor anchor…), local coords.
    Point {
        /// Marker position in attachment-local coordinates.
        position: Vec2,
    },
    /// A path the consumer strokes/fills, attachment-local.
    Path {
        /// Authored path commands, attachment-local.
        path: Path2D,
    },
    /// A bounding polygon for collision/detection (draws nothing).
    Bounding {
        /// Simple polygon (≥ 3 points, non-zero area), local coords.
        polygon: ColliderPolygon,
    },
    /// A clipping region (draws nothing): world points of every
    /// listed slot show only inside this polygon (see module docs).
    Clipping {
        /// Simple polygon (≥ 3 points, non-zero area), local coords.
        polygon: ColliderPolygon,
        /// Slots this clipper clips when active. Must name existing
        /// slots, without duplicates; the holding slot may not list
        /// itself (checked at evaluation, when the holder is known).
        clipped_slots: Vec<StableId>,
    },
}

/// One named attachment in the catalog: payload + placement into its
/// anchor bone. The same attachment may serve many slots/skins.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attachment {
    /// Stable identity of the attachment (skin entries name this).
    pub id: StableId,
    /// Human-readable attachment name (display only).
    pub name: String,
    /// Payload in attachment-local coordinates.
    pub kind: AttachmentKind,
    /// Maps attachment-local points into the anchor bone's local
    /// (rig) space: `bone_point = offset + R·S·local`.
    pub placement: RigAttachment,
}

impl Attachment {
    /// An attachment with the given payload and placement.
    pub fn new(
        id: StableId,
        name: impl Into<String>,
        kind: AttachmentKind,
        placement: RigAttachment,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            kind,
            placement,
        }
    }

    /// The placement affine (attachment-local → bone-local), via the
    /// shared C03 [`Affine2D::from_placement`] — the same matrix
    /// [`RigAttachment::to_rig`](crate::composition::RigAttachment::to_rig)
    /// applies point-wise.
    pub fn placement_affine(&self) -> Affine2D {
        rig_attachment_affine(&self.placement)
    }

    /// Validate the placement and payload intrinsically (cross-slot
    /// clip targets are checked by [`SlotRig::validate_against`]).
    pub fn validate(&self) -> Result<(), SlotError> {
        let bad = |detail: &str| SlotError::InvalidAttachment {
            attachment: self.id.clone(),
            detail: detail.to_string(),
        };
        let p = &self.placement;
        if !p.offset.x.is_finite()
            || !p.offset.y.is_finite()
            || !p.rotation_rad.is_finite()
            || !p.scale.x.is_finite()
            || !p.scale.y.is_finite()
            || p.scale.x == 0.0
            || p.scale.y == 0.0
        {
            return Err(bad("placement must be finite with non-zero scale"));
        }
        match &self.kind {
            AttachmentKind::Region { mesh } => {
                if mesh.indices.len() % 3 != 0 {
                    return Err(bad("region mesh index count must be a multiple of 3"));
                }
                if mesh.indices.is_empty() {
                    return Err(bad("region mesh must contain at least one triangle"));
                }
                if mesh
                    .vertices
                    .iter()
                    .any(|v| !v.x.is_finite() || !v.y.is_finite())
                {
                    return Err(bad("region mesh vertices must be finite"));
                }
                let n = mesh.vertices.len() as u32;
                if mesh.indices.iter().any(|&i| i >= n) {
                    return Err(bad("region mesh index out of range"));
                }
            }
            AttachmentKind::Point { position } => {
                if !position.x.is_finite() || !position.y.is_finite() {
                    return Err(bad("point position must be finite"));
                }
            }
            AttachmentKind::Path { path } => {
                if path.commands.is_empty() {
                    return Err(bad("path attachment must not be empty"));
                }
                let finite = |v: &Vec2| v.x.is_finite() && v.y.is_finite();
                let ok = path.commands.iter().all(|c| match c {
                    PathCommand::MoveTo(p) | PathCommand::LineTo(p) => finite(p),
                    PathCommand::QuadTo { control, end } => finite(control) && finite(end),
                    PathCommand::CubicTo { c1, c2, end } => finite(c1) && finite(c2) && finite(end),
                    PathCommand::Close => true,
                });
                if !ok {
                    return Err(bad("path commands must be finite"));
                }
            }
            AttachmentKind::Bounding { polygon } => validate_polygon(&polygon).map_err(bad)?,
            AttachmentKind::Clipping {
                polygon,
                clipped_slots,
            } => {
                validate_polygon(polygon).map_err(bad)?;
                let mut seen: BTreeSet<&StableId> = BTreeSet::new();
                for slot in clipped_slots {
                    if !seen.insert(slot) {
                        return Err(bad("clipped_slots contains a duplicate slot"));
                    }
                }
            }
        }
        Ok(())
    }
}

fn validate_polygon(polygon: &ColliderPolygon) -> Result<(), &'static str> {
    if polygon.points.len() < 3 {
        return Err("polygon needs at least 3 points");
    }
    if polygon
        .points
        .iter()
        .any(|p| !p.x.is_finite() || !p.y.is_finite())
    {
        return Err("polygon points must be finite");
    }
    if signed_area(&polygon.points).abs() <= 1e-9 {
        return Err("polygon must enclose non-zero area");
    }
    Ok(())
}

/// The placement affine of a [`RigAttachment`] (attachment-local →
/// bone-local rig space), built from the C01 shape so evaluation and
/// [`RigAttachment::to_rig`](crate::composition::RigAttachment::to_rig)
/// agree by construction.
pub fn rig_attachment_affine(attachment: &RigAttachment) -> Affine2D {
    Affine2D::from_placement(&Placement {
        translation: attachment.offset,
        rotation_rad: attachment.rotation_rad,
        scale: attachment.scale,
    })
}

/// What one slot shows in one skin. `attachment: None` hides the
/// slot; absent tint/order overrides keep the slot's base values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SkinEntry {
    /// Active attachment (catalog id), or `None` = slot hidden.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment: Option<StableId>,
    /// Tint override replacing the slot base tint wholesale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<Color>,
    /// Draw-order override replacing the slot base order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draw_order: Option<i32>,
}

impl SkinEntry {
    /// An entry showing `attachment` with base tint and order.
    pub fn showing(attachment: StableId) -> Self {
        Self {
            attachment: Some(attachment),
            tint: None,
            draw_order: None,
        }
    }

    /// An entry hiding the slot in this skin.
    pub fn hidden() -> Self {
        Self::default()
    }
}

/// A named skin: per-slot entries keyed by slot id. Slots absent
/// from the map are hidden in this skin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Skin {
    /// Stable identity of the skin.
    pub id: StableId,
    /// Human-readable skin name (display only; ids are the keys).
    pub name: String,
    /// Entries keyed by slot id (sorted, authoring-independent).
    pub entries: BTreeMap<StableId, SkinEntry>,
}

impl Skin {
    /// An empty skin (every slot hidden).
    pub fn new(id: StableId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            entries: BTreeMap::new(),
        }
    }

    /// Set (replace) the entry for one slot.
    pub fn set_entry(&mut self, slot: StableId, entry: SkinEntry) -> &mut Self {
        self.entries.insert(slot, entry);
        self
    }

    /// The entry for `slot`, if this skin mentions it.
    pub fn entry(&self, slot: &StableId) -> Option<&SkinEntry> {
        self.entries.get(slot)
    }
}

/// The versioned slot/skin container: slots, the attachment catalog
/// and the named skins over one skeleton's bones. Stored in authoring
/// order; skins keep their entries sorted by slot id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlotRig {
    /// Serialized format version ([`SLOT_SKIN_FORMAT_VERSION`]).
    #[serde(default = "default_format_version")]
    pub format_version: u32,
    /// Human-readable set name.
    pub name: String,
    /// All slots, in authoring order.
    pub slots: Vec<Slot>,
    /// Attachment catalog, in authoring order.
    pub attachments: Vec<Attachment>,
    /// Named skins, in authoring order.
    pub skins: Vec<Skin>,
}

impl SlotRig {
    /// An empty set at the current format version.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            format_version: SLOT_SKIN_FORMAT_VERSION,
            name: name.into(),
            slots: Vec::new(),
            attachments: Vec::new(),
            skins: Vec::new(),
        }
    }

    /// The slot with this id, if present.
    pub fn slot(&self, id: &StableId) -> Option<&Slot> {
        self.slots.iter().find(|s| &s.id == id)
    }

    /// The attachment with this id, if present.
    pub fn attachment(&self, id: &StableId) -> Option<&Attachment> {
        self.attachments.iter().find(|a| &a.id == id)
    }

    /// The skin with this id, if present.
    pub fn skin(&self, id: &StableId) -> Option<&Skin> {
        self.skins.iter().find(|s| &s.id == id)
    }

    /// Mutable access to the skin with this id, if present (authoring
    /// edits; run [`SlotRig::validate_against`] before evaluating).
    pub fn skin_mut(&mut self, id: &StableId) -> Option<&mut Skin> {
        self.skins.iter_mut().find(|s| &s.id == id)
    }

    /// Append a slot. Rejects duplicate ids and invalid payloads,
    /// leaving the set untouched. Bone existence is cross-checked by
    /// [`SlotRig::validate_against`] (the set alone cannot know it).
    pub fn add_slot(&mut self, slot: Slot) -> Result<(), SlotError> {
        slot.validate()?;
        if self.slot(&slot.id).is_some() {
            return Err(SlotError::DuplicateSlot(slot.id));
        }
        self.slots.push(slot);
        Ok(())
    }

    /// Append an attachment to the catalog. Rejects duplicate ids
    /// and invalid placement/payload, leaving the set untouched.
    pub fn add_attachment(&mut self, attachment: Attachment) -> Result<(), SlotError> {
        attachment.validate()?;
        if self.attachment(&attachment.id).is_some() {
            return Err(SlotError::DuplicateAttachment(attachment.id));
        }
        self.attachments.push(attachment);
        Ok(())
    }

    /// Append a skin. Rejects duplicate ids; entry cross-references
    /// (slot/attachment existence) are checked by
    /// [`SlotRig::validate_against`] so skins may be authored before
    /// the catalog is complete.
    pub fn add_skin(&mut self, skin: Skin) -> Result<(), SlotError> {
        if self.skin(&skin.id).is_some() {
            return Err(SlotError::DuplicateSkin(skin.id));
        }
        self.skins.push(skin);
        Ok(())
    }

    /// Effective draw order of `slot` in `skin` (entry override wins;
    /// hidden slots still report their would-be order).
    fn effective_order(&self, skin: &Skin, slot: &Slot) -> i32 {
        skin.entry(&slot.id)
            .and_then(|e| e.draw_order)
            .unwrap_or(slot.draw_order)
    }

    /// Whether `slot` shows an attachment in `skin`.
    fn is_visible_in(&self, skin: &Skin, slot: &Slot) -> bool {
        skin.entry(&slot.id)
            .and_then(|e| e.attachment.as_ref())
            .is_some()
    }

    /// Validate the whole set against a skeleton: format version,
    /// unique ids (slots/attachments/skins), valid payloads, slots
    /// anchored to existing bones, skin entries naming existing
    /// slots and attachments, clip targets naming existing slots,
    /// entry tints valid, and draw orders unique — base orders across
    /// all slots, and effective orders across the visible slots of
    /// every skin. This is the gate [`evaluate_slots`] runs before
    /// trusting a set (including literal/hand-deserialized ones).
    pub fn validate_against(&self, skeleton: &Skeleton) -> Result<(), SlotError> {
        if self.format_version != SLOT_SKIN_FORMAT_VERSION {
            return Err(SlotError::UnsupportedVersion(self.format_version));
        }
        let mut seen_slots: BTreeSet<&StableId> = BTreeSet::new();
        for slot in &self.slots {
            if !seen_slots.insert(&slot.id) {
                return Err(SlotError::DuplicateSlot(slot.id.clone()));
            }
            slot.validate()?;
            if skeleton.bone(&slot.bone).is_none() {
                return Err(SlotError::UnknownBone {
                    slot: slot.id.clone(),
                    bone: slot.bone.clone(),
                });
            }
        }
        // Base draw orders form a total order over all slots.
        let mut base_orders: BTreeMap<i32, &StableId> = BTreeMap::new();
        for slot in &self.slots {
            if let Some(first) = base_orders.get(&slot.draw_order) {
                return Err(SlotError::DuplicateDrawOrder {
                    order: slot.draw_order,
                    skin: None,
                    first: (*first).clone(),
                    second: slot.id.clone(),
                });
            }
            base_orders.insert(slot.draw_order, &slot.id);
        }
        let mut seen_attachments: BTreeSet<&StableId> = BTreeSet::new();
        for attachment in &self.attachments {
            if !seen_attachments.insert(&attachment.id) {
                return Err(SlotError::DuplicateAttachment(attachment.id.clone()));
            }
            attachment.validate()?;
            if let AttachmentKind::Clipping { clipped_slots, .. } = &attachment.kind {
                for target in clipped_slots {
                    if self.slot(target).is_none() {
                        return Err(SlotError::InvalidAttachment {
                            attachment: attachment.id.clone(),
                            detail: format!("clipped slot {target} does not exist"),
                        });
                    }
                }
            }
        }
        let mut seen_skins: BTreeSet<&StableId> = BTreeSet::new();
        for skin in &self.skins {
            if !seen_skins.insert(&skin.id) {
                return Err(SlotError::DuplicateSkin(skin.id.clone()));
            }
            for (slot_id, entry) in &skin.entries {
                self.slot(slot_id)
                    .ok_or_else(|| SlotError::UnknownSlot(slot_id.clone()))?;
                if let Some(tint) = &entry.tint {
                    validate_tint(tint).map_err(|detail| SlotError::InvalidSlot {
                        slot: slot_id.clone(),
                        detail,
                    })?;
                }
                if let Some(attachment_id) = &entry.attachment {
                    if self.attachment(attachment_id).is_none() {
                        return Err(SlotError::UnknownAttachment {
                            skin: skin.id.clone(),
                            slot: slot_id.clone(),
                            attachment: attachment_id.clone(),
                        });
                    }
                }
            }
            // Effective orders of visible slots must be unique.
            let mut orders: BTreeMap<i32, &StableId> = BTreeMap::new();
            for slot in &self.slots {
                if !self.is_visible_in(skin, slot) {
                    continue;
                }
                let order = self.effective_order(skin, slot);
                if let Some(first) = orders.get(&order) {
                    return Err(SlotError::DuplicateDrawOrder {
                        order,
                        skin: Some(skin.id.clone()),
                        first: (*first).clone(),
                        second: slot.id.clone(),
                    });
                }
                orders.insert(order, &slot.id);
            }
        }
        Ok(())
    }
}

/// One slot resolved for one skin + pose: effective attachment,
/// tint and draw order, the composed world affine
/// (`FK(bone) ∘ placement`, full affine — shear absorbed, see the
/// module docs), and the active clippers clipping it. Payloads are
/// cloned so an evaluation stands alone after the set is dropped.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSlot {
    /// Slot identity (stable across skins).
    pub slot_id: StableId,
    /// Anchor bone identity (stable across skins).
    pub bone_id: StableId,
    /// Slot authoring name.
    pub name: String,
    /// Active attachment in this skin (`None` = hidden slot).
    pub attachment: Option<StableId>,
    /// Active attachment payload clone (`None` when hidden).
    pub kind: Option<AttachmentKind>,
    /// Effective draw order in this skin (ascending paint order).
    pub draw_order: i32,
    /// Effective tint in this skin.
    pub tint: Color,
    /// Attachment-local → world affine. For hidden slots this is the
    /// bone world affine (identity placement) and `visible` is false.
    pub world_affine: Affine2D,
    /// Slots whose active `Clipping` attachment clips this slot
    /// (authoring order of the clipper slots; empty when unclipped).
    pub clipper_slots: Vec<StableId>,
}

impl ResolvedSlot {
    /// Whether this slot shows an attachment in the evaluated skin.
    /// (`Clipping`/`Bounding` attachments are visible-but-undrawn:
    /// they produce no pixels by definition.)
    pub fn visible(&self) -> bool {
        self.attachment.is_some()
    }

    /// Whether this slot's payload rasterizes (region or path).
    pub fn draws_pixels(&self) -> bool {
        matches!(
            self.kind,
            Some(AttachmentKind::Region { .. } | AttachmentKind::Path { .. })
        )
    }

    /// World position of a `Point` attachment, if this slot holds one.
    pub fn point_world(&self) -> Option<Vec2> {
        match &self.kind {
            Some(AttachmentKind::Point { position }) => Some(self.world_affine.apply(*position)),
            _ => None,
        }
    }

    /// World corners of a `Bounding` polygon, if this slot holds one.
    pub fn bounding_corners_world(&self) -> Option<Vec<Vec2>> {
        match &self.kind {
            Some(AttachmentKind::Bounding { polygon }) => Some(
                polygon
                    .points
                    .iter()
                    .map(|p| self.world_affine.apply(*p))
                    .collect(),
            ),
            _ => None,
        }
    }

    /// World polygon of a `Clipping` attachment, if this slot holds one.
    pub fn clipping_polygon_world(&self) -> Option<Vec<Vec2>> {
        match &self.kind {
            Some(AttachmentKind::Clipping { polygon, .. }) => Some(
                polygon
                    .points
                    .iter()
                    .map(|p| self.world_affine.apply(*p))
                    .collect(),
            ),
            _ => None,
        }
    }

    /// World-space region mesh (vertices mapped, indices verbatim).
    pub fn region_mesh_world(&self) -> Option<MeshGeometry> {
        match &self.kind {
            Some(AttachmentKind::Region { mesh }) => Some(self.world_affine.apply_to_mesh(mesh)),
            _ => None,
        }
    }

    /// World-space path (every command point mapped).
    pub fn path_world(&self) -> Option<Path2D> {
        match &self.kind {
            Some(AttachmentKind::Path { path }) => Some(self.world_affine.apply_to_path(path)),
            _ => None,
        }
    }
}

/// The result of evaluating one skin over one skeleton + pose.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotEvaluation {
    /// Skin that was evaluated (stable id, echo of the request).
    pub skin_id: StableId,
    /// FK snapshot the slots were resolved against (bone id → world
    /// affine, rig origin as world origin unless a root was given).
    /// Skin-independent by construction: comparing this map across a
    /// skin swap is the swap-invariance assertion.
    pub bone_world: BTreeMap<StableId, Affine2D>,
    /// Every slot resolved, sorted ascending by effective draw order
    /// (paint order; hidden slots included with `visible() == false`).
    pub slots: Vec<ResolvedSlot>,
}

impl SlotEvaluation {
    /// The resolved slot with this id, if present.
    pub fn slot(&self, id: &StableId) -> Option<&ResolvedSlot> {
        self.slots.iter().find(|s| &s.slot_id == id)
    }

    /// Visible slots in paint order (ascending draw order; the last
    /// entry paints on top).
    pub fn paint_order(&self) -> Vec<&ResolvedSlot> {
        self.slots.iter().filter(|s| s.visible()).collect()
    }

    /// Whether a world point of `slot` is drawn under this skin:
    /// the slot must be visible and the point must lie inside every
    /// active clipper's world polygon (on-edge counts as inside, per
    /// C03 containment). Unknown slot ids are an error, never a guess.
    pub fn is_point_visible(&self, slot: &StableId, world_point: Vec2) -> Result<bool, SlotError> {
        let resolved = self
            .slot(slot)
            .ok_or_else(|| SlotError::UnknownSlot(slot.clone()))?;
        if !resolved.visible() {
            return Ok(false);
        }
        for clipper_id in &resolved.clipper_slots {
            let clipper = self
                .slot(clipper_id)
                .ok_or_else(|| SlotError::UnknownSlot(clipper_id.clone()))?;
            let polygon =
                clipper
                    .clipping_polygon_world()
                    .ok_or_else(|| SlotError::InvalidAttachment {
                        attachment: clipper
                            .attachment
                            .clone()
                            .unwrap_or_else(|| StableId::new("")),
                        detail: "clipper slot holds no clipping attachment".to_string(),
                    })?;
            if !contour_contains_point(&polygon, world_point) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// Evaluate `skin` over `skeleton` + `pose` (rest when `None`).
///
/// Runs [`SlotRig::validate_against`] and C04 FK first, so every
/// dangling reference, duplicate order and invalid transform fails
/// loudly before any slot resolves. The result's
/// [`SlotEvaluation::bone_world`] is exactly
/// [`evaluate_fk`](crate::rig::evaluate_fk) for the same inputs —
/// skin choice cannot influence it.
pub fn evaluate_slots(
    skeleton: &Skeleton,
    pose: Option<&Pose>,
    slot_rig: &SlotRig,
    skin_id: &StableId,
) -> Result<SlotEvaluation, SlotError> {
    evaluate_slots_with_root(skeleton, pose, slot_rig, skin_id, &Affine2D::identity())
}

/// [`evaluate_slots`] with an explicit rig-root affine prepended to
/// every bone world (the pure counterpart of moving the Bevy rig
/// root entity; see
/// [`evaluate_fk_with_root`](crate::rig::evaluate_fk_with_root)).
pub fn evaluate_slots_with_root(
    skeleton: &Skeleton,
    pose: Option<&Pose>,
    slot_rig: &SlotRig,
    skin_id: &StableId,
    root: &Affine2D,
) -> Result<SlotEvaluation, SlotError> {
    slot_rig.validate_against(skeleton)?;
    let skin = slot_rig
        .skin(skin_id)
        .ok_or_else(|| SlotError::UnknownSkin(skin_id.clone()))?;
    let bone_world = evaluate_fk_with_root(skeleton, pose, root)?;

    // Active clippers first: slot id -> clipper slot ids (in the
    // clipper slots' authoring order, duplicates removed).
    let mut clippers_of: BTreeMap<StableId, Vec<StableId>> = BTreeMap::new();
    for slot in &slot_rig.slots {
        let Some(entry) = skin.entry(&slot.id) else {
            continue;
        };
        let Some(attachment_id) = &entry.attachment else {
            continue;
        };
        // Existence was validated above; stay total without unwrapping.
        let Some(attachment) = slot_rig.attachment(attachment_id) else {
            continue;
        };
        if let AttachmentKind::Clipping { clipped_slots, .. } = &attachment.kind {
            for target in clipped_slots {
                if target == &slot.id {
                    return Err(SlotError::ClippingSelfReference {
                        slot: slot.id.clone(),
                        attachment: attachment.id.clone(),
                    });
                }
                let list = clippers_of.entry(target.clone()).or_default();
                if !list.contains(&slot.id) {
                    list.push(slot.id.clone());
                }
            }
        }
    }

    let mut resolved: Vec<ResolvedSlot> = Vec::with_capacity(slot_rig.slots.len());
    for slot in &slot_rig.slots {
        let bone_affine = bone_world
            .get(&slot.bone)
            .copied()
            .unwrap_or_else(Affine2D::identity);
        let entry = skin.entry(&slot.id);
        let attachment_id = entry.and_then(|e| e.attachment.clone());
        let (kind, world_affine) = match &attachment_id {
            Some(id) => match slot_rig.attachment(id) {
                Some(attachment) => (
                    Some(attachment.kind.clone()),
                    bone_affine.compose(&attachment.placement_affine()),
                ),
                None => (None, bone_affine),
            },
            None => (None, bone_affine),
        };
        resolved.push(ResolvedSlot {
            slot_id: slot.id.clone(),
            bone_id: slot.bone.clone(),
            name: slot.name.clone(),
            attachment: attachment_id,
            kind,
            draw_order: entry.and_then(|e| e.draw_order).unwrap_or(slot.draw_order),
            tint: entry.and_then(|e| e.tint).unwrap_or(slot.tint),
            world_affine,
            clipper_slots: clippers_of.get(&slot.id).cloned().unwrap_or_default(),
        });
    }
    // Total paint order: effective draw order (validated unique among
    // visible slots; the id tiebreak only orders hidden slots whose
    // orders may coincide after overrides — they paint nothing).
    resolved.sort_by(|a, b| {
        a.draw_order
            .cmp(&b.draw_order)
            .then_with(|| a.slot_id.cmp(&b.slot_id))
    });
    Ok(SlotEvaluation {
        skin_id: skin.id.clone(),
        bone_world,
        slots: resolved,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composition::RigPoint;
    use crate::rig::{Bone, BoneLocalTransform, evaluate_fk};
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

    const TOL: f32 = 1e-4;

    fn sid(s: &str) -> StableId {
        StableId::new(s)
    }

    fn trs(x: f32, y: f32, rot: f32, sx: f32, sy: f32) -> BoneLocalTransform {
        BoneLocalTransform {
            translation: RigPoint::new(x, y),
            rotation_rad: rot,
            scale: Vec2::new(sx, sy),
            pivot: RigPoint::new(0.0, 0.0),
        }
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() <= TOL
    }

    fn assert_point(p: Vec2, x: f32, y: f32, ctx: &str) {
        assert!(
            near(p.x, x) && near(p.y, y),
            "{ctx}: expected ({x}, {y}), got ({}, {})",
            p.x,
            p.y
        );
    }

    fn quad_mesh(w: f32, h: f32) -> MeshGeometry {
        MeshGeometry {
            vertices: vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(w, 0.0),
                Vec2::new(w, h),
                Vec2::new(0.0, h),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
        }
    }

    fn placement(offset: (f32, f32), rot: f32, scale: (f32, f32)) -> RigAttachment {
        RigAttachment {
            offset: Vec2::new(offset.0, offset.1),
            rotation_rad: rot,
            scale: Vec2::new(scale.0, scale.1),
        }
    }

    fn identity_placement() -> RigAttachment {
        RigAttachment::default()
    }

    /// Character fixture: hips at origin; hand child at (20,0)
    /// rotated 90° (local +x → world +y); leg child at (-5,0).
    /// Slots mix bones for draw-order tests; two skins swap the
    /// hand tool (sword A / sword B); a clipping slot masks the
    /// glow slot in both sword skins but not in `bare`.
    fn character() -> (Skeleton, SlotRig, Pose) {
        let mut sk = Skeleton::new("hero");
        sk.add_bone(Bone::root(
            sid("hips"),
            "Hips",
            trs(0.0, 0.0, 0.0, 1.0, 1.0),
        ))
        .unwrap();
        sk.add_bone(Bone::new(
            sid("hand"),
            "Hand",
            Some(sid("hips")),
            trs(20.0, 0.0, FRAC_PI_2, 1.0, 1.0),
        ))
        .unwrap();
        sk.add_bone(Bone::new(
            sid("leg"),
            "Leg",
            Some(sid("hips")),
            trs(-5.0, 0.0, 0.0, 1.0, 1.0),
        ))
        .unwrap();

        let white = Color::new(1.0, 1.0, 1.0, 1.0);
        let mut rig = SlotRig::new("hero-slots");
        for slot in [
            Slot::new(sid("body"), "Body", sid("hips"), 0, white),
            Slot::new(sid("mask"), "Mask", sid("hips"), 3, white),
            Slot::new(sid("glow"), "Glow", sid("hips"), 5, white),
            Slot::new(sid("boot"), "Boot", sid("leg"), 7, white),
            Slot::new(sid("hand_tool"), "HandTool", sid("hand"), 10, white),
            Slot::new(sid("grip"), "Grip", sid("hand"), 11, white),
            Slot::new(sid("trail"), "Trail", sid("hand"), 12, white),
        ] {
            rig.add_slot(slot).unwrap();
        }
        let square30 = ColliderPolygon {
            points: vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(30.0, 0.0),
                Vec2::new(30.0, 30.0),
                Vec2::new(0.0, 30.0),
            ],
        };
        for attachment in [
            Attachment::new(
                sid("body_quad"),
                "BodyQuad",
                AttachmentKind::Region {
                    mesh: quad_mesh(10.0, 10.0),
                },
                identity_placement(),
            ),
            Attachment::new(
                sid("glow_quad"),
                "GlowQuad",
                AttachmentKind::Region {
                    mesh: quad_mesh(40.0, 40.0),
                },
                identity_placement(),
            ),
            Attachment::new(
                sid("clip_mask"),
                "ClipMask",
                AttachmentKind::Clipping {
                    polygon: square30,
                    clipped_slots: vec![sid("glow")],
                },
                identity_placement(),
            ),
            Attachment::new(
                sid("sword_a"),
                "SwordA",
                AttachmentKind::Region {
                    mesh: quad_mesh(10.0, 2.0),
                },
                placement((5.0, 0.0), 0.0, (1.0, 1.0)),
            ),
            Attachment::new(
                sid("sword_b"),
                "SwordB",
                AttachmentKind::Region {
                    mesh: quad_mesh(6.0, 3.0),
                },
                placement((5.0, 0.0), FRAC_PI_2, (2.0, 1.0)),
            ),
            Attachment::new(
                sid("grip_point"),
                "GripPoint",
                AttachmentKind::Point {
                    position: Vec2::new(2.0, 0.0),
                },
                placement((5.0, 0.0), 0.0, (1.0, 1.0)),
            ),
            Attachment::new(
                sid("boot_quad"),
                "BootQuad",
                AttachmentKind::Region {
                    mesh: quad_mesh(4.0, 4.0),
                },
                identity_placement(),
            ),
            Attachment::new(
                sid("trail_path"),
                "TrailPath",
                AttachmentKind::Path {
                    path: Path2D::from_points(&[Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0)], false),
                },
                identity_placement(),
            ),
        ] {
            rig.add_attachment(attachment).unwrap();
        }

        let gold = Color::new(1.0, 0.84, 0.0, 1.0);
        let steel = Color::new(0.7, 0.75, 0.8, 1.0);
        let mut skin_a = Skin::new(sid("sword_a"), "Sword A");
        skin_a
            .set_entry(sid("body"), SkinEntry::showing(sid("body_quad")))
            .set_entry(sid("mask"), SkinEntry::showing(sid("clip_mask")))
            .set_entry(sid("glow"), SkinEntry::showing(sid("glow_quad")))
            .set_entry(sid("boot"), SkinEntry::showing(sid("boot_quad")))
            .set_entry(
                sid("hand_tool"),
                SkinEntry {
                    attachment: Some(sid("sword_a")),
                    tint: Some(gold),
                    draw_order: None,
                },
            )
            .set_entry(sid("grip"), SkinEntry::showing(sid("grip_point")))
            .set_entry(sid("trail"), SkinEntry::showing(sid("trail_path")));
        let mut skin_b = Skin::new(sid("sword_b"), "Sword B");
        skin_b
            .set_entry(sid("body"), SkinEntry::showing(sid("body_quad")))
            .set_entry(sid("mask"), SkinEntry::showing(sid("clip_mask")))
            .set_entry(sid("glow"), SkinEntry::showing(sid("glow_quad")))
            .set_entry(sid("boot"), SkinEntry::showing(sid("boot_quad")))
            .set_entry(
                sid("hand_tool"),
                SkinEntry {
                    attachment: Some(sid("sword_b")),
                    tint: Some(steel),
                    draw_order: Some(4),
                },
            )
            .set_entry(sid("grip"), SkinEntry::showing(sid("grip_point")));
        let mut bare = Skin::new(sid("bare"), "Bare");
        bare.set_entry(sid("body"), SkinEntry::showing(sid("body_quad")))
            .set_entry(sid("glow"), SkinEntry::showing(sid("glow_quad")))
            .set_entry(sid("boot"), SkinEntry::showing(sid("boot_quad")))
            .set_entry(sid("hand_tool"), SkinEntry::hidden());
        rig.add_skin(skin_a).unwrap();
        rig.add_skin(skin_b).unwrap();
        rig.add_skin(bare).unwrap();

        let mut pose = Pose::new("swing");
        pose.set_rotation(sid("hand"), FRAC_PI_4);
        (sk, rig, pose)
    }

    fn paint_ids(eval: &SlotEvaluation) -> Vec<String> {
        eval.paint_order()
            .iter()
            .map(|s| s.slot_id.as_str().to_string())
            .collect()
    }

    #[test]
    fn skin_swap_conserves_fk_pose_and_ids() {
        let (sk, rig, pose) = character();
        let sk_before = sk.clone();
        let rig_before = rig.clone();
        let pose_before = pose.clone();

        let a = evaluate_slots(&sk, Some(&pose), &rig, &sid("sword_a")).unwrap();
        let b = evaluate_slots(&sk, Some(&pose), &rig, &sid("sword_b")).unwrap();

        // FK identical across skins and to the pure C04 evaluation.
        let pure = evaluate_fk(&sk, Some(&pose)).unwrap();
        assert_eq!(a.bone_world, pure);
        assert_eq!(b.bone_world, pure);
        // Inputs untouched (evaluation takes shared references).
        assert_eq!(sk, sk_before);
        assert_eq!(rig, rig_before);
        assert_eq!(pose, pose_before);
        // Slot/bone identities identical; only possessions differ.
        // Identity sets (not paint sequences: skin B reorders paint).
        let mut ids_a: Vec<(String, String)> = a
            .slots
            .iter()
            .map(|s| (s.slot_id.as_str().into(), s.bone_id.as_str().into()))
            .collect();
        let mut ids_b: Vec<(String, String)> = b
            .slots
            .iter()
            .map(|s| (s.slot_id.as_str().into(), s.bone_id.as_str().into()))
            .collect();
        ids_a.sort();
        ids_b.sort();
        assert_eq!(ids_a, ids_b);
        let tool_a = a.slot(&sid("hand_tool")).unwrap();
        let tool_b = b.slot(&sid("hand_tool")).unwrap();
        assert_eq!(tool_a.attachment.as_ref().unwrap().as_str(), "sword_a");
        assert_eq!(tool_b.attachment.as_ref().unwrap().as_str(), "sword_b");
        assert_ne!(tool_a.tint, tool_b.tint);
        // Non-swapped slots resolve identically in both skins.
        for name in ["body", "glow", "boot", "grip"] {
            let sa = a.slot(&sid(name)).unwrap();
            let sb = b.slot(&sid(name)).unwrap();
            assert_eq!(sa.attachment, sb.attachment, "{name} attachment");
            assert_eq!(sa.world_affine, sb.world_affine, "{name} affine");
            assert_eq!(sa.tint, sb.tint, "{name} tint");
        }
    }

    #[test]
    fn draw_order_mixes_slots_across_bones_and_follows_skin() {
        let (sk, rig, _pose) = character();
        let a = evaluate_slots(&sk, None, &rig, &sid("sword_a")).unwrap();
        assert_eq!(
            paint_ids(&a),
            ["body", "mask", "glow", "boot", "hand_tool", "grip", "trail"]
        );
        // Skin B overrides hand_tool to order 4: it now paints before
        // glow(5) and boot(7) even though it anchors to the hand bone
        // while boot anchors to the leg — bone hierarchy never orders.
        let b = evaluate_slots(&sk, None, &rig, &sid("sword_b")).unwrap();
        assert_eq!(
            paint_ids(&b),
            ["body", "mask", "hand_tool", "glow", "boot", "grip"]
        );
        assert_eq!(b.slot(&sid("hand_tool")).unwrap().draw_order, 4);
        assert_eq!(a.slot(&sid("hand_tool")).unwrap().draw_order, 10);
    }

    #[test]
    fn attachment_under_rotated_scaled_bone_known_values() {
        let (sk, rig, _pose) = character();
        // Rest pose: hand world = T(20,0) ∘ R(90°). Sword B placement:
        // offset (5,0), R(90°), scale (2,1) ⇒ local (x,y) ↦ bone
        // (5−y, 2x) ↦ world (20−2x, 5−y).
        let b = evaluate_slots(&sk, None, &rig, &sid("sword_b")).unwrap();
        let tool = b.slot(&sid("hand_tool")).unwrap();
        let mesh = tool.region_mesh_world().expect("region attachment");
        // authored vertices: (0,0) (6,0) (6,3) (0,3)
        assert_point(mesh.vertices[1], 8.0, 5.0, "sword_b vertex (6,0)");
        assert_point(mesh.vertices[3], 20.0, 2.0, "sword_b vertex (0,3)");
        assert_point(mesh.vertices[0], 20.0, 5.0, "sword_b vertex (0,0)");
        // World affine equals the primitive composition, exactly.
        let expected = b.bone_world[&sid("hand")].compose(&rig_attachment_affine(&placement(
            (5.0, 0.0),
            FRAC_PI_2,
            (2.0, 1.0),
        )));
        assert_eq!(tool.world_affine, expected);
    }

    #[test]
    fn shear_from_nonuniform_ancestor_is_absorbed_not_rejected() {
        // Root scales (2,1); child rotates 45°. FK(child) =
        // S(2,1) ∘ R(45°) has non-orthogonal columns (dot = −1.5):
        // genuine shear. Decision (module docs): absorbed — the slot
        // follows the full composed affine, no error, no re-projection.
        let mut sk = Skeleton::new("shear");
        sk.add_bone(Bone::root(
            sid("root"),
            "Root",
            trs(0.0, 0.0, 0.0, 2.0, 1.0),
        ))
        .unwrap();
        sk.add_bone(Bone::new(
            sid("child"),
            "Child",
            Some(sid("root")),
            trs(0.0, 0.0, FRAC_PI_4, 1.0, 1.0),
        ))
        .unwrap();
        let mut rig = SlotRig::new("shear-slots");
        rig.add_slot(Slot::new(
            sid("tri"),
            "Tri",
            sid("child"),
            0,
            Color::new(1.0, 1.0, 1.0, 1.0),
        ))
        .unwrap();
        rig.add_attachment(Attachment::new(
            sid("tri_mesh"),
            "TriMesh",
            AttachmentKind::Region {
                mesh: MeshGeometry {
                    vertices: vec![
                        Vec2::new(0.0, 0.0),
                        Vec2::new(1.0, 0.0),
                        Vec2::new(1.0, 1.0),
                    ],
                    indices: vec![0, 1, 2],
                },
            },
            identity_placement(),
        ))
        .unwrap();
        let mut skin = Skin::new(sid("s"), "S");
        skin.set_entry(sid("tri"), SkinEntry::showing(sid("tri_mesh")));
        rig.add_skin(skin).unwrap();

        let eval = evaluate_slots(&sk, None, &rig, &sid("s"))
            .expect("shear must be absorbed, not rejected");
        let w = eval.slot(&sid("tri")).unwrap().world_affine;
        let r = 0.70710678f32; // cos/sin 45°
        assert!(near(w.a, 2.0 * r) && near(w.b, r), "col x: {w:?}");
        assert!(near(w.c, -2.0 * r) && near(w.d, r), "col y: {w:?}");
        let dot = w.a * w.c + w.b * w.d;
        assert!(near(dot, -1.5), "columns must shear (dot −1.5), got {dot}");
        let mesh = eval.slot(&sid("tri")).unwrap().region_mesh_world().unwrap();
        assert_point(mesh.vertices[2], 0.0, 1.4142135, "vertex (1,1) sheared");
    }

    #[test]
    fn point_attachment_world_position() {
        let (sk, rig, _pose) = character();
        // Grip: local (2,0), placement offset (5,0) ⇒ bone (7,0);
        // hand world T(20,0)∘R(90°) ⇒ (20, 7).
        let a = evaluate_slots(&sk, None, &rig, &sid("sword_a")).unwrap();
        let grip = a.slot(&sid("grip")).unwrap();
        assert_point(grip.point_world().expect("point"), 20.0, 7.0, "grip");
    }

    #[test]
    fn bounding_corners_transformed() {
        let mut sk = Skeleton::new("box");
        sk.add_bone(Bone::root(
            sid("hips"),
            "Hips",
            trs(0.0, 0.0, 0.0, 1.0, 1.0),
        ))
        .unwrap();
        let mut rig = SlotRig::new("box-slots");
        rig.add_slot(Slot::new(
            sid("hitbox"),
            "Hitbox",
            sid("hips"),
            0,
            Color::new(1.0, 1.0, 1.0, 1.0),
        ))
        .unwrap();
        rig.add_attachment(Attachment::new(
            sid("box_poly"),
            "BoxPoly",
            AttachmentKind::Bounding {
                polygon: ColliderPolygon {
                    points: vec![
                        Vec2::new(0.0, 0.0),
                        Vec2::new(10.0, 0.0),
                        Vec2::new(10.0, 5.0),
                        Vec2::new(0.0, 5.0),
                    ],
                },
            },
            // (x,y) ↦ (100,50) + R(90°)·(2x,3y) = (100−3y, 50+2x)
            placement((100.0, 50.0), FRAC_PI_2, (2.0, 3.0)),
        ))
        .unwrap();
        let mut skin = Skin::new(sid("s"), "S");
        skin.set_entry(sid("hitbox"), SkinEntry::showing(sid("box_poly")));
        rig.add_skin(skin).unwrap();

        let eval = evaluate_slots(&sk, None, &rig, &sid("s")).unwrap();
        let corners = eval
            .slot(&sid("hitbox"))
            .unwrap()
            .bounding_corners_world()
            .expect("bounding");
        let expected = [(100.0, 50.0), (100.0, 70.0), (85.0, 70.0), (85.0, 50.0)];
        for (got, (x, y)) in corners.iter().zip(expected) {
            assert_point(*got, x, y, "bounding corner");
        }
    }

    #[test]
    fn path_attachment_world_points() {
        let (sk, rig, _pose) = character();
        // Trail path (0,0)→(10,0), identity placement, hand bone:
        // endpoint bone (10,0) ⇒ world (20,10) at rest.
        let a = evaluate_slots(&sk, None, &rig, &sid("sword_a")).unwrap();
        let trail = a.slot(&sid("trail")).unwrap();
        let path = trail.path_world().expect("path");
        assert_eq!(path.commands.len(), 2);
        match path.commands[1] {
            PathCommand::LineTo(p) => assert_point(p, 20.0, 10.0, "trail end"),
            other => panic!("expected LineTo, got {other:?}"),
        }
        // Skin B has no trail entry: hidden, no path.
        let b = evaluate_slots(&sk, None, &rig, &sid("sword_b")).unwrap();
        assert!(!b.slot(&sid("trail")).unwrap().visible());
        assert!(b.slot(&sid("trail")).unwrap().path_world().is_none());
    }

    #[test]
    fn clipping_membership_inside_outside_and_inactive_clipper() {
        let (sk, rig, _pose) = character();
        // Skin A: mask clips glow to the world square [0,30]×[0,30].
        let a = evaluate_slots(&sk, None, &rig, &sid("sword_a")).unwrap();
        let glow = a.slot(&sid("glow")).unwrap();
        assert_eq!(glow.clipper_slots, vec![sid("mask")]);
        assert!(
            a.is_point_visible(&sid("glow"), Vec2::new(15.0, 15.0))
                .unwrap()
        );
        assert!(
            !a.is_point_visible(&sid("glow"), Vec2::new(35.0, 15.0))
                .unwrap()
        );
        assert!(
            !a.is_point_visible(&sid("glow"), Vec2::new(15.0, 35.0))
                .unwrap()
        );
        assert!(
            !a.is_point_visible(&sid("glow"), Vec2::new(-5.0, 15.0))
                .unwrap()
        );
        // Slots the clipper does not list are unaffected anywhere.
        assert_eq!(
            a.slot(&sid("body")).unwrap().clipper_slots,
            Vec::<StableId>::new()
        );
        assert!(
            a.is_point_visible(&sid("body"), Vec2::new(35.0, 15.0))
                .unwrap()
        );
        // The clipping attachment itself draws no pixels.
        let mask = a.slot(&sid("mask")).unwrap();
        assert!(mask.visible() && !mask.draws_pixels());
        assert!(mask.clipping_polygon_world().is_some());
        // Skin `bare`: mask hidden ⇒ clipper inactive ⇒ glow unclipped.
        let bare = evaluate_slots(&sk, None, &rig, &sid("bare")).unwrap();
        assert_eq!(
            bare.slot(&sid("glow")).unwrap().clipper_slots,
            Vec::<StableId>::new()
        );
        assert!(
            bare.is_point_visible(&sid("glow"), Vec2::new(35.0, 15.0))
                .unwrap()
        );
        // Hidden slots show nothing, clipped or not.
        assert!(
            !bare
                .is_point_visible(&sid("hand_tool"), Vec2::new(20.0, 7.0))
                .unwrap()
        );
        assert!(!bare.slot(&sid("hand_tool")).unwrap().visible());
    }

    #[test]
    fn effective_tint_per_skin() {
        let (sk, rig, _pose) = character();
        let a = evaluate_slots(&sk, None, &rig, &sid("sword_a")).unwrap();
        let b = evaluate_slots(&sk, None, &rig, &sid("sword_b")).unwrap();
        assert_eq!(
            a.slot(&sid("hand_tool")).unwrap().tint,
            Color::new(1.0, 0.84, 0.0, 1.0)
        );
        assert_eq!(
            b.slot(&sid("hand_tool")).unwrap().tint,
            Color::new(0.7, 0.75, 0.8, 1.0)
        );
        // No entry override ⇒ slot base tint, unchanged by skin.
        let white = Color::new(1.0, 1.0, 1.0, 1.0);
        assert_eq!(a.slot(&sid("body")).unwrap().tint, white);
        assert_eq!(b.slot(&sid("grip")).unwrap().tint, white);
    }

    #[test]
    fn errors_unknown_references_are_loud() {
        let (sk, rig, _pose) = character();

        // Slot anchored to a missing bone.
        let mut bad_bone = rig.clone();
        bad_bone.slots.push(Slot::new(
            sid("orphan"),
            "Orphan",
            sid("nope"),
            99,
            Color::new(1.0, 1.0, 1.0, 1.0),
        ));
        let err = bad_bone.validate_against(&sk).unwrap_err();
        assert!(
            matches!(err, SlotError::UnknownBone { .. }),
            "expected UnknownBone, got {err:?}"
        );
        assert!(matches!(
            evaluate_slots(&sk, None, &bad_bone, &sid("sword_a")),
            Err(SlotError::UnknownBone { .. })
        ));

        // Skin entry naming a missing attachment.
        let mut bad_attachment = rig.clone();
        bad_attachment.skin_mut(&sid("sword_a")).unwrap().set_entry(
            sid("hand_tool"),
            SkinEntry::showing(sid("no_such_attachment")),
        );
        assert!(matches!(
            bad_attachment.validate_against(&sk),
            Err(SlotError::UnknownAttachment { .. })
        ));

        // Skin entry naming a missing slot.
        let mut bad_slot = rig.clone();
        bad_slot
            .skin_mut(&sid("sword_a"))
            .unwrap()
            .set_entry(sid("ghost"), SkinEntry::showing(sid("body_quad")));
        assert!(matches!(
            bad_slot.validate_against(&sk),
            Err(SlotError::UnknownSlot(_))
        ));

        // Evaluating a missing skin / querying a missing slot.
        assert!(matches!(
            evaluate_slots(&sk, None, &rig, &sid("no_such_skin")),
            Err(SlotError::UnknownSkin(_))
        ));
        let a = evaluate_slots(&sk, None, &rig, &sid("sword_a")).unwrap();
        assert!(matches!(
            a.is_point_visible(&sid("ghost"), Vec2::new(0.0, 0.0)),
            Err(SlotError::UnknownSlot(_))
        ));
    }

    #[test]
    fn duplicate_draw_orders_are_rejected() {
        let (sk, rig, _pose) = character();
        // Base-order collision (skinless dimension).
        let mut base_dup = rig.clone();
        base_dup.slots.push(Slot::new(
            sid("body2"),
            "Body2",
            sid("hips"),
            0,
            Color::new(1.0, 1.0, 1.0, 1.0),
        ));
        assert!(matches!(
            base_dup.validate_against(&sk),
            Err(SlotError::DuplicateDrawOrder {
                skin: None,
                order: 0,
                ..
            })
        ));
        // Skin-override collision among visible slots (4 → body's 0).
        let mut skin_dup = rig.clone();
        skin_dup.skin_mut(&sid("sword_b")).unwrap().set_entry(
            sid("hand_tool"),
            SkinEntry {
                attachment: Some(sid("sword_b")),
                tint: None,
                draw_order: Some(0),
            },
        );
        assert!(matches!(
            skin_dup.validate_against(&sk),
            Err(SlotError::DuplicateDrawOrder { order: 0, .. })
        ));
        // The same override colliding only with a hidden slot is fine:
        // hide body in skin B, then order 0 is free for hand_tool.
        let mut ok = rig.clone();
        ok.skin_mut(&sid("sword_b"))
            .unwrap()
            .set_entry(sid("body"), SkinEntry::hidden());
        ok.skin_mut(&sid("sword_b")).unwrap().set_entry(
            sid("hand_tool"),
            SkinEntry {
                attachment: Some(sid("sword_b")),
                tint: None,
                draw_order: Some(0),
            },
        );
        ok.validate_against(&sk).expect("hidden collision is legal");
    }

    #[test]
    fn clipping_self_reference_rejected_at_evaluation() {
        let mut sk = Skeleton::new("selfclip");
        sk.add_bone(Bone::root(
            sid("hips"),
            "Hips",
            trs(0.0, 0.0, 0.0, 1.0, 1.0),
        ))
        .unwrap();
        let mut rig = SlotRig::new("selfclip-slots");
        rig.add_slot(Slot::new(
            sid("mask"),
            "Mask",
            sid("hips"),
            0,
            Color::new(1.0, 1.0, 1.0, 1.0),
        ))
        .unwrap();
        rig.add_attachment(Attachment::new(
            sid("clip_self"),
            "ClipSelf",
            AttachmentKind::Clipping {
                polygon: ColliderPolygon {
                    points: vec![
                        Vec2::new(0.0, 0.0),
                        Vec2::new(10.0, 0.0),
                        Vec2::new(10.0, 10.0),
                        Vec2::new(0.0, 10.0),
                    ],
                },
                clipped_slots: vec![sid("mask")],
            },
            identity_placement(),
        ))
        .unwrap();
        let mut skin = Skin::new(sid("s"), "S");
        skin.set_entry(sid("mask"), SkinEntry::showing(sid("clip_self")));
        rig.add_skin(skin).unwrap();
        // The target exists, so structural validation passes…
        rig.validate_against(&sk).unwrap();
        // …but activation would clip the clipper itself: loud error.
        assert!(matches!(
            evaluate_slots(&sk, None, &rig, &sid("s")),
            Err(SlotError::ClippingSelfReference { .. })
        ));
    }

    #[test]
    fn invalid_attachments_rejected_on_add() {
        let mut rig = SlotRig::new("bad");
        // Zero-scale placement has no inverse — rejected, set untouched.
        let err = rig
            .add_attachment(Attachment::new(
                sid("flat"),
                "Flat",
                AttachmentKind::Point {
                    position: Vec2::new(0.0, 0.0),
                },
                placement((0.0, 0.0), 0.0, (0.0, 1.0)),
            ))
            .unwrap_err();
        assert!(matches!(err, SlotError::InvalidAttachment { .. }));
        assert!(rig.attachments.is_empty());
        // Degenerate (collinear) bounding polygon.
        let err = rig
            .add_attachment(Attachment::new(
                sid("line"),
                "Line",
                AttachmentKind::Bounding {
                    polygon: ColliderPolygon {
                        points: vec![
                            Vec2::new(0.0, 0.0),
                            Vec2::new(1.0, 0.0),
                            Vec2::new(2.0, 0.0),
                        ],
                    },
                },
                identity_placement(),
            ))
            .unwrap_err();
        assert!(matches!(err, SlotError::InvalidAttachment { .. }));
        assert!(rig.attachments.is_empty());
    }

    #[test]
    fn slot_rig_serde_roundtrip_preserves_stable_ids() {
        let (sk, rig, pose) = character();
        let json = serde_json::to_string(&rig).unwrap();
        let back: SlotRig = serde_json::from_str(&json).unwrap();
        assert_eq!(back, rig);
        let slot_ids: Vec<String> = back
            .slots
            .iter()
            .map(|s| s.id.as_str().to_string())
            .collect();
        assert_eq!(
            slot_ids,
            ["body", "mask", "glow", "boot", "hand_tool", "grip", "trail"]
        );
        let attachment_ids: Vec<String> = back
            .attachments
            .iter()
            .map(|a| a.id.as_str().to_string())
            .collect();
        assert!(attachment_ids.contains(&"sword_a".to_string()));
        assert!(attachment_ids.contains(&"clip_mask".to_string()));
        // Evaluation after roundtrip is identical, swap included.
        let before = evaluate_slots(&sk, Some(&pose), &rig, &sid("sword_b")).unwrap();
        let after = evaluate_slots(&sk, Some(&pose), &back, &sid("sword_b")).unwrap();
        assert_eq!(before, after);
        assert_eq!(after.slot(&sid("hand_tool")).unwrap().bone_id, sid("hand"));
    }
}
