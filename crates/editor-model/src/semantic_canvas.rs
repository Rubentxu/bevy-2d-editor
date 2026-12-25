//! Semantic Canvas: human viewport gestures → semantic refs and
//! proposals (TASK-252).
//!
//! The Edit viewport already renders the Bevy scene and already
//! hit-tests picks in TypeScript
//! (`frontend/src/components/CanvasEntityDrag.tsx`: world origin at
//! the canvas centre, +x right / +y up, then the CSS pan/zoom
//! transform). What it did not produce was a *semantic* result: a
//! pick became a bare entity id or a drag delta, never a
//! revision-stamped [`SemanticRef`] an agent/SDK/CLI consumer can
//! resolve identically (TASK-247), and a drawn stroke had no path
//! into a reviewable proposal (TASK-248). This module is that
//! conversion layer — pure Rust, no Bevy, no WASM — so the same
//! gesture converts identically headless (no window), from the
//! SDK, and behind the GUI bridge.
//!
//! ## The one rule: screen coordinates are never persisted
//!
//! A human gestures in *client* (screen) pixels. Everything this
//! module emits is in Scene **World space** (y-up, the
//! [`SpaceKind::World`] space TASK-247 region refs already use) or
//! in rig space for IK goals (the space [`IkGoal::target`] already
//! uses): [`ViewportTransform::screen_to_world`] is the only door
//! from pixels to world, and its exact inverse
//! ([`ViewportTransform::world_to_screen`]) reproduces the
//! existing TS mapping formula-for-formula, so a point picked in
//! the browser and the same gesture replayed headless with the
//! same viewport land on the same world point. Proposals carry
//! world points only; a changeset built here contains no client
//! coordinate anywhere (the tests assert this on the wire).
//!
//! ## What a gesture becomes
//!
//! - **Pick** ([`pick_at`]): bone first (nearest FK bone origin
//!   within the pick tolerance — bones are the smallest targets),
//!   then entity (topmost = latest in document order, the same
//!   rule the TS picker documents), else nothing. The result is a
//!   [`SemanticTarget`]; stamp it with
//!   [`SemanticRef::for_entity`]/[`SemanticRef::for_bone`] against
//!   the document the human actually saw and every surface
//!   resolves the identical object or conflicts typed.
//! - **Region drag** ([`region_from_screen_drag`]): two screen
//!   corners → one normalized World-space [`Bounds`]; a
//!   zero-width or zero-height drag is a click, not a region, and
//!   fails typed ([`CanvasError::EmptyRegion`]) instead of
//!   minting a degenerate ref. [`region_selection`] pairs the
//!   region ref with the refs of the entities whose centres fall
//!   inside it, so an annotation/intent over the drag covers both
//!   the area and its contents.
//! - **Stroke / trajectory** ([`SemanticTrajectory::from_screen_stroke`],
//!   [`trajectory_change_set`]): a drawn stroke converts vertex by
//!   vertex to world points (consecutive duplicates collapse) and
//!   becomes a Human [`PendingChangeSet`] whose ops materialize
//!   one waypoint-marker entity per point — Transform2D at the
//!   world point plus the colour-quad Sprite2D the preview
//!   already renders for asset-less sprites — so approving the
//!   proposal makes the trajectory *visible in the Bevy runtime*
//!   as ordinary authored entities at exactly the drawn world
//!   positions. The platform entity itself is the selection the
//!   proposal is stamped against; it is not moved.
//! - **IK goal drag** ([`ik_goal_change_set`]): a bone picked on
//!   the canvas whose rig instance already carries an IK goal for
//!   that effector chain gets a proposal whose single op is
//!   `SetRigStudioState` with the goal target moved to the drawn
//!   world point and the pose re-solved once through the existing
//!   C05 solver — the same state the Rig Studio writes. A bone
//!   with no IK goal fails typed ([`CanvasError::NoIkGoal`]); the
//!   canvas never invents a chain.
//!
//! ## Revisions and atomicity (inherited, not reinvented)
//!
//! Builders stamp proposals from the *observed* refs (entity /
//! region / bone refs carry their TASK-247 revision; the
//! proposal's `base_revision` is the document revision the
//! gesture was made against) and validate shape before returning.
//! Nothing here applies anything: preview/apply stay the
//! TASK-248 transactional functions and the Bevy processor, so a
//! stale canvas proposal conflicts typed and applies nothing,
//! exactly like a CLI-authored one. This module never calls
//! `apply_change_set`.
//!
//! ## Explicitly NOT_RUN / limits
//!
//! - **GPU pixels**: whether the preview *renders* pixels is the
//!   same boundary TASK-259 declared for the rig runtime; the
//!   witnesses are spawned Bevy entities/transforms headless.
//! - **Rig-space placement assumption**: bone picking and IK
//!   targets use FK in rig space with an identity root — the
//!   exact assumption `RigStudioState::set_ik_target`/`solve_rig`
//!   already make. A rig instance later placed at a scene offset
//!   by a future consumer must transform the picked point; today
//!   no such placement exists in the document.
//! - **GUI wiring**: the TS viewport keeps its existing
//!   pick/drag behaviour; `CanvasEntityDrag.tsx` gains only the
//!   inverse/stroke/region pure helpers mirroring this module.
//!   Capturing strokes in the browser and submitting proposals
//!   through the WASM bridge is NOT_RUN in this slice (no
//!   `node_modules`/`dist` in the workspace to typecheck or smoke
//!   against — declared, not silently passed).

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;

use crate::command::Command;
use crate::component::ComponentInstance;
use crate::composition::{RigPoint, SpaceKind};
use crate::document::{Entity, SceneDocument, Vec2};
use crate::error_code::ErrorCode;
use crate::geometry::{Affine2D, Bounds};
use crate::ids::StableId;
use crate::pending_change_set::{PendingChangeSet, ProposalError};
use crate::rig::evaluate_fk;
use crate::rig_ik::{DEFAULT_IK_TOLERANCE, solve_rig};
use crate::semantic_selection::{
    ObservedRevision, ResolutionContext, Selection, SelectionError, SemanticRef, SemanticTarget,
    document_revision, resolve_ref,
};

/// Sprite entities pick with this world-unit half-extent
/// (mirrors `SPRITE_HALF_EXTENT` in `CanvasEntityDrag.tsx`: an
/// asset-less Sprite2D renders as a 100×100 colour quad).
pub const SPRITE_HALF_EXTENT: f32 = 50.0;
/// Spriteless entities pick with this world-unit half-extent
/// (mirrors `PLAIN_HALF_EXTENT` in the TS picker).
pub const PLAIN_HALF_EXTENT: f32 = 20.0;
/// Minimum pick affordance in screen pixels (mirrors
/// `MIN_PICK_PX` in the TS picker): the effective world tolerance
/// never drops below `MIN_PICK_PX / zoom`.
pub const MIN_PICK_PX: f32 = 12.0;

/// Structured canvas-conversion errors. Selection and proposal
/// failures forward their TASK-247/248 error objects verbatim
/// (same `{code, message}` contract every surface exposes); the
/// canvas-local variants cover viewport/stroke/region shape.
/// Building a proposal through this module never mutates a
/// document, so every error here is a *build-time* rejection.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum CanvasError {
    /// The carried ref no longer resolves (stale revision,
    /// unknown entity/bone, rig-less document), forwarded from
    /// the selection contract.
    #[error(transparent)]
    Selection(#[from] SelectionError),
    /// The built proposal fails shape validation, forwarded from
    /// the transactional contract.
    #[error(transparent)]
    Proposal(#[from] ProposalError),
    /// Viewport geometry is not usable (non-finite field,
    /// non-positive size or zoom).
    #[error("invalid viewport: {0}")]
    InvalidViewport(String),
    /// Structurally malformed canvas input (non-finite point,
    /// empty ids, duplicate marker ids, non-entity trajectory
    /// target, non-world trajectory space, …).
    #[error("invalid canvas input: {0}")]
    InvalidInput(String),
    /// A region drag with zero width or zero height (a click,
    /// not a drag): no region ref is minted.
    #[error("empty region: drag has zero width or height")]
    EmptyRegion,
    /// A stroke/trajectory with fewer than two distinct world
    /// points after collapsing consecutive duplicates.
    #[error("too few points: a trajectory needs at least 2 distinct world points, got {found}")]
    TooFewPoints {
        /// Distinct consecutive-collapsed points found.
        found: usize,
    },
    /// The picked bone is not the effector of any IK goal on its
    /// rig instance; the canvas never invents a chain.
    #[error("no IK goal for bone '{bone}' in rig instance '{instance}'")]
    NoIkGoal {
        /// Rig instance that was looked up.
        instance: StableId,
        /// Bone that has no IK goal.
        bone: StableId,
    },
    /// The existing IK solver rejected the moved goal (state
    /// left unbuilt — no proposal is returned).
    #[error("IK solve failed: {0}")]
    IkSolve(String),
}

impl CanvasError {
    /// Stable machine-readable code shared by every surface.
    pub fn code(&self) -> ErrorCode {
        match self {
            CanvasError::Selection(e) => e.code(),
            CanvasError::Proposal(e) => e.code(),
            CanvasError::InvalidViewport(_) => ErrorCode::InvalidViewport,
            CanvasError::InvalidInput(_) => ErrorCode::InvalidInput,
            CanvasError::EmptyRegion => ErrorCode::EmptyRegion,
            CanvasError::TooFewPoints { .. } => ErrorCode::TooFewPoints,
            CanvasError::NoIkGoal { .. } => ErrorCode::NoIkGoal,
            CanvasError::IkSolve(_) => ErrorCode::IkSolveFailed,
        }
    }

    /// Human-readable message, identical on every surface.
    pub fn message(&self) -> String {
        match self {
            CanvasError::Selection(e) => e.message(),
            CanvasError::Proposal(e) => e.message(),
            other => other.to_string(),
        }
    }

    /// The shared `error` object: `{code, message}` plus typed
    /// detail fields. Selection/proposal failures forward their
    /// contract objects verbatim.
    pub fn error_object(&self) -> Value {
        match self {
            CanvasError::Selection(e) => return e.error_object(),
            CanvasError::Proposal(e) => return e.error_object(),
            _ => {}
        }
        let mut error = json!({ "code": self.code().as_str(), "message": self.message() });
        match self {
            CanvasError::TooFewPoints { found } => {
                error["found"] = json!(found);
            }
            CanvasError::NoIkGoal { instance, bone } => {
                error["instance"] = json!(instance.as_str());
                error["bone"] = json!(bone.as_str());
            }
            _ => {}
        }
        error
    }
}

/// A point in client (screen) pixels — the coordinate pair a
/// pointer event carries (`clientX`/`clientY` in the TS picker).
/// Input only: nothing persisted ever stores this shape.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScreenPoint {
    /// Horizontal client pixel coordinate.
    pub x: f32,
    /// Vertical client pixel coordinate.
    pub y: f32,
}

impl ScreenPoint {
    /// Construct from client x/y pixels.
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// The viewport mapping between client pixels and scene World
/// space, mirroring `CanvasEntityDrag.tsx` exactly:
///
/// ```text
/// clientX = left + pan.x + (width  / 2 + worldX) * zoom
/// clientY = top  + pan.y + (height / 2 - worldY) * zoom
/// ```
///
/// (`left`/`top`/`width`/`height` are the canvas container's
/// bounding rect, `pan`/`zoom` the CSS `.canvas-transform`
/// state.) Construction validates the geometry once; conversions
/// then only validate the point. Points outside the rect convert
/// normally — the mapping is the whole plane, never clamped.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ViewportTransform {
    /// Container rect left edge (client px).
    pub left: f32,
    /// Container rect top edge (client px).
    pub top: f32,
    /// Container rect width (client px, > 0).
    pub width: f32,
    /// Container rect height (client px, > 0).
    pub height: f32,
    /// CSS pan x (client px at zoom 1 scale, as the TS formula).
    pub pan_x: f32,
    /// CSS pan y.
    pub pan_y: f32,
    /// CSS zoom scale (> 0).
    pub zoom: f32,
}

impl ViewportTransform {
    /// Build a validated viewport mapping. Any non-finite field,
    /// non-positive width/height, or non-positive zoom is
    /// [`CanvasError::InvalidViewport`] — a degenerate viewport
    /// would silently corrupt every converted point.
    pub fn new(
        left: f32,
        top: f32,
        width: f32,
        height: f32,
        pan_x: f32,
        pan_y: f32,
        zoom: f32,
    ) -> Result<Self, CanvasError> {
        for (name, v) in [
            ("left", left),
            ("top", top),
            ("width", width),
            ("height", height),
            ("pan_x", pan_x),
            ("pan_y", pan_y),
            ("zoom", zoom),
        ] {
            if !v.is_finite() {
                return Err(CanvasError::InvalidViewport(format!(
                    "{name} must be finite, got {v}"
                )));
            }
        }
        if width <= 0.0 {
            return Err(CanvasError::InvalidViewport(format!(
                "width must be > 0, got {width}"
            )));
        }
        if height <= 0.0 {
            return Err(CanvasError::InvalidViewport(format!(
                "height must be > 0, got {height}"
            )));
        }
        if zoom <= 0.0 {
            return Err(CanvasError::InvalidViewport(format!(
                "zoom must be > 0, got {zoom}"
            )));
        }
        Ok(Self {
            left,
            top,
            width,
            height,
            pan_x,
            pan_y,
            zoom,
        })
    }

    /// Client pixels → World space (the TS `screenToWorld`
    /// formula). The result is the only form in which a gesture
    /// may be persisted or proposed.
    pub fn screen_to_world(&self, p: ScreenPoint) -> Result<Vec2, CanvasError> {
        if !p.x.is_finite() || !p.y.is_finite() {
            return Err(CanvasError::InvalidInput(format!(
                "screen point must be finite, got ({}, {})",
                p.x, p.y
            )));
        }
        Ok(Vec2::new(
            (p.x - self.left - self.pan_x) / self.zoom - self.width / 2.0,
            self.height / 2.0 - (p.y - self.top - self.pan_y) / self.zoom,
        ))
    }

    /// World space → client pixels: the exact algebraic inverse
    /// of [`Self::screen_to_world`] (what the CSS transform draws).
    pub fn world_to_screen(&self, w: Vec2) -> Result<ScreenPoint, CanvasError> {
        if !w.x.is_finite() || !w.y.is_finite() {
            return Err(CanvasError::InvalidInput(format!(
                "world point must be finite, got ({}, {})",
                w.x, w.y
            )));
        }
        Ok(ScreenPoint::new(
            self.left + self.pan_x + (self.width / 2.0 + w.x) * self.zoom,
            self.top + self.pan_y + (self.height / 2.0 - w.y) * self.zoom,
        ))
    }

    /// World units corresponding to [`MIN_PICK_PX`] screen pixels
    /// at this zoom — the minimum pick tolerance (mirrors the TS
    /// picker's `MIN_PICK_PX / zoom`).
    pub fn min_pick_world(&self) -> f32 {
        MIN_PICK_PX / self.zoom
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Hit testing (entity / bone / region)
// ─────────────────────────────────────────────────────────────────────────

/// Own Transform2D translation of an entity, mirroring the TS
/// picker's `ownTranslation` (component type_id ending in
/// `Transform2D`, `values.translation.{x,y}` finite).
fn own_translation(entity: &Entity) -> Option<(crate::schema::ComponentTypeId, Vec2)> {
    let component = entity
        .components
        .iter()
        .find(|c| c.type_id.ends_with("Transform2D"))?;
    let translation = component.values.get("translation")?;
    let x = translation.get("x")?.as_f64()? as f32;
    let y = translation.get("y")?.as_f64()? as f32;
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    Some((component.type_id.clone(), Vec2::new(x, y)))
}

/// World position of an entity: own translation plus every
/// ancestor's (rotation/scale of parents ignored, matching the
/// TS picker's `worldPositionOf` and the editor UI's lack of a
/// composed transform). A parent cycle stops the walk instead of
/// looping; an entity with no Transform2D anywhere in its chain
/// has no world position and cannot be picked.
pub fn entity_world_position(doc: &SceneDocument, entity_id: &StableId) -> Option<Vec2> {
    let mut total: Option<Vec2> = None;
    let mut current = doc.entities.iter().find(|e| &e.id == entity_id)?;
    let mut seen: Vec<StableId> = Vec::new();
    loop {
        if seen.contains(&current.id) {
            break;
        }
        seen.push(current.id.clone());
        if let Some((_, own)) = own_translation(current) {
            total = Some(match total {
                Some(t) => Vec2::new(t.x + own.x, t.y + own.y),
                None => own,
            });
        }
        let Some(parent) = current.parent.as_ref() else {
            break;
        };
        let Some(next) = doc.entities.iter().find(|e| &e.id == parent) else {
            break;
        };
        current = next;
    }
    total
}

/// One entity pick result: the entity, its Transform2D type id
/// (the drag-commit component), its own translation and its
/// ancestor-summed world position.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityHit {
    /// Picked entity identity.
    pub entity: StableId,
    /// Transform2D component type id that positioned it.
    pub type_id: crate::schema::ComponentTypeId,
    /// Own (unparented) translation.
    pub own: Vec2,
    /// Ancestor-summed world position that was hit-tested.
    pub world: Vec2,
}

/// Hit-test a World point against document entities, mirroring
/// the TS picker: entities are tested latest-first (later renders
/// on top, so topmost wins), with a half-extent of
/// [`SPRITE_HALF_EXTENT`] for Sprite2D entities,
/// [`PLAIN_HALF_EXTENT`] otherwise, never below
/// `MIN_PICK_PX / zoom` world units. An invalid zoom (≤ 0 or
/// non-finite) only lifts the pixel floor to 0 — picking stays
/// usable with the base extents; viewport-converted picks always
/// carry a validated zoom. Returns `None` on empty canvas.
pub fn pick_entity_at(doc: &SceneDocument, world: Vec2, zoom: f32) -> Option<EntityHit> {
    if !world.x.is_finite() || !world.y.is_finite() {
        return None;
    }
    let min_half = if zoom.is_finite() && zoom > 0.0 {
        MIN_PICK_PX / zoom
    } else {
        0.0
    };
    for entity in doc.entities.iter().rev() {
        let Some((type_id, own)) = own_translation(entity) else {
            continue;
        };
        let Some(entity_world) = entity_world_position(doc, &entity.id) else {
            continue;
        };
        let has_sprite = entity
            .components
            .iter()
            .any(|c| c.type_id.ends_with("Sprite2D"));
        let half = (if has_sprite {
            SPRITE_HALF_EXTENT
        } else {
            PLAIN_HALF_EXTENT
        })
        .max(min_half);
        if (world.x - entity_world.x).abs() <= half && (world.y - entity_world.y).abs() <= half {
            return Some(EntityHit {
                entity: entity.id.clone(),
                type_id,
                own,
                world: entity_world,
            });
        }
    }
    None
}

/// One bone pick result: owning rig instance, bone, its FK world
/// position (identity rig root) and the distance to the query.
#[derive(Debug, Clone, PartialEq)]
pub struct BoneHit {
    /// Rig instance owning the bone.
    pub instance: StableId,
    /// Picked bone identity.
    pub bone: StableId,
    /// FK world position of the bone origin.
    pub position: Vec2,
    /// Euclidean distance from the query point.
    pub distance: f32,
}

/// Hit-test a World point against rig bones by FK origin
/// (identity root — the same space [`IkGoal::target`] and
/// `RigStudioState::set_ik_target` use; see module limits).
/// Nearest bone within `tolerance` wins; ties keep registry
/// order (first encountered). A document without rig state, a
/// non-finite query, or a negative/non-finite tolerance yields
/// `None`.
pub fn pick_bone_at(doc: &SceneDocument, world: Vec2, tolerance: f32) -> Option<BoneHit> {
    if !world.x.is_finite() || !world.y.is_finite() || !tolerance.is_finite() || tolerance < 0.0 {
        return None;
    }
    let state = doc.rig_studio()?;
    let mut best: Option<BoneHit> = None;
    for instance in &state.instances {
        let Some(def) = state
            .definitions
            .iter()
            .find(|d| d.id == instance.definition_id)
        else {
            continue;
        };
        let Ok(fk) = evaluate_fk(&def.skeleton, Some(&instance.pose)) else {
            continue;
        };
        for bone in &def.skeleton.bones {
            let Some(affine) = fk.get(&bone.id) else {
                continue;
            };
            let pos = Vec2::new(affine.e, affine.f);
            let distance = ((world.x - pos.x).powi(2) + (world.y - pos.y).powi(2)).sqrt();
            if distance <= tolerance && best.as_ref().is_none_or(|b| distance < b.distance) {
                best = Some(BoneHit {
                    instance: instance.id.clone(),
                    bone: bone.id.clone(),
                    position: pos,
                    distance,
                });
            }
        }
    }
    best
}

/// Pick at a client-pixel point through a validated viewport:
/// convert to World, then bone (tolerance = the viewport's
/// minimum pick size in world units) before entity — bones are
/// drawn over the scene picks they belong to and are the
/// smaller target, so the nearer semantic wins. Returns the
/// [`SemanticTarget`] to stamp; `None` means empty canvas (the
/// TS picker's no-op click). Stamp it against `doc` with
/// [`SemanticRef::for_entity`]/[`SemanticRef::for_bone`] to get
/// the revision-pinned ref every surface resolves identically.
pub fn pick_at(
    doc: &SceneDocument,
    viewport: &ViewportTransform,
    screen: ScreenPoint,
) -> Result<Option<SemanticTarget>, CanvasError> {
    let world = viewport.screen_to_world(screen)?;
    if let Some(hit) = pick_bone_at(doc, world, viewport.min_pick_world()) {
        return Ok(Some(SemanticTarget::Bone {
            instance: hit.instance,
            bone: hit.bone,
        }));
    }
    Ok(pick_entity_at(doc, world, viewport.zoom)
        .map(|hit| SemanticTarget::Entity { entity: hit.entity }))
}

/// Like [`pick_at`] but stamps the revision-pinned
/// [`SemanticRef`] immediately (entity refs against the document
/// revision, bone refs against the current rig revision).
pub fn pick_ref_at(
    doc: &SceneDocument,
    viewport: &ViewportTransform,
    screen: ScreenPoint,
) -> Result<Option<SemanticRef>, CanvasError> {
    Ok(match pick_at(doc, viewport, screen)? {
        Some(SemanticTarget::Entity { entity }) => Some(SemanticRef::for_entity(doc, entity)),
        Some(SemanticTarget::Bone { instance, bone }) => {
            Some(SemanticRef::for_bone(doc, instance, bone))
        }
        // Region targets are minted by drags, never by picks.
        Some(SemanticTarget::Region { .. }) | Some(SemanticTarget::Asset { .. }) | None => None,
    })
}

/// Normalize two World points into region [`Bounds`] (min ≤ max
/// per axis, ready to stamp a region ref). Zero width or height
/// is [`CanvasError::EmptyRegion`]; non-finite corners are
/// [`CanvasError::InvalidInput`].
pub fn region_bounds_from_world(a: Vec2, b: Vec2) -> Result<Bounds, CanvasError> {
    for v in [a.x, a.y, b.x, b.y] {
        if !v.is_finite() {
            return Err(CanvasError::InvalidInput(format!(
                "region corner must be finite, got ({a:?}) / ({b:?})"
            )));
        }
    }
    let bounds = Bounds {
        min: Vec2::new(a.x.min(b.x), a.y.min(b.y)),
        max: Vec2::new(a.x.max(b.x), a.y.max(b.y)),
    };
    if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return Err(CanvasError::EmptyRegion);
    }
    Ok(bounds)
}

/// A marquee drag in client pixels → normalized World-space
/// region bounds (corners may be dragged in any direction).
pub fn region_from_screen_drag(
    viewport: &ViewportTransform,
    a: ScreenPoint,
    b: ScreenPoint,
) -> Result<Bounds, CanvasError> {
    let wa = viewport.screen_to_world(a)?;
    let wb = viewport.screen_to_world(b)?;
    region_bounds_from_world(wa, wb)
}

/// Entities whose world centre (ancestor-summed translation,
/// exactly the position picking uses) lies inside `bounds`,
/// inclusive, in document order.
pub fn entities_in_region(doc: &SceneDocument, bounds: &Bounds) -> Vec<StableId> {
    doc.entities
        .iter()
        .filter(|e| {
            entity_world_position(doc, &e.id).is_some_and(|p| {
                p.x >= bounds.min.x
                    && p.x <= bounds.max.x
                    && p.y >= bounds.min.y
                    && p.y <= bounds.max.y
            })
        })
        .map(|e| e.id.clone())
        .collect()
}

/// The selection a marquee drag proposes: the region ref first
/// (World space, stamped with the document revision), then one
/// entity ref per entity whose centre fell inside the drag — an
/// intention/annotation over it covers the area and its contents.
/// Every ref is stamped against `doc` as observed now.
pub fn region_selection(doc: &SceneDocument, bounds: Bounds) -> Selection {
    let mut refs = vec![SemanticRef::for_region(doc, SpaceKind::World, bounds)];
    refs.extend(
        entities_in_region(doc, &bounds)
            .into_iter()
            .map(|id| SemanticRef::for_entity(doc, id)),
    );
    Selection::new(refs)
}

// ─────────────────────────────────────────────────────────────────────────
// Strokes, trajectories and IK goals → proposals
// ─────────────────────────────────────────────────────────────────────────

/// Convert a drawn stroke (client pixels, in gesture order) to
/// World points through `viewport`. Consecutive duplicates
/// collapse (a pointermove stream repeats the same pixel);
/// non-consecutive repeats are kept — a path may revisit a point.
/// This is a pure conversion: it validates finiteness but does
/// not demand a minimum count (trajectories do, see
/// [`SemanticTrajectory::new`]).
pub fn stroke_to_world_points(
    viewport: &ViewportTransform,
    stroke: &[ScreenPoint],
) -> Result<Vec<Vec2>, CanvasError> {
    let mut out: Vec<Vec2> = Vec::with_capacity(stroke.len());
    for p in stroke {
        let w = viewport.screen_to_world(*p)?;
        if out.last() != Some(&w) {
            out.push(w);
        }
    }
    Ok(out)
}

/// A trajectory proposed for one entity: the revision-stamped
/// entity ref it applies to, its coordinate space (always
/// [`SpaceKind::World`] in this slice — scene entities live in
/// World space, and a screen-space trajectory is meaningless
/// once the viewport moves), and the ordered world points.
/// Carries no screen coordinate anywhere.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SemanticTrajectory {
    /// Entity the trajectory applies to, stamped at gesture time.
    pub target: SemanticRef,
    /// Coordinate space of `points` (must be `World`).
    pub space: SpaceKind,
    /// Ordered world points (≥ 2 distinct consecutive points).
    pub points: Vec<Vec2>,
}

impl SemanticTrajectory {
    /// Build and validate a trajectory from World points.
    /// Consecutive duplicates collapse; fewer than two remaining
    /// points is [`CanvasError::TooFewPoints`], a non-entity
    /// target or a non-World space is
    /// [`CanvasError::InvalidInput`], and any non-finite point is
    /// rejected — never clamped.
    pub fn new(
        target: SemanticRef,
        space: SpaceKind,
        points: Vec<Vec2>,
    ) -> Result<Self, CanvasError> {
        if !matches!(target.target, SemanticTarget::Entity { .. }) {
            return Err(CanvasError::InvalidInput(format!(
                "trajectory target must be an entity ref, got {}",
                target.kind()
            )));
        }
        if space != SpaceKind::World {
            return Err(CanvasError::InvalidInput(format!(
                "trajectory space must be world, got {space}"
            )));
        }
        let mut deduped: Vec<Vec2> = Vec::with_capacity(points.len());
        for p in points {
            if !p.x.is_finite() || !p.y.is_finite() {
                return Err(CanvasError::InvalidInput(format!(
                    "trajectory point must be finite, got ({}, {})",
                    p.x, p.y
                )));
            }
            if deduped.last() != Some(&p) {
                deduped.push(p);
            }
        }
        if deduped.len() < 2 {
            return Err(CanvasError::TooFewPoints {
                found: deduped.len(),
            });
        }
        Ok(Self {
            target,
            space,
            points: deduped,
        })
    }

    /// Build a trajectory from a drawn screen stroke for
    /// `entity`, stamping the entity ref against `doc` exactly as
    /// observed now. Conversion goes through
    /// [`stroke_to_world_points`] — the resulting points are
    /// World space; the input pixels are not retained.
    pub fn from_screen_stroke(
        doc: &SceneDocument,
        viewport: &ViewportTransform,
        entity: StableId,
        stroke: &[ScreenPoint],
    ) -> Result<Self, CanvasError> {
        let points = stroke_to_world_points(viewport, stroke)?;
        Self::new(
            SemanticRef::for_entity(doc, entity),
            SpaceKind::World,
            points,
        )
    }
}

/// Turn a trajectory into a reviewable Human
/// [`PendingChangeSet`]: one `CreateEntity` op per waypoint —
/// Transform2D at the world point plus an asset-less Sprite2D
/// colour quad (the preview's existing fallback rendering) —
/// named `"<entity> waypoint <i>"` with id
/// `"<marker_id_prefix>_<i>"`. Approving the proposal (TASK-248
/// atomic apply through the Bevy processor) materializes the
/// trajectory as ordinary authored entities the preview spawns
/// at those exact world positions; rejecting it leaves the
/// document byte-identical. The proposal is stamped with the
/// trajectory target's observed revision (base guard) and carries
/// the target ref as its selection, so a document that moved
/// since the gesture conflicts typed at propose/preview/apply —
/// it is never silently re-stamped here. Duplicate marker ids
/// already in `doc` fail typed instead of minting over them.
pub fn trajectory_change_set(
    doc: &SceneDocument,
    trajectory: &SemanticTrajectory,
    change_id: &str,
    marker_id_prefix: &str,
    submitted_at_ms: u64,
) -> Result<PendingChangeSet, CanvasError> {
    trajectory.validate_shape_only()?;
    let resolved = resolve_ref(doc, &ResolutionContext::default(), &trajectory.target)?;
    let entity_name = match &resolved.target {
        crate::semantic_selection::ResolvedTarget::Entity { name, .. } => name.clone(),
        other => {
            return Err(CanvasError::InvalidInput(format!(
                "trajectory target resolved to {}, expected entity",
                other.kind()
            )));
        }
    };
    if marker_id_prefix.trim().is_empty() {
        return Err(CanvasError::InvalidInput(
            "marker id prefix must be non-empty".to_string(),
        ));
    }
    let mut ops = Vec::with_capacity(trajectory.points.len());
    for (i, point) in trajectory.points.iter().enumerate() {
        let marker_id = StableId::new(format!("{marker_id_prefix}_{i}"));
        if doc.entities.iter().any(|e| e.id == marker_id) {
            return Err(CanvasError::InvalidInput(format!(
                "waypoint marker id '{marker_id}' already exists in the document"
            )));
        }
        let command = Command::CreateEntity {
            id: marker_id,
            name: format!("{entity_name} waypoint {i}"),
            components: vec![
                ComponentInstance {
                    type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
                    values: json!({
                        "translation": {"x": point.x, "y": point.y},
                        "rotation": 0.0,
                        "scale": {"x": 1.0, "y": 1.0},
                    }),
                },
                ComponentInstance {
                    type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
                    values: json!({
                        "asset": "",
                        "color": {"r": 1.0, "g": 0.75, "b": 0.25, "a": 1.0},
                        "anchor": "Center",
                    }),
                },
            ],
        };
        ops.push(serde_json::to_value(command).expect("command serializes"));
    }
    let cs = PendingChangeSet {
        id: change_id.to_string(),
        origin: crate::transaction::ChangeOrigin::Human,
        actor: crate::principal::Principal::User,
        rationale: format!(
            "semantic canvas trajectory for {entity_name}: {} waypoint(s) in world space",
            trajectory.points.len()
        ),
        ops,
        submitted_at_ms,
        base_revision: Some(trajectory.target.observed_revision.clone()),
        selection: Some(Selection::single(trajectory.target.clone())),
    };
    cs.validate_shape()?;
    Ok(cs)
}

impl SemanticTrajectory {
    /// Re-run [`Self::new`]'s invariants for a deserialized or
    /// hand-built trajectory before it becomes a proposal.
    fn validate_shape_only(&self) -> Result<(), CanvasError> {
        // `new` is the normalizing constructor; re-validating via
        // a clone keeps one source of truth for the rules.
        Self::new(self.target.clone(), self.space, self.points.clone())?;
        Ok(())
    }
}

/// An IK goal proposed from the canvas: the picked bone ref and
/// the drawn target in rig/world space (identity rig root — the
/// space `IkGoal.target` lives in).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IkCanvasProposal {
    /// Bone the goal applies to, stamped at gesture time.
    pub bone: SemanticRef,
    /// Desired effector position in rig space (world units, y-up).
    pub target: Vec2,
}

impl IkCanvasProposal {
    /// Build and validate a proposal from a rig-space target.
    /// The bone ref must be a bone ref and the target finite.
    pub fn new(bone: SemanticRef, target: Vec2) -> Result<Self, CanvasError> {
        if !matches!(bone.target, SemanticTarget::Bone { .. }) {
            return Err(CanvasError::InvalidInput(format!(
                "IK proposal bone must be a bone ref, got {}",
                bone.kind()
            )));
        }
        if !target.x.is_finite() || !target.y.is_finite() {
            return Err(CanvasError::InvalidInput(format!(
                "IK target must be finite, got ({}, {})",
                target.x, target.y
            )));
        }
        Ok(Self { bone, target })
    }

    /// Build a proposal from a screen-space drag end-point:
    /// the pixel converts through `viewport` to the rig/world
    /// target. The pixel itself is not retained.
    pub fn from_screen_point(
        viewport: &ViewportTransform,
        bone: SemanticRef,
        screen: ScreenPoint,
    ) -> Result<Self, CanvasError> {
        let target = viewport.screen_to_world(screen)?;
        Self::new(bone, target)
    }
}

/// Turn an IK canvas proposal into a reviewable Human
/// [`PendingChangeSet`] whose single op replaces the rig studio
/// state: the target instance's IK goal for the picked effector
/// bone moves to the proposed target and the pose is re-solved
/// once with the existing solver (`solve_rig`, identity root),
/// then the canonical compatibility view is refreshed and the
/// whole state validated — exactly the write
/// `RigStudioState::set_ik_target` performs for the selected
/// instance, generalized to the picked instance. A bone with no
/// IK goal on its instance is [`CanvasError::NoIkGoal`]; a stale
/// bone ref conflicts through selection resolution. The proposal
/// base guard is the current *document* revision (bone refs
/// guard on the rig revision via the selection, as TASK-247
/// defines; the document revision additionally covers the rig
/// state stored inside the document). Applying it poses the rig
/// in the Bevy preview runtime; this builder applies nothing.
pub fn ik_goal_change_set(
    doc: &SceneDocument,
    proposal: &IkCanvasProposal,
    change_id: &str,
    submitted_at_ms: u64,
) -> Result<PendingChangeSet, CanvasError> {
    // Re-validate: proposals can arrive deserialized.
    let proposal = IkCanvasProposal::new(proposal.bone.clone(), proposal.target)?;
    let (instance_id, bone_id) = match &proposal.bone.target {
        SemanticTarget::Bone { instance, bone } => (instance.clone(), bone.clone()),
        other => {
            return Err(CanvasError::InvalidInput(format!(
                "IK proposal bone must be a bone ref, got {}",
                other.kind()
            )));
        }
    };
    resolve_ref(doc, &ResolutionContext::default(), &proposal.bone)?;
    let mut state = doc
        .rig_studio()
        .ok_or_else(|| CanvasError::Selection(SelectionError::NoRigState))?;
    let definition = state
        .definitions
        .iter()
        .find(|d| {
            state
                .instances
                .iter()
                .any(|i| i.id == instance_id && i.definition_id == d.id)
        })
        .ok_or_else(|| {
            CanvasError::Selection(SelectionError::UnknownInstance(instance_id.clone()))
        })?
        .clone();
    let skeleton = definition.skeleton.clone();
    let instance = state
        .instances
        .iter_mut()
        .find(|i| i.id == instance_id)
        .expect("instance located above");
    let goal_index = instance
        .ik_goals
        .iter()
        .position(|g| g.effector == bone_id)
        .ok_or_else(|| CanvasError::NoIkGoal {
            instance: instance_id.clone(),
            bone: bone_id.clone(),
        })?;
    instance.ik_goals[goal_index].target = RigPoint::new(proposal.target.x, proposal.target.y);
    let goals = instance.ik_goals.clone();
    let pose = instance.pose.clone();
    let solution = solve_rig(
        &skeleton,
        Some(&pose),
        &Affine2D::identity(),
        &goals,
        &[],
        DEFAULT_IK_TOLERANCE,
    )
    .map_err(|e| CanvasError::IkSolve(e.to_string()))?;
    instance.ik_goals = goals;
    instance.pose = solution.pose;
    state.refresh_compat_view();
    state
        .validate()
        .map_err(|e| CanvasError::IkSolve(e.to_string()))?;
    let cs = PendingChangeSet {
        id: change_id.to_string(),
        origin: crate::transaction::ChangeOrigin::Human,
        actor: crate::principal::Principal::User,
        rationale: format!(
            "semantic canvas IK goal for bone {bone_id} in instance {instance_id} -> ({}, {}) rig space",
            proposal.target.x, proposal.target.y
        ),
        ops: vec![
            serde_json::to_value(Command::SetRigStudioState { state: Some(state) })
                .expect("command serializes"),
        ],
        submitted_at_ms,
        base_revision: Some(ObservedRevision::new(document_revision(doc))),
        selection: Some(Selection::single(proposal.bone.clone())),
    };
    cs.validate_shape()?;
    Ok(cs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Entity;
    use crate::ids::LocalId;
    use crate::rig_studio::RigStudioState;
    use crate::rig_templates::{RigTemplateKind, RigTemplateParams};
    use crate::semantic_selection::{resolve_selection, resolve_selection as resolve_sel};
    use std::collections::BTreeMap;

    fn viewport() -> ViewportTransform {
        // left=100, top=50, 800x600, pan (10, -20), zoom 2.
        ViewportTransform::new(100.0, 50.0, 800.0, 600.0, 10.0, -20.0, 2.0).unwrap()
    }

    fn entity(id: &str, name: &str, x: f32, y: f32, sprite: bool, parent: Option<&str>) -> Entity {
        let mut components = vec![ComponentInstance {
            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
            values: json!({"translation": {"x": x, "y": y}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}),
        }];
        if sprite {
            components.push(ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
                values: json!({"asset": "", "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}}),
            });
        }
        Entity {
            id: StableId::new(id),
            local_id: LocalId::new(id),
            name: name.to_string(),
            parent: parent.map(StableId::new),
            components,
            extension_data: BTreeMap::new(),
        }
    }

    fn platform_doc() -> SceneDocument {
        let mut doc = SceneDocument::default();
        doc.entities
            .push(entity("platform", "Platform", 40.0, -110.0, true, None));
        doc.entities
            .push(entity("coin", "Coin", 300.0, 200.0, true, None));
        doc
    }

    fn rig_doc() -> (SceneDocument, StableId, StableId, StableId) {
        // (doc, instance, effector-of-ik-goal, root bone)
        let state = RigStudioState::from_template(
            RigTemplateKind::Biped,
            &RigTemplateParams {
                size: 180.0,
                segments: 2,
                limb_pairs: 0,
                limb_segments: 0,
            },
            42,
        )
        .expect("template rig");
        let instance = state.selected_instance.clone().expect("selected");
        let effector = state.ik_goals[0].effector.clone();
        let root_bone = state.skeleton.bones[0].id.clone();
        let mut doc = platform_doc();
        doc.set_rig_studio(Some(state));
        (doc, instance, effector, root_bone)
    }

    fn fk_position(doc: &SceneDocument, bone: &StableId) -> Vec2 {
        let state = doc.rig_studio().expect("rig");
        let positions = state.world_positions(None).expect("fk");
        positions[bone]
    }

    fn approx(a: Vec2, b: Vec2, eps: f32) -> bool {
        (a.x - b.x).abs() <= eps && (a.y - b.y).abs() <= eps
    }

    #[test]
    fn viewport_conversions_match_ts_formula_literals() {
        // Hand-computed from CanvasEntityDrag.tsx:
        //   worldX = (clientX - left - pan.x)/zoom - width/2
        //   worldY = height/2 - (clientY - top - pan.y)/zoom
        let vp = viewport();
        // (510, 330): x=(510-100-10)/2-400=-200; y=300-(330-50+20)/2=150.
        let w = vp.screen_to_world(ScreenPoint::new(510.0, 330.0)).unwrap();
        assert_eq!(w, Vec2::new(-200.0, 150.0));
        // Centre of the rect at pan 0/zoom would be world origin;
        // here pan offsets it: (110, 30) -> (0-400? no:)
        // x=(110-100-10)/2-400=-400; y=300-(30-50+20)/2=300.
        let w = vp.screen_to_world(ScreenPoint::new(110.0, 30.0)).unwrap();
        assert_eq!(w, Vec2::new(-400.0, 300.0));
        // Inverse direction, literals the other way.
        let s = vp.world_to_screen(Vec2::new(-200.0, 150.0)).unwrap();
        assert_eq!(s, ScreenPoint::new(510.0, 330.0));
    }

    #[test]
    fn viewport_roundtrips_both_directions_including_outside_rect() {
        let vp = viewport();
        for world in [
            Vec2::new(0.0, 0.0),
            Vec2::new(40.0, -110.0),
            Vec2::new(-999.5, 1234.25),
            Vec2::new(5000.0, -5000.0), // far outside the rect: no clamp
        ] {
            let screen = vp.world_to_screen(world).unwrap();
            let back = vp.screen_to_world(screen).unwrap();
            assert!(
                approx(back, world, 1e-3),
                "{world:?} -> {screen:?} -> {back:?}"
            );
        }
        for screen in [
            ScreenPoint::new(0.0, 0.0),
            ScreenPoint::new(100.0, 50.0),
            ScreenPoint::new(-250.0, 900.0),
        ] {
            let world = vp.screen_to_world(screen).unwrap();
            let back = vp.world_to_screen(world).unwrap();
            assert!(
                (back.x - screen.x).abs() <= 1e-3 && (back.y - screen.y).abs() <= 1e-3,
                "{screen:?} -> {world:?} -> {back:?}"
            );
        }
    }

    #[test]
    fn viewport_rejects_degenerate_geometry_typed() {
        for (l, t, w, h, px, py, z) in [
            (0.0, 0.0, 800.0, 600.0, 0.0, 0.0, 0.0),  // zoom 0
            (0.0, 0.0, 800.0, 600.0, 0.0, 0.0, -1.0), // zoom < 0
            (0.0, 0.0, 0.0, 600.0, 0.0, 0.0, 1.0),    // width 0
            (0.0, 0.0, 800.0, -5.0, 0.0, 0.0, 1.0),   // height < 0
            (f32::NAN, 0.0, 800.0, 600.0, 0.0, 0.0, 1.0),
            (0.0, 0.0, 800.0, 600.0, f32::INFINITY, 0.0, 1.0),
            (0.0, 0.0, 800.0, 600.0, 0.0, 0.0, f32::NAN),
        ] {
            let err = ViewportTransform::new(l, t, w, h, px, py, z).expect_err("degenerate");
            assert_eq!(err.code().as_str(), "invalid_viewport", "{err:?}");
        }
        let vp = viewport();
        let err = vp
            .screen_to_world(ScreenPoint::new(f32::NAN, 0.0))
            .expect_err("nan point");
        assert_eq!(err.code().as_str(), "invalid_input");
        assert_eq!(err.error_object()["code"], "invalid_input");
    }

    #[test]
    fn pick_entity_through_screen_point_hits_platform() {
        let doc = platform_doc();
        let vp = viewport();
        let screen = vp.world_to_screen(Vec2::new(40.0, -110.0)).unwrap();
        let target = pick_at(&doc, &vp, screen).expect("pick").expect("hit");
        assert_eq!(
            target,
            SemanticTarget::Entity {
                entity: StableId::new("platform")
            }
        );
        // The stamped ref resolves (TASK-247) to the platform.
        let r = pick_ref_at(&doc, &vp, screen).unwrap().unwrap();
        let resolved = resolve_sel(&doc, &ResolutionContext::default(), &Selection::single(r))
            .expect("resolves");
        assert_eq!(resolved.len(), 1);
    }

    #[test]
    fn pick_empty_canvas_and_topmost_wins() {
        let mut doc = platform_doc();
        let vp = viewport();
        // Far corner of the world: nothing there.
        let far = vp.world_to_screen(Vec2::new(5000.0, 5000.0)).unwrap();
        assert!(pick_at(&doc, &vp, far).unwrap().is_none());
        // Overlapping entity appended later renders on top (TS rule).
        doc.entities
            .push(entity("overlay", "Overlay", 45.0, -105.0, false, None));
        let screen = vp.world_to_screen(Vec2::new(42.0, -108.0)).unwrap();
        let target = pick_at(&doc, &vp, screen).unwrap().unwrap();
        assert_eq!(
            target,
            SemanticTarget::Entity {
                entity: StableId::new("overlay")
            }
        );
        // And the world-space helper agrees.
        let hit = pick_entity_at(&doc, Vec2::new(42.0, -108.0), 2.0).unwrap();
        assert_eq!(hit.entity, StableId::new("overlay"));
        assert_eq!(hit.world, Vec2::new(45.0, -105.0));
    }

    #[test]
    fn pick_child_uses_ancestor_sum() {
        let mut doc = SceneDocument::default();
        doc.entities
            .push(entity("parent", "Parent", 100.0, 0.0, false, None));
        doc.entities
            .push(entity("child", "Child", 10.0, 5.0, false, Some("parent")));
        assert_eq!(
            entity_world_position(&doc, &StableId::new("child")),
            Some(Vec2::new(110.0, 5.0))
        );
        let hit = pick_entity_at(&doc, Vec2::new(112.0, 6.0), 1.0).expect("hit");
        assert_eq!(hit.entity, StableId::new("child"));
        assert_eq!(hit.own, Vec2::new(10.0, 5.0));
        assert_eq!(hit.world, Vec2::new(110.0, 5.0));
    }

    #[test]
    fn pick_bone_at_fk_position_beats_entity() {
        let (doc, instance, effector, _root) = rig_doc();
        let pos = fk_position(&doc, &effector);
        let hit = pick_bone_at(&doc, pos, 5.0).expect("bone hit");
        assert_eq!(hit.bone, effector);
        assert_eq!(hit.instance, instance);
        assert!(hit.distance <= 1e-4);
        // Through the screen door with a rig-less entity also under
        // the point, the bone wins (smaller target drawn over).
        let mut doc2 = doc.clone();
        doc2.entities
            .push(entity("under", "Under", pos.x, pos.y, true, None));
        let vp = ViewportTransform::new(0.0, 0.0, 800.0, 600.0, 0.0, 0.0, 1.0).unwrap();
        let screen = vp.world_to_screen(pos).unwrap();
        let target = pick_at(&doc2, &vp, screen).unwrap().unwrap();
        assert_eq!(
            target,
            SemanticTarget::Bone {
                instance: instance.clone(),
                bone: effector.clone()
            }
        );
        // The bone ref resolves through TASK-247 registries.
        let r = SemanticRef::for_bone(&doc, instance, effector);
        assert!(resolve_ref(&doc, &ResolutionContext::default(), &r).is_ok());
    }

    #[test]
    fn region_drag_normalizes_and_selects_contents() {
        let doc = platform_doc();
        let vp = viewport();
        // Drag from bottom-right to top-left (reversed corners).
        let a = vp.world_to_screen(Vec2::new(350.0, -200.0)).unwrap();
        let b = vp.world_to_screen(Vec2::new(-100.0, 300.0)).unwrap();
        let bounds = region_from_screen_drag(&vp, a, b).expect("region");
        assert_eq!(bounds.min, Vec2::new(-100.0, -200.0));
        assert_eq!(bounds.max, Vec2::new(350.0, 300.0));
        // Platform (40,-110) inside; Coin (300,200) inside too.
        assert_eq!(
            entities_in_region(&doc, &bounds),
            vec![StableId::new("platform"), StableId::new("coin")]
        );
        let selection = region_selection(&doc, bounds);
        assert_eq!(selection.refs[0].kind(), "region");
        assert_eq!(selection.refs.len(), 3);
        // The region selection resolves identically via TASK-247.
        let resolved =
            resolve_selection(&doc, &ResolutionContext::default(), &selection).expect("resolves");
        assert_eq!(resolved.len(), 3);
        assert_eq!(resolved[0].semantic_target(), selection.refs[0].target);
    }

    #[test]
    fn region_empty_drag_is_typed_not_a_ref() {
        let vp = viewport();
        let p = vp.world_to_screen(Vec2::new(10.0, 10.0)).unwrap();
        let err = region_from_screen_drag(&vp, p, p).expect_err("click is not a region");
        assert_eq!(err.code().as_str(), "empty_region");
        // Zero-height drag (horizontal line) is also empty-area.
        let q = vp.world_to_screen(Vec2::new(200.0, 10.0)).unwrap();
        let err = region_bounds_from_world(Vec2::new(0.0, 5.0), Vec2::new(9.0, 5.0))
            .expect_err("line region");
        assert_eq!(err.code().as_str(), "empty_region");
        let _ = q;
        let err = region_bounds_from_world(Vec2::new(0.0, f32::NAN), Vec2::new(9.0, 5.0))
            .expect_err("nan corner");
        assert_eq!(err.code().as_str(), "invalid_input");
    }

    #[test]
    fn stroke_converts_dedups_and_trajectory_validates() {
        let doc = platform_doc();
        let vp = viewport();
        let w1 = Vec2::new(40.0, -110.0);
        let w2 = Vec2::new(120.0, -60.0);
        let w3 = Vec2::new(40.0, -110.0); // revisit kept (non-consecutive)
        let stroke = vec![
            vp.world_to_screen(w1).unwrap(),
            vp.world_to_screen(w1).unwrap(), // consecutive dup collapses
            vp.world_to_screen(w2).unwrap(),
            vp.world_to_screen(w3).unwrap(),
        ];
        let world_points = stroke_to_world_points(&vp, &stroke).unwrap();
        assert_eq!(world_points.len(), 3);
        assert!(approx(world_points[0], w1, 1e-3));
        assert!(approx(world_points[1], w2, 1e-3));
        assert!(approx(world_points[2], w3, 1e-3));

        let traj =
            SemanticTrajectory::from_screen_stroke(&doc, &vp, StableId::new("platform"), &stroke)
                .expect("trajectory");
        assert_eq!(traj.space, SpaceKind::World);
        assert_eq!(traj.points.len(), 3);

        // One distinct point (however often drawn) is no trajectory.
        let one = vec![stroke[0], stroke[0], stroke[0]];
        let err =
            SemanticTrajectory::from_screen_stroke(&doc, &vp, StableId::new("platform"), &one)
                .expect_err("too few");
        assert_eq!(err.code().as_str(), "too_few_points");
        assert_eq!(err.error_object()["found"], 1);

        // Non-world space and non-entity targets are invalid input.
        let target = SemanticRef::for_entity(&doc, StableId::new("platform"));
        let err = SemanticTrajectory::new(target.clone(), SpaceKind::Image, vec![w1, w2])
            .expect_err("image space");
        assert_eq!(err.code().as_str(), "invalid_input");
    }

    #[test]
    fn trajectory_change_set_stamps_world_only_proposal() {
        let doc = platform_doc();
        let vp = viewport();
        // World (40,-110) at this viewport is client:
        // x = 100+10+(400+40)*2 = 990; y = 50-20+(300+110)*2 = 850.
        let s1 = vp.world_to_screen(Vec2::new(40.0, -110.0)).unwrap();
        assert_eq!(s1, ScreenPoint::new(990.0, 850.0));
        let stroke = vec![
            s1,
            vp.world_to_screen(Vec2::new(120.0, -60.0)).unwrap(),
            vp.world_to_screen(Vec2::new(200.0, -110.0)).unwrap(),
        ];
        let traj =
            SemanticTrajectory::from_screen_stroke(&doc, &vp, StableId::new("platform"), &stroke)
                .unwrap();
        let cs = trajectory_change_set(&doc, &traj, "cs-canvas-1", "wp_platform", 42)
            .expect("changeset");
        assert_eq!(cs.origin, crate::transaction::ChangeOrigin::Human);
        assert_eq!(cs.actor, crate::principal::Principal::User);
        assert_eq!(cs.ops.len(), 3);
        assert_eq!(
            cs.base_revision.as_ref().unwrap().as_str(),
            document_revision(&doc)
        );
        let selection = cs.selection.clone().expect("selection stamped");
        let resolved =
            resolve_selection(&doc, &ResolutionContext::default(), &selection).expect("resolves");
        assert_eq!(resolved.len(), 1);
        cs.validate_against(&doc, &ResolutionContext::default())
            .expect("validates against observed doc");
        // Ops carry world points; the client pixels (990/850) appear nowhere in them.
        let ops_wire = serde_json::to_string(&cs.ops).unwrap();
        assert!(ops_wire.contains("\"x\":40.0"), "{ops_wire}");
        assert!(ops_wire.contains("\"y\":-110.0"), "{ops_wire}");
        assert!(!ops_wire.contains("990"), "screen x leaked: {ops_wire}");
        assert!(!ops_wire.contains("850"), "screen y leaked: {ops_wire}");
        // Typed ops are CreateEntity markers at the world points.
        let typed = cs.typed_ops().expect("typed");
        for (i, op) in typed.iter().enumerate() {
            match op {
                Command::CreateEntity {
                    id,
                    name,
                    components,
                } => {
                    assert_eq!(id.as_str(), format!("wp_platform_{i}"));
                    assert!(name.contains("waypoint"), "{name}");
                    assert_eq!(components.len(), 2);
                }
                other => panic!("expected CreateEntity, got {other:?}"),
            }
        }
        // Duplicate marker prefix fails typed at build time.
        let mut doc2 = doc.clone();
        doc2.entities.push(entity(
            "wp_platform_0",
            "Preexisting",
            0.0,
            0.0,
            false,
            None,
        ));
        // (Rebuild the trajectory against doc2 so its ref is fresh;
        // the marker collision is what must fail.)
        let traj2 =
            SemanticTrajectory::from_screen_stroke(&doc2, &vp, StableId::new("platform"), &stroke)
                .unwrap();
        let err = trajectory_change_set(&doc2, &traj2, "cs-dup", "wp_platform", 43)
            .expect_err("duplicate marker");
        assert_eq!(err.code().as_str(), "invalid_input");
    }

    #[test]
    fn trajectory_change_set_unknown_or_stale_target_fails_typed() {
        let mut doc = platform_doc();
        let vp = viewport();
        let stroke = vec![
            vp.world_to_screen(Vec2::new(40.0, -110.0)).unwrap(),
            vp.world_to_screen(Vec2::new(120.0, -60.0)).unwrap(),
        ];
        // Unknown entity: resolution fails in the builder.
        let ghost =
            SemanticTrajectory::from_screen_stroke(&doc, &vp, StableId::new("ghost"), &stroke)
                .unwrap();
        let err = trajectory_change_set(&doc, &ghost, "cs-ghost", "wp_ghost", 1)
            .expect_err("unknown entity");
        assert_eq!(err.code().as_str(), "unknown_entity");

        // Stale: document moves after the gesture; the built
        // proposal conflicts at validate (never re-stamped).
        let traj =
            SemanticTrajectory::from_screen_stroke(&doc, &vp, StableId::new("platform"), &stroke)
                .unwrap();
        let cs = trajectory_change_set(&doc, &traj, "cs-stale", "wp_platform", 2).unwrap();
        doc.entities[0].name = "Moved".to_string();
        let err = cs
            .validate_against(&doc, &ResolutionContext::default())
            .expect_err("stale proposal");
        assert_eq!(err.code().as_str(), "revision_conflict");
    }

    #[test]
    fn ik_goal_change_set_moves_effector_to_drawn_target() {
        let (doc, instance, effector, _root) = rig_doc();
        let state = doc.rig_studio().unwrap();
        let middle = state.ik_goals[0].middle.clone();
        // Target: current FK position of the middle bone — inside
        // the chain's reach by construction.
        let target = fk_position(&doc, &middle);
        let bone_ref = SemanticRef::for_bone(&doc, instance.clone(), effector.clone());
        let proposal = IkCanvasProposal::new(bone_ref, target).unwrap();
        let cs = ik_goal_change_set(&doc, &proposal, "cs-ik-1", 7).expect("ik changeset");
        assert_eq!(cs.ops.len(), 1);
        assert_eq!(
            cs.base_revision.as_ref().unwrap().as_str(),
            document_revision(&doc)
        );
        let typed = cs.typed_ops().unwrap();
        let Command::SetRigStudioState {
            state: Some(new_state),
        } = &typed[0]
        else {
            panic!("expected SetRigStudioState, got {:?}", typed[0]);
        };
        let inst = new_state
            .instances
            .iter()
            .find(|i| i.id == instance)
            .expect("instance");
        assert_eq!(inst.ik_goals[0].target.x, target.x);
        assert_eq!(inst.ik_goals[0].target.y, target.y);
        // FK of the new pose puts the effector at the target.
        let def = new_state
            .definitions
            .iter()
            .find(|d| d.id == inst.definition_id)
            .unwrap();
        let fk = evaluate_fk(&def.skeleton, Some(&inst.pose)).unwrap();
        let eff = fk.get(&effector).unwrap();
        let dist = ((eff.e - target.x).powi(2) + (eff.f - target.y).powi(2)).sqrt();
        assert!(dist < 0.5, "effector should reach target, dist {dist}");
        cs.validate_against(&doc, &ResolutionContext::default())
            .expect("validates against observed doc");
    }

    #[test]
    fn ik_goal_from_screen_and_no_goal_typed() {
        let (doc, instance, effector, root_bone) = rig_doc();
        let vp = ViewportTransform::new(0.0, 0.0, 800.0, 600.0, 0.0, 0.0, 1.0).unwrap();
        let bone_ref = SemanticRef::for_bone(&doc, instance.clone(), effector.clone());
        let state = doc.rig_studio().unwrap();
        let middle_pos = fk_position(&doc, &state.ik_goals[0].middle);
        let screen = vp.world_to_screen(middle_pos).unwrap();
        let proposal =
            IkCanvasProposal::from_screen_point(&vp, bone_ref, screen).expect("proposal");
        assert!(approx(proposal.target, middle_pos, 1e-3));

        // The root bone is no IK effector: typed no_ik_goal.
        let root_ref = SemanticRef::for_bone(&doc, instance, root_bone.clone());
        let proposal = IkCanvasProposal::new(root_ref, middle_pos).unwrap();
        let err = ik_goal_change_set(&doc, &proposal, "cs-ik-x", 1).expect_err("no goal");
        assert_eq!(err.code().as_str(), "no_ik_goal");
        assert_eq!(err.error_object()["bone"], root_bone.as_str());
    }
}
