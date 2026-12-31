//! PhysicsEditor geometry and authoring (TASK-223, composable-studio C17).
//!
//! The layer C03 (`geometry`) explicitly deferred to C17: alpha
//! auto-trace, contour simplification, convex decomposition, and the
//! collider authoring types (shapes, materials, collision filters,
//! sensors, hitbox/hurtbox roles) built on the shared
//! [`Silhouette`](crate::geometry::Silhouette) contract. One authored
//! collider bakes — explicitly, never implicitly — to simple CCW
//! [`ColliderPolygon`]s that the render mesh already triangulates
//! from, so sprite outline and physics outline cannot drift apart.
//!
//! ## Conventions
//!
//! - Y-up everywhere, following C03: outer contours CCW, holes CW,
//!   colliders always emitted CCW. The one y-down input is
//!   [`AlphaImage`] (row 0 = top row of the image); tracing flips it
//!   explicitly (`y_up = height - 1 - row` per pixel cell) — never
//!   silently, mirroring the C03 image-space rule.
//! - Degenerate input is a typed [`PhysicsError`], never silent
//!   garbage: empty alpha, invalid tolerance/radius/material/filter,
//!   self-intersecting or zero-area contours, and hash mismatches are
//!   all rejected loudly.
//! - Identity: an [`AuthoredCollider`] carries its own caller-minted
//!   [`StableId`](crate::ids::StableId) (the repo pattern — ids are
//!   caller-owned, this module mints none), independent of its
//!   optional owner entity. Re-baking the same source with the same
//!   options/material/filter/role reproduces the same
//!   `bake_hash`; editing `source` does **not** mutate the baked
//!   polygons until [`AuthoredCollider::rebake`] is called, and
//!   [`AuthoredCollider::is_stale`] reports that drift (the seam
//!   C24 Asset Doctor validates against).
//!
//! ## Algorithms (declared policies)
//!
//! - **Alpha trace**: boundary-edge extraction over the unit square
//!   of every opaque pixel (alpha ≥ threshold), stitched into loops
//!   with a left-turn preference at saddle vertices, then canonically
//!   ordered (same image ⇒ same contours ⇒ same bake hash, every
//!   process). Traced area equals the opaque pixel count exactly
//!   (unit cells); holes are real hole contours, a hole touching the
//!   image border becomes a notch in its outer contour. Diagonally
//!   touching opaque regions share a lattice point (a pinch), which
//!   is not a simple silhouette under the C03 contract:
//!   [`trace_alpha`] rejects it with
//!   [`GeometryError::UnsupportedTopology`] instead of emitting an
//!   invalid silhouette — connect such regions orthogonally first.
//! - **Simplification**: Douglas–Peucker with point-to-**segment**
//!   distance (so the guarantee is w.r.t. the simplified segments
//!   themselves, not the infinite chord line). Closed contours are
//!   split at the point farthest from vertex 0 and simplified as two
//!   open chains. A closed contour that collapses below 3 points or
//!   zero area is a `Degenerate` error; [`simplify_silhouette`]
//!   re-validates the result, so a simplification that would
//!   self-intersect fails loudly instead of being returned.
//! - **Convex decomposition**: Hertel–Mehlhorn-style greedy merging
//!   over the C03 ear-clipping triangulation (holes bridged by C03):
//!   repeatedly merge the first adjacent triangle pair whose union
//!   loop is convex and whose area matches the pair sum. Deterministic
//!   scan order; not a minimum partition.
//! - **Contact queries** ([`contact_between`], [`find_contacts`]):
//!   exact polygon overlap (inclusive edges/vertices, the same
//!   tie-break as `editor-bevy::positional_sensors`), gated by
//!   [`CollisionFilter::collides_with`] and the role matrix in
//!   [`contact_kind`]. This is contact *detection* at the sensor
//!   level — the same level the existing positional sensors and the
//!   gameplay-runtime hazard/pickup contacts already operate at —
//!   not body dynamics (see the backend evaluation below).
//! - **Baked-contour contact tape** ([`run_baked_contact_tape`],
//!   TASK-773): replays one probe centre per tick against a baked
//!   collider and records, per tick, the exact contact beside the
//!   visible-contour and bounds verdicts; [`assess_contact_destination`]
//!   blocks any destination that consumes only bounds from claiming
//!   contour compatibility (the AABB-validity gap TASK-223's sensor
//!   witness only compared at bounds level).
//! - **Material combining** (preview rule, declared): friction and
//!   density combine by geometric mean, restitution by maximum. A
//!   dynamics backend may override with its own combine rule; the
//!   authored per-collider values are the contract.
//!
//! ## Backend evaluation (evidence first, no engine adopted)
//!
//! crates.io index queried 2026-12-23 (`cargo search` / `cargo info`):
//!
//! | Crate | Latest stable | License (SPDX) | Key pins | Verdict |
//! |-------|---------------|----------------|----------|---------|
//! | rapier2d | 0.36.1 | Apache-2.0 | rust ≥1.86; nalgebra 0.35, parry2d 0.31, simba (direct) | Not adopted now: engine-agnostic, so Bevy integration still needs a glue/runtime layer (syncing transforms, mapping our document runtime) — exactly the parallel runtime this slice must not create. Heavy compile (parry + nalgebra + spade/rstar transitives) against the WASM budget (ADR-0029). |
//! | avian2d | 0.8.0 | MIT OR Apache-2.0 | bevy 0.20 (matches the workspace pin 0.20.1), parry2d 0.31 | **Preferred candidate for C23**, not adopted here: ECS/XPBD-native to the stack this editor already runs, but adopting it forks dynamics beside `gameplay-runtime`'s existing movement/jump systems (TASK-190: deliberately witness impulses, *not* a simulator) before C23 decides who owns body dynamics. Authoring must be backend-neutral first — that is this slice. |
//! | parry2d | 0.31.1 | Apache-2.0 | collision detection only | Not adopted: our detection queries are exact for these polygons with zero new dependencies; parry arrives with whichever engine C23 adopts. |
//!
//! Decision: **no new dependency** (`Cargo.toml`/`Cargo.lock`
//! unchanged). Body simulation (gravity, resting, penetration
//! resolution) is **NOT_RUN** in this slice — declared, not silently
//! absent — with the conversion contract ready for C23: baked
//! polygons + [`PhysicsMaterial`] + [`CollisionFilter`] + role map
//! 1:1 onto a backend collider (rapier `ColliderBuilder` / avian
//! `Collider`, sensor flag from non-`Solid` roles, collision groups
//! from the filter). Contact *detection*, filters and sensor/hit
//! semantics are implemented and fixture-tested here at the sensor
//! level, on top of the already-tested positional-sensor runtime.
//!
//! ## Publication and surfaces
//!
//! [`PhysicsStudioState`] persists under [`PHYSICS_STUDIO_KEY`] in
//! `SceneDocument::extension_data` and mutates only through
//! `Command::SetPhysicsStudioState`, so authoring/rebake ride the
//! document operation log (undo/redo) exactly like C12/C14 studio
//! states. All types are serde, so SDK/DSL/CLI/MCP/WebMCP/Code Mode
//! adapters can carry them verbatim once wired.
//!
//! Explicitly **NOT_RUN** in this slice:
//!
//! - **Body dynamics** (gravity/resting/resolution): backend deferred
//!   to C23 per the evaluation above. No home-grown integrator is
//!   shipped disguised as physics.
//! - **GUI shape editor panel**: delivered by TASK-772 (Colisiones
//!   full-window studio) on top of the pure ops here — trace from
//!   sprite alpha, contour/simplification/pieces overlay, and the
//!   atomic [`PhysicsStudioState::move_collider_vertex`] drag
//!   committed as one `SetPhysicsStudioState` operation.
//! - **WASM bridge / frontend ops**: the `physics_studio_*` bridge
//!   (editor-bevy `wasm_physics_studio`) and the `physics-*`
//!   `editor-scene-cli` family (editor-application `scene_cli`)
//!   are thin adapters over this module (TASK-772); `editor-model`
//!   itself compiles for wasm32 (pure `f32` math + `sha2`, no new
//!   deps).

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::document::{SceneDocument, Vec2};
use crate::geometry::{
    Bounds, ColliderPolygon, FillRule, GeometryError, Silhouette, Winding, normalize_winding,
    signed_area, winding_of,
};
use crate::ids::StableId;

// ─────────────────────────────────────────────────────────────────────────
// Errors
// ─────────────────────────────────────────────────────────────────────────

/// Errors returned by physics authoring, baking and contact queries.
/// Degenerate or malformed input always fails loudly here.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum PhysicsError {
    /// Underlying C03 geometry error (degenerate, non-finite,
    /// self-intersecting, unsupported topology, …).
    #[error(transparent)]
    Geometry(#[from] GeometryError),
    /// The alpha image has no opaque pixel at the trace threshold:
    /// there is no silhouette to trace. Typed instead of an empty
    /// silhouette so callers cannot bake a collider from nothing.
    #[error("empty alpha: no pixel at or above the trace threshold")]
    EmptyAlpha,
    /// The alpha buffer does not match its declared dimensions
    /// (zero size, or `alpha.len() != width * height`).
    #[error("invalid alpha image: {0}")]
    InvalidAlpha(String),
    /// Simplification/flattening tolerance is negative or non-finite.
    #[error("invalid tolerance: {0}")]
    InvalidTolerance(String),
    /// A capsule/circle radius is zero, negative or non-finite.
    #[error("invalid radius: {0}")]
    InvalidRadius(String),
    /// Material values out of range (friction < 0, restitution
    /// outside [0, 1], density ≤ 0, non-finite).
    #[error("invalid material: {0}")]
    InvalidMaterial(String),
    /// Collision filter belongs to no layer (`membership == 0`).
    #[error("invalid collision filter: {0}")]
    InvalidFilter(String),
    /// Authored shape parameters are structurally invalid (too few
    /// segments, non-finite points, …) beyond the specific variants.
    #[error("invalid shape: {0}")]
    InvalidShape(String),
    /// Studio state validation failed (duplicate id, unsupported
    /// version, bake-hash mismatch, …).
    #[error("invalid physics studio state: {0}")]
    InvalidState(String),
    /// No collider with this id exists in the studio state.
    #[error("unknown collider: {0}")]
    UnknownCollider(StableId),
    /// A vertex edit cannot be applied: contour/vertex out of
    /// range, a parametric source with no editable vertices, a
    /// non-finite point, or a moved shape that fails to bake
    /// (TASK-772). The edited collider/state is left untouched —
    /// the last valid baked result survives — and the message
    /// names the offending vertex so the authoring surface can
    /// point at it instead of reporting a bare failure.
    #[error(
        "invalid vertex edit on collider {collider} contour {contour} vertex {vertex}: {reason}"
    )]
    InvalidVertex {
        /// Collider the edit targeted.
        collider: StableId,
        /// Source contour index the edit targeted.
        contour: usize,
        /// Vertex index within the contour the edit targeted.
        vertex: usize,
        /// Why the edit was refused (range, parametric source, or
        /// the underlying bake/validation failure, verbatim).
        reason: String,
    },
}

fn vsub(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x - b.x, a.y - b.y)
}
fn vadd(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x + b.x, a.y + b.y)
}
fn vmul(a: Vec2, s: f32) -> Vec2 {
    Vec2::new(a.x * s, a.y * s)
}
fn vlen(a: Vec2) -> f32 {
    (a.x * a.x + a.y * a.y).sqrt()
}
fn vfinite(a: Vec2) -> bool {
    a.x.is_finite() && a.y.is_finite()
}

// ─────────────────────────────────────────────────────────────────────────
// Alpha tracing
// ─────────────────────────────────────────────────────────────────────────

/// Row-major alpha buffer, y-down like every image: `alpha[row * width
/// + col]`, row 0 = top row. Tracing flips to C03 y-up explicitly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlphaImage {
    /// Image width in pixels (> 0).
    pub width: u32,
    /// Image height in pixels (> 0).
    pub height: u32,
    /// Per-pixel alpha, top row first; length must be `width * height`.
    pub alpha: Vec<u8>,
}

impl AlphaImage {
    /// Validated constructor: dimensions > 0 and buffer exactly
    /// `width * height` bytes, else [`PhysicsError::InvalidAlpha`].
    pub fn new(width: u32, height: u32, alpha: Vec<u8>) -> Result<Self, PhysicsError> {
        if width == 0 || height == 0 {
            return Err(PhysicsError::InvalidAlpha(format!(
                "dimensions must be positive, got {width}x{height}"
            )));
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| {
                PhysicsError::InvalidAlpha(format!("dimensions {width}x{height} overflow usize"))
            })?;
        if alpha.len() != expected {
            return Err(PhysicsError::InvalidAlpha(format!(
                "alpha buffer has {} bytes, expected {expected} for {width}x{height}",
                alpha.len()
            )));
        }
        Ok(Self {
            width,
            height,
            alpha,
        })
    }

    /// Fully opaque (`value`) rectangle — the fixture-friendly
    /// constructor for tests and procedural fills.
    pub fn filled(width: u32, height: u32, value: u8) -> Result<Self, PhysicsError> {
        let n = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| PhysicsError::InvalidAlpha("dimensions overflow usize".into()))?;
        Self::new(width, height, vec![value; n])
    }

    /// Number of pixels at or above `threshold`.
    pub fn opaque_count(&self, threshold: u8) -> usize {
        self.alpha.iter().filter(|&&a| a >= threshold).count()
    }
}

/// Parameters for [`trace_alpha`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraceOptions {
    /// A pixel is opaque iff its alpha ≥ threshold (0..=255).
    pub threshold: u8,
}

impl Default for TraceOptions {
    fn default() -> Self {
        Self { threshold: 128 }
    }
}

/// One pixel-cell corner in trace grid space (integer lattice points,
/// y-up: cell `(x, y)` is the unit square `[x, x+1] × [y, y+1]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct GridPt {
    x: i32,
    y: i32,
}

/// Trace an alpha image to a normalized [`Silhouette`] (outer CCW,
/// holes CW, collinear lattice points removed) via directed boundary
/// edges of the opaque unit cells.
///
/// The traced area equals the opaque pixel count exactly. Degenerate
/// cases are explicit: no opaque pixel ⇒ [`PhysicsError::EmptyAlpha`];
/// a single pixel traces to its 1×1 square; a fully opaque image to
/// the image rectangle; diagonally touching opaque regions (a lattice
/// pinch point) are rejected with
/// [`GeometryError::UnsupportedTopology`] because the union is not a
/// simple silhouette; a hole that reaches the image border is a notch
/// in the outer contour, not a hole contour.
pub fn trace_alpha(image: &AlphaImage, options: &TraceOptions) -> Result<Silhouette, PhysicsError> {
    // Re-validate: fields are public, so a hand-built struct may lie.
    let checked = AlphaImage {
        width: image.width,
        height: image.height,
        alpha: image.alpha.clone(),
    };
    let _ = AlphaImage::new(checked.width, checked.height, checked.alpha.clone())?;
    let w = image.width as i32;
    let h = image.height as i32;
    let threshold = options.threshold;
    let opaque = |col: i32, row: i32| -> bool {
        if col < 0 || row < 0 || col >= w || row >= h {
            return false;
        }
        image.alpha[(row as usize) * (w as usize) + col as usize] >= threshold
    };
    if image.opaque_count(threshold) == 0 {
        return Err(PhysicsError::EmptyAlpha);
    }
    // Directed boundary edges, interior on the left (CCW outers).
    let mut starts: std::collections::HashMap<GridPt, Vec<GridPt>> =
        std::collections::HashMap::new();
    let push_edge =
        |from: GridPt, to: GridPt, starts: &mut std::collections::HashMap<GridPt, Vec<GridPt>>| {
            starts.entry(from).or_default().push(to);
        };
    for row in 0..h {
        let y0 = h - 1 - row; // y-down row -> y-up cell row
        for col in 0..w {
            if !opaque(col, row) {
                continue;
            }
            let (x0, x1, y1) = (col, col + 1, y0 + 1);
            // Bottom side (image row below = y-up below).
            if !opaque(col, row + 1) {
                push_edge(
                    GridPt { x: x0, y: y0 },
                    GridPt { x: x1, y: y0 },
                    &mut starts,
                );
            }
            // Right side.
            if !opaque(col + 1, row) {
                push_edge(
                    GridPt { x: x1, y: y0 },
                    GridPt { x: x1, y: y1 },
                    &mut starts,
                );
            }
            // Top side (image row above = y-up above).
            if !opaque(col, row - 1) {
                push_edge(
                    GridPt { x: x1, y: y1 },
                    GridPt { x: x0, y: y1 },
                    &mut starts,
                );
            }
            // Left side.
            if !opaque(col - 1, row) {
                push_edge(
                    GridPt { x: x0, y: y1 },
                    GridPt { x: x0, y: y0 },
                    &mut starts,
                );
            }
        }
    }
    // Stitch edges into loops. At each vertex prefer the left turn,
    // then straight, then right, then back: at a saddle (diagonal
    // touch) the left turn keeps the two cells in separate loops.
    let mut contours: Vec<Vec<Vec2>> = Vec::new();
    let mut raw_loops: Vec<Vec<GridPt>> = Vec::new();
    while let Some((start, ends)) = starts.iter().next().map(|(k, v)| (*k, v.clone())) {
        let first_end = ends[0];
        if let Some(v) = starts.get_mut(&start) {
            v.remove(0);
            if v.is_empty() {
                starts.remove(&start);
            }
        }
        let mut loop_pts: Vec<GridPt> = vec![start, first_end];
        let mut prev = start;
        let mut current = first_end;
        while current != start {
            let Some(candidates) = starts.get(&current).cloned() else {
                break;
            };
            if candidates.is_empty() {
                break;
            }
            let dir = (current.x - prev.x, current.y - prev.y);
            let rank = |next: GridPt| -> u8 {
                let d2 = (next.x - current.x, next.y - current.y);
                let cross = dir.0 * d2.1 - dir.1 * d2.0;
                let dot = dir.0 * d2.0 + dir.1 * d2.1;
                if cross > 0 {
                    0 // left
                } else if dot > 0 {
                    1 // straight
                } else if cross < 0 {
                    2 // right
                } else {
                    3 // back
                }
            };
            let mut best = 0usize;
            for i in 1..candidates.len() {
                if rank(candidates[i]) < rank(candidates[best]) {
                    best = i;
                }
            }
            let next = candidates[best];
            if let Some(v) = starts.get_mut(&current) {
                v.remove(best);
                if v.is_empty() {
                    // Clone key first to satisfy the borrow checker.
                    let key = current;
                    starts.remove(&key);
                }
            }
            loop_pts.push(next);
            prev = current;
            current = next;
        }
        if loop_pts.last() == Some(&start) {
            loop_pts.pop();
        }
        raw_loops.push(loop_pts.clone());
        // Compress collinear runs (wrap-around included).
        let n = loop_pts.len();
        if n >= 3 {
            let mut pts: Vec<Vec2> = Vec::with_capacity(n);
            for i in 0..n {
                let p = loop_pts[i];
                let a = loop_pts[(i + n - 1) % n];
                let b = loop_pts[(i + 1) % n];
                let cross = (p.x - a.x) * (b.y - p.y) - (p.y - a.y) * (b.x - p.x);
                if cross != 0 {
                    pts.push(Vec2::new(p.x as f32, p.y as f32));
                }
            }
            if pts.len() >= 3 {
                contours.push(pts);
            }
        }
    }
    // Pinch detection: diagonally touching opaque regions share one
    // lattice point between loops (or repeat it within one loop).
    // The union is then not a simple silhouette under the C03
    // contract (touching contours are non-simple), so reject it
    // explicitly instead of emitting an invalid silhouette.
    {
        let mut seen_pts: std::collections::HashSet<GridPt> = std::collections::HashSet::new();
        for lp in &raw_loops {
            for p in lp {
                if !seen_pts.insert(*p) {
                    return Err(PhysicsError::Geometry(
                        GeometryError::UnsupportedTopology(
                            "alpha trace has a pinch point (diagonally touching opaque regions); connect them orthogonally or separate them to author this shape"
                                .to_string(),
                        ),
                    ));
                }
            }
        }
    }
    // Canonical loop order/rotation: stitching starts at an arbitrary
    // hash-map edge, so without this the same image could trace to
    // differently ordered contours (and different bake hashes) per
    // process. Each contour rotates to its lexicographically
    // smallest point; contours sort by their point sequences.
    for contour in &mut contours {
        if contour.len() > 1 {
            let mut min_idx = 0usize;
            for i in 1..contour.len() {
                let (a, b) = (contour[i], contour[min_idx]);
                if a.x.total_cmp(&b.x) == std::cmp::Ordering::Less
                    || (a.x.total_cmp(&b.x) == std::cmp::Ordering::Equal
                        && a.y.total_cmp(&b.y) == std::cmp::Ordering::Less)
                {
                    min_idx = i;
                }
            }
            contour.rotate_left(min_idx);
        }
    }
    contours.sort_by(|a, b| {
        for (p, q) in a.iter().zip(b.iter()) {
            let ord = p.x.total_cmp(&q.x).then_with(|| p.y.total_cmp(&q.y));
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
        }
        a.len().cmp(&b.len())
    });
    let sil = Silhouette {
        contours,
        fill_rule: FillRule::NonZero,
    }
    .normalized();
    sil.validate()?;
    Ok(sil)
}

// ─────────────────────────────────────────────────────────────────────────
// Simplification (Douglas–Peucker)
// ─────────────────────────────────────────────────────────────────────────

fn check_simplify_tolerance(tolerance: f32) -> Result<(), PhysicsError> {
    if !tolerance.is_finite() || tolerance < 0.0 {
        return Err(PhysicsError::InvalidTolerance(format!(
            "simplification tolerance must be finite and >= 0, got {tolerance}"
        )));
    }
    Ok(())
}

/// Distance from `p` to segment `ab` (projection clamped to the
/// segment — this is what makes the Douglas–Peucker guarantee below
/// hold w.r.t. the simplified segments themselves).
fn point_segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = vsub(b, a);
    let len2 = ab.x * ab.x + ab.y * ab.y;
    if len2 == 0.0 {
        return vlen(vsub(p, a));
    }
    let t = (((p.x - a.x) * ab.x + (p.y - a.y) * ab.y) / len2).clamp(0.0, 1.0);
    vlen(vsub(p, vadd(a, vmul(ab, t))))
}

fn dp_open(points: &[Vec2], tolerance: f32) -> Vec<Vec2> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut stack: Vec<(usize, usize)> = vec![(0, points.len() - 1)];
    while let Some((lo, hi)) = stack.pop() {
        if hi <= lo + 1 {
            continue;
        }
        let mut farthest: Option<usize> = None;
        let mut farthest_dist = tolerance;
        for i in (lo + 1)..hi {
            let d = point_segment_distance(points[i], points[lo], points[hi]);
            if d > farthest_dist {
                farthest_dist = d;
                farthest = Some(i);
            }
        }
        if let Some(i) = farthest {
            keep[i] = true;
            stack.push((lo, i));
            stack.push((i, hi));
        }
    }
    points
        .iter()
        .zip(keep.iter())
        .filter(|(_, k)| **k)
        .map(|(p, _)| *p)
        .collect()
}

/// Douglas–Peucker simplification of one polyline.
///
/// Guarantee (tested): every dropped point lies within `tolerance`
/// of a kept segment of the result. `tolerance == 0` keeps every
/// non-collinear point (collinear interior points are still dropped
/// — they carry no shape information). Negative/non-finite tolerance
/// is [`PhysicsError::InvalidTolerance`].
///
/// Closed polylines are split at the point farthest from vertex 0
/// into two open chains. Contract for degenerate closed input: fewer
/// than 3 distinct points, or a result that collapses to zero area
/// (e.g. an all-collinear "contour"), is a
/// [`GeometryError::Degenerate`] error — never a 2-point ring. Open
/// collinear polylines legitimately collapse to their two endpoints.
pub fn simplify_polyline(
    points: &[Vec2],
    closed: bool,
    tolerance: f32,
) -> Result<Vec<Vec2>, PhysicsError> {
    check_simplify_tolerance(tolerance)?;
    if points.iter().any(|p| !vfinite(*p)) {
        return Err(PhysicsError::Geometry(GeometryError::NonFinite));
    }
    // Drop consecutive duplicates and a duplicated closing point.
    let mut pts: Vec<Vec2> = Vec::with_capacity(points.len());
    for &p in points {
        if pts.last() != Some(&p) {
            pts.push(p);
        }
    }
    if closed && pts.len() > 1 && pts.first() == pts.last() {
        pts.pop();
    }
    if !closed {
        if pts.is_empty() {
            return Err(PhysicsError::Geometry(GeometryError::Empty));
        }
        return Ok(dp_open(&pts, tolerance));
    }
    if pts.len() < 3 {
        return Err(PhysicsError::Geometry(GeometryError::Degenerate(format!(
            "closed contour needs at least 3 distinct points, got {}",
            pts.len()
        ))));
    }
    let anchor = pts[0];
    let mut far = 0usize;
    let mut far_dist = -1.0f32;
    for (i, p) in pts.iter().enumerate() {
        let d = vlen(vsub(*p, anchor));
        if d > far_dist {
            far_dist = d;
            far = i;
        }
    }
    let chain1: Vec<Vec2> = pts[..=far].to_vec();
    let mut chain2: Vec<Vec2> = pts[far..].to_vec();
    chain2.push(anchor);
    let s1 = dp_open(&chain1, tolerance);
    let s2 = dp_open(&chain2, tolerance);
    let mut out: Vec<Vec2> = Vec::with_capacity(s1.len() + s2.len());
    out.extend_from_slice(&s1[..s1.len().saturating_sub(1)]);
    out.extend_from_slice(&s2[..s2.len().saturating_sub(1)]);
    if out.len() < 3 {
        return Err(PhysicsError::Geometry(GeometryError::Degenerate(
            "simplification collapsed a closed contour below 3 points".to_string(),
        )));
    }
    if winding_of(&out) == Winding::Degenerate {
        return Err(PhysicsError::Geometry(GeometryError::Degenerate(
            "simplification collapsed a closed contour to zero area".to_string(),
        )));
    }
    Ok(out)
}

/// Simplify every contour of a silhouette at `tolerance`, preserving
/// each contour's winding, then normalize (outer CCW / hole CW) and
/// **validate**: a simplification that self-intersects or degenerates
/// is an error, never a returned invalid silhouette. (Douglas–
/// Peucker on pathological inputs can introduce crossings; the
/// contract here is "valid result or loud error", and callers that
/// need a guaranteed-valid result at any tolerance must handle the
/// error — bake paths do.)
pub fn simplify_silhouette(sil: &Silhouette, tolerance: f32) -> Result<Silhouette, PhysicsError> {
    check_simplify_tolerance(tolerance)?;
    sil.validate()?;
    let mut contours: Vec<Vec<Vec2>> = Vec::with_capacity(sil.contours.len());
    for contour in &sil.contours {
        let want = winding_of(contour);
        let mut simplified = simplify_polyline(contour, true, tolerance)?;
        if want != Winding::Degenerate {
            simplified = normalize_winding(&simplified, want);
        }
        contours.push(simplified);
    }
    let out = Silhouette {
        contours,
        fill_rule: sil.fill_rule,
    }
    .normalized();
    out.validate()?;
    Ok(out)
}

// ─────────────────────────────────────────────────────────────────────────
// Convex decomposition
// ─────────────────────────────────────────────────────────────────────────

fn contour_eps(points: &[Vec2]) -> f32 {
    let mut min = points.first().copied().unwrap_or(Vec2::new(0.0, 0.0));
    let mut max = min;
    for p in points {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    let diag = vlen(vsub(max, min)).max(1.0);
    diag * diag * 1e-12
}

/// True when `points` (either winding) form a convex ring: every
/// consecutive turn has the same sign (collinear turns allowed) and
/// the enclosed area is non-zero.
pub fn is_convex(points: &[Vec2]) -> bool {
    if points.len() < 3 {
        return false;
    }
    if winding_of(points) == Winding::Degenerate {
        return false;
    }
    let eps = contour_eps(points);
    let mut sign = 0i32;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        let c = points[(i + 2) % points.len()];
        let cross = (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x);
        if cross.abs() <= eps {
            continue;
        }
        let s = if cross > 0.0 { 1 } else { -1 };
        if sign == 0 {
            sign = s;
        } else if s != sign {
            return false;
        }
    }
    true
}

/// Try to merge two CCW polygons sharing exactly one directed edge
/// pair (a→b in one, b→a in the other). Returns the union loop only
/// when it is convex and its area matches the pair sum — the two
/// guards that make greedy merging sound.
fn try_merge(a: &[Vec2], b: &[Vec2], eps: f32) -> Option<Vec<Vec2>> {
    let directed = |pts: &[Vec2]| -> Vec<(Vec2, Vec2)> {
        (0..pts.len())
            .map(|i| (pts[i], pts[(i + 1) % pts.len()]))
            .collect()
    };
    let ea = directed(a);
    let eb = directed(b);
    let mut shared: Option<(Vec2, Vec2)> = None;
    for &(p, q) in &ea {
        if eb.contains(&(q, p)) {
            shared = Some((p, q));
            break;
        }
    }
    let (p, q) = shared?;
    let mut rest: Vec<(Vec2, Vec2)> = Vec::with_capacity(ea.len() + eb.len() - 2);
    let mut skipped_fwd = false;
    for e in ea.iter().chain(eb.iter()) {
        if !skipped_fwd && *e == (p, q) {
            skipped_fwd = true;
            continue;
        }
        if *e == (q, p) && skipped_fwd {
            // Skip exactly one reverse copy. Tracked by removing the
            // first matching (q,p) after the forward skip is armed.
            // (Recomputed below via a second pass marker.)
            continue;
        }
        rest.push(*e);
    }
    // The loop above may have skipped more than one (q,p) if it
    // recurs; polygons here are simple with unique vertices, so at
    // most one copy exists. Stitch the remainder into one loop.
    if rest.is_empty() {
        return None;
    }
    let start = rest[0].0;
    let mut out: Vec<Vec2> = Vec::with_capacity(rest.len());
    let mut current = start;
    while let Some(pos) = rest.iter().position(|&(f, _)| f == current) {
        let (_, to) = rest.remove(pos);
        out.push(current);
        current = to;
        if current == start {
            break;
        }
    }
    if current != start || !rest.is_empty() || out.len() < 3 {
        return None;
    }
    if !is_convex(&out) {
        return None;
    }
    let merged_area = signed_area(&out);
    let pair_area = signed_area(a) + signed_area(b);
    if merged_area <= 0.0 || (merged_area - pair_area).abs() > eps.sqrt().max(pair_area * 1e-4) {
        return None;
    }
    Some(out)
}

/// Decompose a silhouette into convex [`ColliderPolygon`] pieces
/// whose union is exactly the silhouette (holes included: they are
/// bridged by the C03 triangulation, so no piece covers hole area).
///
/// Method: C03 ear-clipping triangulation, then deterministic greedy
/// Hertel–Mehlhorn merging of adjacent triangles whenever the union
/// stays convex. Guarantees (tested): sum of piece areas equals the
/// silhouette area, and every piece is convex and CCW.
pub fn convex_decompose(sil: &Silhouette) -> Result<Vec<ColliderPolygon>, PhysicsError> {
    let mesh = sil.triangulate()?;
    let vertices = &mesh.vertices;
    let mut pieces: Vec<Vec<Vec2>> = Vec::new();
    for tri in mesh.indices.chunks_exact(3) {
        let mut pts = vec![
            vertices[tri[0] as usize],
            vertices[tri[1] as usize],
            vertices[tri[2] as usize],
        ];
        let area = signed_area(&pts);
        if area.abs() <= 0.0 {
            continue; // zero-area bridge sliver: contributes nothing
        }
        if area < 0.0 {
            pts.reverse();
        }
        pieces.push(pts);
    }
    if pieces.is_empty() {
        return Err(PhysicsError::Geometry(GeometryError::Degenerate(
            "triangulation produced no area".to_string(),
        )));
    }
    let eps = contour_eps(vertices);
    'restart: loop {
        let mut merged_any = false;
        'scan: for i in 0..pieces.len() {
            for j in (i + 1)..pieces.len() {
                if let Some(m) = try_merge(&pieces[i].clone(), &pieces[j].clone(), eps) {
                    pieces[i] = m;
                    pieces.remove(j);
                    merged_any = true;
                    break 'scan;
                }
            }
        }
        if !merged_any {
            break 'restart;
        }
    }
    Ok(pieces
        .into_iter()
        .map(|points| ColliderPolygon { points })
        .collect())
}

/// Convex decomposition of one simple collider polygon (no holes —
/// use [`convex_decompose`] for holed silhouettes).
pub fn convex_decompose_polygon(
    polygon: &ColliderPolygon,
) -> Result<Vec<ColliderPolygon>, PhysicsError> {
    let sil = Silhouette::single(polygon.points.clone(), FillRule::NonZero);
    convex_decompose(&sil)
}

// ─────────────────────────────────────────────────────────────────────────
// Materials, filters, roles
// ─────────────────────────────────────────────────────────────────────────

/// Per-collider physical material (authored data, validated).
/// Friction/restitution/density semantics are the backend contract:
/// whichever engine C23 adopts consumes these values verbatim.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PhysicsMaterial {
    /// Coulomb friction coefficient (finite, ≥ 0).
    pub friction: f32,
    /// Bounciness in `[0, 1]` (0 = fully inelastic).
    pub restitution: f32,
    /// Mass density in arbitrary authored units (finite, > 0).
    pub density: f32,
}

impl Default for PhysicsMaterial {
    fn default() -> Self {
        Self {
            friction: 0.5,
            restitution: 0.0,
            density: 1.0,
        }
    }
}

impl PhysicsMaterial {
    /// Validated constructor.
    pub fn new(friction: f32, restitution: f32, density: f32) -> Result<Self, PhysicsError> {
        let m = Self {
            friction,
            restitution,
            density,
        };
        m.validate()?;
        Ok(m)
    }

    /// Range/finiteness validation: friction finite ≥ 0, restitution
    /// finite in `[0, 1]`, density finite > 0.
    pub fn validate(&self) -> Result<(), PhysicsError> {
        if !self.friction.is_finite() || self.friction < 0.0 {
            return Err(PhysicsError::InvalidMaterial(format!(
                "friction must be finite and >= 0, got {}",
                self.friction
            )));
        }
        if !self.restitution.is_finite() || !(0.0..=1.0).contains(&self.restitution) {
            return Err(PhysicsError::InvalidMaterial(format!(
                "restitution must be finite and in [0, 1], got {}",
                self.restitution
            )));
        }
        if !self.density.is_finite() || self.density <= 0.0 {
            return Err(PhysicsError::InvalidMaterial(format!(
                "density must be finite and > 0, got {}",
                self.density
            )));
        }
        Ok(())
    }

    /// Declared preview combine rule for a contact pair: friction
    /// and density by geometric mean, restitution by maximum. A
    /// dynamics backend may replace this with its own rule; the
    /// authored values above stay the contract.
    pub fn combined_with(&self, other: &PhysicsMaterial) -> PhysicsMaterial {
        PhysicsMaterial {
            friction: (self.friction * other.friction).sqrt(),
            restitution: self.restitution.max(other.restitution),
            density: (self.density * other.density).sqrt(),
        }
    }
}

/// Layer bit: static world geometry (floors, walls).
pub const LAYER_WORLD: u32 = 1 << 0;
/// Layer bit: the player character.
pub const LAYER_PLAYER: u32 = 1 << 1;
/// Layer bit: enemies.
pub const LAYER_ENEMY: u32 = 1 << 2;
/// Layer bit: pickups/collectibles.
pub const LAYER_PICKUP: u32 = 1 << 3;
/// Layer bit: pure sensing volumes.
pub const LAYER_SENSOR: u32 = 1 << 4;
/// Layer bit: attack volumes (see [`ColliderRole::Hitbox`]).
pub const LAYER_HITBOX: u32 = 1 << 5;
/// Layer bit: vulnerable volumes (see [`ColliderRole::Hurtbox`]).
pub const LAYER_HURTBOX: u32 = 1 << 6;
/// Mask matching every layer.
pub const LAYER_ALL: u32 = u32::MAX;

/// Collision filter: which layers this collider belongs to
/// (`membership`) and which layers it collides with (`mask`).
/// Two colliders interact iff each one's membership intersects the
/// other's mask (the symmetric rule every major 2D engine uses).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollisionFilter {
    /// Layer bits this collider belongs to (must be non-zero).
    pub membership: u32,
    /// Layer bits this collider collides with (may be 0 = nothing).
    pub mask: u32,
}

impl Default for CollisionFilter {
    fn default() -> Self {
        Self {
            membership: LAYER_WORLD,
            mask: LAYER_ALL,
        }
    }
}

impl CollisionFilter {
    /// Validated constructor (`membership != 0` required: a collider
    /// in no layer can never interact and is an authoring error).
    pub fn new(membership: u32, mask: u32) -> Result<Self, PhysicsError> {
        let f = Self { membership, mask };
        f.validate()?;
        Ok(f)
    }

    /// Filter colliding with every layer.
    pub fn permissive(membership: u32) -> Result<Self, PhysicsError> {
        Self::new(membership, LAYER_ALL)
    }

    /// Validation.
    pub fn validate(&self) -> Result<(), PhysicsError> {
        if self.membership == 0 {
            return Err(PhysicsError::InvalidFilter(
                "membership must name at least one layer".to_string(),
            ));
        }
        Ok(())
    }

    /// Symmetric interaction rule: both sides must admit the other.
    pub fn collides_with(&self, other: &CollisionFilter) -> bool {
        (self.membership & other.mask) != 0 && (other.membership & self.mask) != 0
    }
}

/// Role of a collider in interaction semantics. Roles are a typed
/// tag on the one [`AuthoredCollider`] type — hitbox/hurtbox are not
/// parallel classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColliderRole {
    /// Solid body volume: blocks other solids (subject to filters).
    #[default]
    Solid,
    /// Sensing volume: reports overlaps, never blocks or resolves.
    Sensor,
    /// Attack volume: registers a hit on overlapping hurtboxes,
    /// never blocks.
    Hitbox,
    /// Vulnerable volume: registers hits from overlapping hitboxes,
    /// never blocks.
    Hurtbox,
}

impl ColliderRole {
    /// Only `Solid` participates in blocking resolution (in a
    /// dynamics backend); every other role is detect-only.
    pub fn is_blocking(&self) -> bool {
        matches!(self, ColliderRole::Solid)
    }
}

/// What a pair of overlapping, filter-admitted colliders means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactKind {
    /// Two solids overlap: a dynamics backend would resolve this.
    Blocking,
    /// A sensor (or a solid vs a detect-only volume) overlaps:
    /// reported, never resolved.
    Sensing,
    /// Hitbox overlaps hurtbox: a hit is registered.
    Hit,
}

/// Role interaction matrix (unordered pairs):
/// sensor with anything → `Sensing`; solid+solid → `Blocking`;
/// hitbox+hurtbox → `Hit`; solid+hitbox/hurtbox → `Sensing`;
/// hitbox+hitbox and hurtbox+hurtbox → no interaction.
pub fn contact_kind(a: ColliderRole, b: ColliderRole) -> Option<ContactKind> {
    use ColliderRole::*;
    if a == Sensor || b == Sensor {
        return Some(ContactKind::Sensing);
    }
    match (a, b) {
        (Solid, Solid) => Some(ContactKind::Blocking),
        (Hitbox, Hurtbox) | (Hurtbox, Hitbox) => Some(ContactKind::Hit),
        (Solid, Hitbox) | (Hitbox, Solid) | (Solid, Hurtbox) | (Hurtbox, Solid) => {
            Some(ContactKind::Sensing)
        }
        _ => None,
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Shapes and baking
// ─────────────────────────────────────────────────────────────────────────

/// Authored shape source of an [`AuthoredCollider`]: the editable
/// "intent". The baked polygons are a snapshot derived from it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColliderSource {
    /// A C03 silhouette (multi-contour, holes allowed: baking
    /// decomposes holed silhouettes into convex pieces).
    Silhouette(Silhouette),
    /// One explicit simple polygon (CCW enforced at bake).
    Polygon(ColliderPolygon),
    /// Capsule around segment `a–b` with the given radius, baked to
    /// a polygon with `segments_per_cap` chords per semicircular cap.
    /// `a == b` degenerates to a circle (declared, allowed).
    Capsule {
        /// Segment start (path units, y-up).
        a: Vec2,
        /// Segment end (path units, y-up).
        b: Vec2,
        /// Capsule radius (> 0, finite).
        radius: f32,
        /// Chords per semicircular cap (≥ 3).
        segments_per_cap: u32,
    },
    /// Circle baked to a regular polygon with `segments` vertices.
    Circle {
        /// Center (path units, y-up).
        center: Vec2,
        /// Circle radius (> 0, finite).
        radius: f32,
        /// Polygon vertices (≥ 3).
        segments: u32,
    },
}

/// How a source is baked to polygons. Deterministic: same source +
/// same options ⇒ same polygons ⇒ same bake hash.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BakeOptions {
    /// Douglas–Peucker tolerance applied to silhouette/polygon
    /// sources before decomposition (`None` = no simplification).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub simplify_tolerance: Option<f32>,
    /// Decompose concave/holed sources into convex pieces.
    /// (Holed silhouettes decompose regardless — a single polygon
    /// cannot represent a hole, and silently dropping it is refused.)
    #[serde(default)]
    pub decompose_convex: bool,
}

impl Default for BakeOptions {
    fn default() -> Self {
        Self {
            simplify_tolerance: None,
            decompose_convex: false,
        }
    }
}

/// Capsule outline as one CCW polygon: straight sides along `a–b`
/// plus semicircular caps of `segments_per_cap` chords each. The
/// polygon is inscribed in the true capsule, so its area
/// underestimates `2·r·L + π·r²` by a declared, segments-dependent
/// margin (chord error only; the straight part is exact).
pub fn capsule_polygon(
    a: Vec2,
    b: Vec2,
    radius: f32,
    segments_per_cap: u32,
) -> Result<ColliderPolygon, PhysicsError> {
    if !radius.is_finite() || radius <= 0.0 {
        return Err(PhysicsError::InvalidRadius(format!(
            "capsule radius must be finite and > 0, got {radius}"
        )));
    }
    if segments_per_cap < 3 {
        return Err(PhysicsError::InvalidShape(format!(
            "capsule needs at least 3 segments per cap, got {segments_per_cap}"
        )));
    }
    if !vfinite(a) || !vfinite(b) {
        return Err(PhysicsError::Geometry(GeometryError::NonFinite));
    }
    let axis = vsub(b, a);
    let len = vlen(axis);
    let u = if len > 1e-9 {
        vmul(axis, 1.0 / len)
    } else {
        Vec2::new(1.0, 0.0)
    };
    let n = Vec2::new(-u.y, u.x);
    let seg = segments_per_cap as usize;
    let mut pts: Vec<Vec2> = Vec::with_capacity(2 * seg + 2);
    pts.push(vadd(a, vmul(n, radius)));
    pts.push(vadd(b, vmul(n, radius)));
    for i in 1..seg {
        let t = std::f32::consts::PI * (i as f32 / seg as f32);
        let dir = vadd(vmul(n, t.cos()), vmul(u, t.sin()));
        pts.push(vadd(b, vmul(dir, radius)));
    }
    pts.push(vadd(b, vmul(n, -radius)));
    pts.push(vadd(a, vmul(n, -radius)));
    for i in 1..seg {
        let t = std::f32::consts::PI * (i as f32 / seg as f32);
        let dir = vadd(vmul(n, -t.cos()), vmul(u, -t.sin()));
        pts.push(vadd(a, vmul(dir, radius)));
    }
    // Remove consecutive duplicates (the a == b circle case).
    let mut cleaned: Vec<Vec2> = Vec::with_capacity(pts.len());
    for p in pts {
        if cleaned.last() != Some(&p) {
            cleaned.push(p);
        }
    }
    if cleaned.len() > 1 && cleaned.first() == cleaned.last() {
        cleaned.pop();
    }
    if cleaned.len() < 3 {
        return Err(PhysicsError::Geometry(GeometryError::Degenerate(
            "capsule polygon collapsed below 3 points".to_string(),
        )));
    }
    let points = normalize_winding(&cleaned, Winding::Ccw);
    Ok(ColliderPolygon { points })
}

/// Circle outline as one CCW regular polygon.
pub fn circle_polygon(
    center: Vec2,
    radius: f32,
    segments: u32,
) -> Result<ColliderPolygon, PhysicsError> {
    if !radius.is_finite() || radius <= 0.0 {
        return Err(PhysicsError::InvalidRadius(format!(
            "circle radius must be finite and > 0, got {radius}"
        )));
    }
    if segments < 3 {
        return Err(PhysicsError::InvalidShape(format!(
            "circle needs at least 3 segments, got {segments}"
        )));
    }
    if !vfinite(center) {
        return Err(PhysicsError::Geometry(GeometryError::NonFinite));
    }
    let mut pts = Vec::with_capacity(segments as usize);
    for i in 0..segments {
        let a = std::f32::consts::TAU * (i as f32 / segments as f32);
        pts.push(Vec2::new(
            center.x + radius * a.cos(),
            center.y + radius * a.sin(),
        ));
    }
    Ok(ColliderPolygon { points: pts })
}

/// True when the silhouette topology has holes (odd containment
/// depth). Computed from cleaned areas: with holes, the sum of
/// absolute contour areas exceeds the filled area.
fn silhouette_has_holes(sil: &Silhouette) -> bool {
    let cleaned = sil.cleaned_contours();
    let total: f32 = cleaned.iter().map(|c| signed_area(c).abs()).sum();
    total - sil.area() > total * 1e-9 + 1e-12
}

/// Bake a source to simple CCW polygons under `options`.
/// Silhouette simplification errors propagate (a bake that would
/// self-intersect fails instead of emitting an invalid collider).
pub fn bake_source(
    source: &ColliderSource,
    options: &BakeOptions,
) -> Result<Vec<ColliderPolygon>, PhysicsError> {
    match source {
        ColliderSource::Capsule {
            a,
            b,
            radius,
            segments_per_cap,
        } => Ok(vec![capsule_polygon(*a, *b, *radius, *segments_per_cap)?]),
        ColliderSource::Circle {
            center,
            radius,
            segments,
        } => Ok(vec![circle_polygon(*center, *radius, *segments)?]),
        ColliderSource::Polygon(poly) => {
            let sil = Silhouette::single(poly.points.clone(), FillRule::NonZero);
            sil.validate()?;
            let work = match options.simplify_tolerance {
                Some(tol) => simplify_silhouette(&sil, tol)?,
                None => sil.normalized(),
            };
            if options.decompose_convex {
                convex_decompose(&work)
            } else {
                work.to_collider_polygons().map_err(PhysicsError::from)
            }
        }
        ColliderSource::Silhouette(sil) => {
            sil.validate()?;
            let work = match options.simplify_tolerance {
                Some(tol) => simplify_silhouette(sil, tol)?,
                None => sil.normalized(),
            };
            if options.decompose_convex || silhouette_has_holes(&work) {
                convex_decompose(&work)
            } else {
                work.to_collider_polygons().map_err(PhysicsError::from)
            }
        }
    }
}

/// Canonical bake hash over role + material + filter + baked polygon
/// coordinates (f32 bit patterns, in order). Same authored inputs ⇒
/// same hash; any baked change ⇒ different hash (sha256 collision
/// resistance aside, this is a drift detector, not a security MAC).
fn compute_bake_hash(
    role: ColliderRole,
    material: &PhysicsMaterial,
    filter: &CollisionFilter,
    polygons: &[ColliderPolygon],
) -> String {
    let mut hasher = Sha256::new();
    let role_byte: u8 = match role {
        ColliderRole::Solid => 0,
        ColliderRole::Sensor => 1,
        ColliderRole::Hitbox => 2,
        ColliderRole::Hurtbox => 3,
    };
    hasher.update([role_byte]);
    for v in [material.friction, material.restitution, material.density] {
        hasher.update(v.to_bits().to_le_bytes());
    }
    hasher.update(filter.membership.to_le_bytes());
    hasher.update(filter.mask.to_le_bytes());
    hasher.update((polygons.len() as u64).to_le_bytes());
    for poly in polygons {
        hasher.update((poly.points.len() as u64).to_le_bytes());
        for p in &poly.points {
            hasher.update(p.x.to_bits().to_le_bytes());
            hasher.update(p.y.to_bits().to_le_bytes());
        }
    }
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// An authored collider: editable source + stable identity + the
/// baked polygon snapshot derived from it.
///
/// Independence contract: `baked_polygons`/`bake_hash` change only
/// via [`AuthoredCollider::bake`] / [`AuthoredCollider::rebake`].
/// Mutating `source` (or material/filter/role) directly leaves the
/// baked snapshot untouched until the next rebake — by design, so an
/// in-progress silhouette edit never silently changes live physics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuthoredCollider {
    /// This collider's own stable identity (independent of the owner
    /// entity; caller-minted, repo pattern).
    pub id: StableId,
    /// Optional owner entity this collider is attached to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_entity: Option<StableId>,
    /// Interaction role (solid/sensor/hitbox/hurtbox).
    #[serde(default)]
    pub role: ColliderRole,
    /// Authored physical material.
    #[serde(default)]
    pub material: PhysicsMaterial,
    /// Layer membership/mask filter.
    #[serde(default)]
    pub filter: CollisionFilter,
    /// Editable authored shape source.
    pub source: ColliderSource,
    /// Bake parameters applied at the last bake/rebake.
    #[serde(default)]
    pub bake_options: BakeOptions,
    /// Baked simple CCW polygons (snapshot; see independence contract).
    pub baked_polygons: Vec<ColliderPolygon>,
    /// Hash of (role, material, filter, baked polygons) at last bake.
    pub bake_hash: String,
}

impl AuthoredCollider {
    /// Bake a new authored collider from its source. Validates
    /// material/filter and bakes the source under `bake_options`.
    pub fn bake(
        id: StableId,
        owner_entity: Option<StableId>,
        role: ColliderRole,
        material: PhysicsMaterial,
        filter: CollisionFilter,
        source: ColliderSource,
        bake_options: BakeOptions,
    ) -> Result<Self, PhysicsError> {
        material.validate()?;
        filter.validate()?;
        let baked_polygons = bake_source(&source, &bake_options)?;
        let bake_hash = compute_bake_hash(role, &material, &filter, &baked_polygons);
        Ok(Self {
            id,
            owner_entity,
            role,
            material,
            filter,
            source,
            bake_options,
            baked_polygons,
            bake_hash,
        })
    }

    /// Re-bake from the current (possibly edited) source and authoring
    /// fields. This is the only operation that refreshes the baked
    /// snapshot after edits.
    pub fn rebake(&mut self) -> Result<(), PhysicsError> {
        self.material.validate()?;
        self.filter.validate()?;
        let baked_polygons = bake_source(&self.source, &self.bake_options)?;
        self.bake_hash =
            compute_bake_hash(self.role, &self.material, &self.filter, &baked_polygons);
        self.baked_polygons = baked_polygons;
        Ok(())
    }

    /// True when the current source/authoring fields no longer match
    /// the baked snapshot (edited without rebake, or now unbaked —
    /// a source that fails to bake counts as stale).
    pub fn is_stale(&self) -> bool {
        match bake_source(&self.source, &self.bake_options) {
            Ok(polygons) => {
                compute_bake_hash(self.role, &self.material, &self.filter, &polygons)
                    != self.bake_hash
            }
            Err(_) => true,
        }
    }

    /// Full integrity validation: material/filter ranges, baked
    /// polygons are valid simple CCW polygons with positive area,
    /// and `bake_hash` matches the stored snapshot. (Staleness w.r.t.
    /// `source` is reported separately by [`Self::is_stale`] — a
    /// collider edited-but-not-rebaked is stale, not invalid.)
    pub fn validate(&self) -> Result<(), PhysicsError> {
        self.material.validate()?;
        self.filter.validate()?;
        if self.baked_polygons.is_empty() {
            return Err(PhysicsError::InvalidState(format!(
                "collider {} has no baked polygons",
                self.id
            )));
        }
        for poly in &self.baked_polygons {
            let sil = Silhouette::single(poly.points.clone(), FillRule::NonZero);
            sil.validate()?;
            if winding_of(&poly.points) != Winding::Ccw {
                return Err(PhysicsError::InvalidState(format!(
                    "collider {} baked polygon is not CCW",
                    self.id
                )));
            }
        }
        let expected = compute_bake_hash(
            self.role,
            &self.material,
            &self.filter,
            &self.baked_polygons,
        );
        if expected != self.bake_hash {
            return Err(PhysicsError::InvalidState(format!(
                "collider {} bake hash mismatch (stored {}, computed {})",
                self.id, self.bake_hash, expected
            )));
        }
        Ok(())
    }

    /// Total baked area (sum over polygons/pieces).
    pub fn area(&self) -> f32 {
        self.baked_polygons.iter().map(|p| p.area()).sum()
    }

    /// Axis-aligned bounds over all baked polygons, or `None` when empty.
    pub fn bounds(&self) -> Option<crate::geometry::Bounds> {
        let mut min: Option<Vec2> = None;
        let mut max: Option<Vec2> = None;
        for poly in &self.baked_polygons {
            if let Some(b) = poly.bounds() {
                min = Some(match min {
                    None => b.min,
                    Some(m) => Vec2::new(m.x.min(b.min.x), m.y.min(b.min.y)),
                });
                max = Some(match max {
                    None => b.max,
                    Some(m) => Vec2::new(m.x.max(b.max.x), m.y.max(b.max.y)),
                });
            }
        }
        match (min, max) {
            (Some(min), Some(max)) => Some(crate::geometry::Bounds { min, max }),
            _ => None,
        }
    }

    /// Editable source contours: silhouette contours verbatim for a
    /// [`ColliderSource::Silhouette`], the single ring for
    /// [`ColliderSource::Polygon`], and empty for parametric
    /// capsule/circle sources (TASK-772). Vertex indices in
    /// [`Self::move_source_vertex`] address these contours as
    /// stored — no normalization reorders them.
    pub fn source_contours(&self) -> Vec<Vec<Vec2>> {
        match &self.source {
            ColliderSource::Silhouette(sil) => sil.contours.clone(),
            ColliderSource::Polygon(poly) => vec![poly.points.clone()],
            ColliderSource::Capsule { .. } | ColliderSource::Circle { .. } => Vec::new(),
        }
    }

    /// Move one source vertex (`contour`, `vertex`) to `point`
    /// (model y-up space, the source's own units). Like every
    /// source edit this does **not** rebake: the baked snapshot
    /// stays the last valid result and [`Self::is_stale`] reports
    /// the drift until [`Self::rebake`] runs (or the atomic
    /// [`PhysicsStudioState::move_collider_vertex`] combines both).
    ///
    /// Refusals are typed [`PhysicsError::InvalidVertex`] naming
    /// the collider/contour/vertex: non-finite point, contour or
    /// vertex out of range, or a parametric source with no
    /// editable vertices. A refused edit mutates nothing.
    pub fn move_source_vertex(
        &mut self,
        contour: usize,
        vertex: usize,
        point: Vec2,
    ) -> Result<(), PhysicsError> {
        let invalid = |reason: String| PhysicsError::InvalidVertex {
            collider: self.id.clone(),
            contour,
            vertex,
            reason,
        };
        if !vfinite(point) {
            return Err(invalid(format!(
                "point ({}, {}) is not finite",
                point.x, point.y
            )));
        }
        match &mut self.source {
            ColliderSource::Silhouette(sil) => {
                let contour_count = sil.contours.len();
                let ring = sil.contours.get_mut(contour).ok_or_else(|| {
                    invalid(format!(
                        "contour {contour} out of range ({contour_count} contours)"
                    ))
                })?;
                let ring_len = ring.len();
                let slot = ring.get_mut(vertex).ok_or_else(|| {
                    invalid(format!(
                        "vertex {vertex} out of range (contour {contour} has {ring_len} vertices)"
                    ))
                })?;
                *slot = point;
                Ok(())
            }
            ColliderSource::Polygon(poly) => {
                if contour != 0 {
                    return Err(invalid(format!(
                        "polygon source has one contour (0), got {contour}"
                    )));
                }
                let point_count = poly.points.len();
                let slot = poly.points.get_mut(vertex).ok_or_else(|| {
                    invalid(format!(
                        "vertex {vertex} out of range (polygon has {point_count} vertices)"
                    ))
                })?;
                *slot = point;
                Ok(())
            }
            ColliderSource::Capsule { .. } | ColliderSource::Circle { .. } => Err(invalid(
                "parametric capsule/circle sources have no editable vertices".to_string(),
            )),
        }
    }

    /// Read-only authoring overlay for the Colisiones studio
    /// (TASK-772): the three layers the author compares over the
    /// sprite — source `contour` verbatim (vertex indices match
    /// [`Self::move_source_vertex`]), `simplified` at
    /// `simplify_tolerance` (`None` repeats the contour; parametric
    /// sources repeat their baked ring), and the convex `pieces`
    /// of the current baked snapshot. Never mutates; a
    /// simplification that would self-intersect is the typed
    /// bake error, not a returned invalid layer.
    pub fn overlay(
        &self,
        simplify_tolerance: Option<f32>,
    ) -> Result<ColliderOverlay, PhysicsError> {
        let contour = match &self.source {
            ColliderSource::Silhouette(sil) => sil.contours.clone(),
            ColliderSource::Polygon(poly) => vec![poly.points.clone()],
            ColliderSource::Capsule { .. } | ColliderSource::Circle { .. } => self
                .baked_polygons
                .iter()
                .map(|p| p.points.clone())
                .collect(),
        };
        let simplified = match (&self.source, simplify_tolerance) {
            (ColliderSource::Silhouette(sil), Some(tol)) => {
                simplify_silhouette(sil, tol)?.contours
            }
            (ColliderSource::Polygon(poly), Some(tol)) => {
                let sil = Silhouette::single(poly.points.clone(), FillRule::NonZero);
                simplify_silhouette(&sil, tol)?.contours
            }
            _ => contour.clone(),
        };
        Ok(ColliderOverlay {
            contour,
            simplified,
            pieces: self.baked_polygons.clone(),
        })
    }
}

/// The three authoring layers of one collider (TASK-772): source
/// contour, its simplification, and the baked convex pieces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColliderOverlay {
    /// Source contours, verbatim (editable vertex indices).
    pub contour: Vec<Vec<Vec2>>,
    /// Source contours simplified at the requested tolerance.
    pub simplified: Vec<Vec<Vec2>>,
    /// Baked polygons (convex pieces when decomposition is on).
    pub pieces: Vec<ColliderPolygon>,
}

// ─────────────────────────────────────────────────────────────────────────
// Contact detection (sensor level, exact polygon overlap)
// ─────────────────────────────────────────────────────────────────────────

fn orient_sign(a: Vec2, b: Vec2, c: Vec2) -> i32 {
    let v = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

fn on_segment_inclusive(a: Vec2, b: Vec2, p: Vec2) -> bool {
    p.x >= a.x.min(b.x) && p.x <= a.x.max(b.x) && p.y >= a.y.min(b.y) && p.y <= a.y.max(b.y)
}

/// Inclusive segment intersection: proper crossings, endpoint touches
/// and collinear overlaps all count (the same tie-break the
/// positional sensors apply to touching AABBs).
fn segments_intersect_inclusive(p1: Vec2, p2: Vec2, p3: Vec2, p4: Vec2) -> bool {
    let o1 = orient_sign(p1, p2, p3);
    let o2 = orient_sign(p1, p2, p4);
    let o3 = orient_sign(p3, p4, p1);
    let o4 = orient_sign(p3, p4, p2);
    if o1 != o2 && o3 != o4 && o1 != 0 && o2 != 0 && o3 != 0 && o4 != 0 {
        return true;
    }
    (o1 == 0 && on_segment_inclusive(p1, p2, p3))
        || (o2 == 0 && on_segment_inclusive(p1, p2, p4))
        || (o3 == 0 && on_segment_inclusive(p3, p4, p1))
        || (o4 == 0 && on_segment_inclusive(p3, p4, p2))
}

/// True when two simple polygons overlap or touch: any edge pair
/// intersects (inclusively), or a vertex of either lies inside/on
/// the other (the containment case with no edge crossing).
pub fn polygons_overlap(a: &ColliderPolygon, b: &ColliderPolygon) -> bool {
    if a.points.len() < 3 || b.points.len() < 3 {
        return false;
    }
    for i in 0..a.points.len() {
        let a1 = a.points[i];
        let a2 = a.points[(i + 1) % a.points.len()];
        for j in 0..b.points.len() {
            let b1 = b.points[j];
            let b2 = b.points[(j + 1) % b.points.len()];
            if segments_intersect_inclusive(a1, a2, b1, b2) {
                return true;
            }
        }
    }
    a.points.iter().any(|p| b.contains_point(*p)) || b.points.iter().any(|p| a.contains_point(*p))
}

/// One detected interaction between two authored colliders.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Contact {
    /// Interaction semantics from the role matrix.
    pub kind: ContactKind,
    /// First collider id (in argument/slice order).
    pub a: StableId,
    /// Second collider id.
    pub b: StableId,
    /// Combined material for the pair ([`PhysicsMaterial::combined_with`]).
    pub material: PhysicsMaterial,
    /// Index of the overlapping baked polygon in `a`.
    pub polygon_a: usize,
    /// Index of the overlapping baked polygon in `b`.
    pub polygon_b: usize,
}

impl Contact {
    /// True when a dynamics backend would have to resolve this pair
    /// (only `Blocking`); sensors/hits are report-only.
    pub fn is_blocking(&self) -> bool {
        self.kind == ContactKind::Blocking
    }
}

/// Detect the interaction between two authored colliders: `None`
/// when they share an id, their filters deny the pair, their roles
/// do not interact, or no baked polygon pair overlaps. Sensor and
/// hitbox/hurtbox pairs report `Sensing`/`Hit` contacts without any
/// blocking implication — detection never mutates either collider.
pub fn contact_between(a: &AuthoredCollider, b: &AuthoredCollider) -> Option<Contact> {
    if a.id == b.id {
        return None;
    }
    if !a.filter.collides_with(&b.filter) {
        return None;
    }
    let kind = contact_kind(a.role, b.role)?;
    for (i, pa) in a.baked_polygons.iter().enumerate() {
        for (j, pb) in b.baked_polygons.iter().enumerate() {
            if polygons_overlap(pa, pb) {
                return Some(Contact {
                    kind,
                    a: a.id.clone(),
                    b: b.id.clone(),
                    material: a.material.combined_with(&b.material),
                    polygon_a: i,
                    polygon_b: j,
                });
            }
        }
    }
    None
}

/// All pairwise contacts of a collider set, in slice order
/// (`i < j`): the sensor-level equivalent of a physics world's
/// contact list for one step.
pub fn find_contacts(colliders: &[AuthoredCollider]) -> Vec<Contact> {
    let mut out = Vec::new();
    for i in 0..colliders.len() {
        for j in (i + 1)..colliders.len() {
            if let Some(c) = contact_between(&colliders[i], &colliders[j]) {
                out.push(c);
            }
        }
    }
    out
}

// ─────────────────────────────────────────────────────────────────────────
// Baked-contour contact tape (TASK-773)
//
// A visible baked contour proves nothing about gameplay contacts
// until a ticked probe observes them. The tape below replays one
// deterministic probe position per tick against one baked world
// collider and records, in the same per-tick report, the exact
// contact (ids, kind, piece indices, filters), the bounds verdict a
// box-only destination would produce, and whether the probe centre
// lies inside the *visible* source contour at that tick. A concave
// notch therefore reads differently from a solid piece inside one
// report: notch centre inside the bounds but outside the visible
// contour, no contact; piece centre inside both, contact on the
// overlapping baked piece. [`assess_contact_destination`] turns the
// tape into the compatibility claim AC3 gates: a destination that
// consumes only bounds is blocked with the first divergent tick
// named, never silently compatible.
// ─────────────────────────────────────────────────────────────────────────

/// Square probe swept over a baked collider, one centre per tick.
/// Identity, role, material and filter are its own (caller-minted,
/// repo pattern); the shape is the axis-aligned square of
/// `half_extents` around `centre`, baked fresh at every tick so each
/// report's contact carries the same `bake_hash` discipline as any
/// authored collider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BakedContactProbe {
    /// Probe collider id (caller-minted).
    pub id: StableId,
    /// Optional owner entity the probe stands for (e.g. the Player).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_entity: Option<StableId>,
    /// Interaction role of the probe.
    #[serde(default)]
    pub role: ColliderRole,
    /// Authored physical material of the probe.
    #[serde(default)]
    pub material: PhysicsMaterial,
    /// Layer membership/mask filter of the probe.
    #[serde(default)]
    pub filter: CollisionFilter,
    /// Half-extents of the square probe; both must be finite and > 0.
    pub half_extents: Vec2,
}

impl BakedContactProbe {
    /// Validated constructor: material/filter in range and positive
    /// finite half-extents, else the typed physics error.
    pub fn new(
        id: StableId,
        owner_entity: Option<StableId>,
        role: ColliderRole,
        material: PhysicsMaterial,
        filter: CollisionFilter,
        half_extents: Vec2,
    ) -> Result<Self, PhysicsError> {
        material.validate()?;
        filter.validate()?;
        if !vfinite(half_extents) || half_extents.x <= 0.0 || half_extents.y <= 0.0 {
            return Err(PhysicsError::InvalidShape(format!(
                "probe {} half-extents must be finite and positive, got {half_extents:?}",
                id
            )));
        }
        Ok(Self {
            id,
            owner_entity,
            role,
            material,
            filter,
            half_extents,
        })
    }

    /// The probe baked as an authored collider centred at `centre`
    /// (CCW square source, no decomposition — a square is convex).
    pub fn at(&self, centre: Vec2) -> Result<AuthoredCollider, PhysicsError> {
        if !vfinite(centre) {
            return Err(PhysicsError::InvalidShape(format!(
                "probe {} centre must be finite, got {centre:?}",
                self.id
            )));
        }
        let (hx, hy) = (self.half_extents.x, self.half_extents.y);
        AuthoredCollider::bake(
            self.id.clone(),
            self.owner_entity.clone(),
            self.role,
            self.material,
            self.filter,
            ColliderSource::Polygon(ColliderPolygon {
                points: vec![
                    Vec2::new(centre.x - hx, centre.y - hy),
                    Vec2::new(centre.x + hx, centre.y - hy),
                    Vec2::new(centre.x + hx, centre.y + hy),
                    Vec2::new(centre.x - hx, centre.y + hy),
                ],
            }),
            BakeOptions::default(),
        )
    }

    /// Axis-aligned bounds of the probe at `centre`.
    pub fn bounds_at(&self, centre: Vec2) -> Bounds {
        Bounds {
            min: Vec2::new(
                centre.x - self.half_extents.x,
                centre.y - self.half_extents.y,
            ),
            max: Vec2::new(
                centre.x + self.half_extents.x,
                centre.y + self.half_extents.y,
            ),
        }
    }
}

/// One tick of [`run_baked_contact_tape`]: the observed contact and
/// the visible-contour contrast for the same tick, side by side.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TapeTickReport {
    /// 0-based tape index (the tick the probe centre was applied).
    pub tick: u64,
    /// Probe centre applied at this tick.
    pub probe_center: Vec2,
    /// Probe centre inside the world's visible source contour
    /// (even-odd over the source contours; on-edge counts inside).
    /// Parametric sources fall back to the baked pieces.
    pub probe_inside_visible_contour: bool,
    /// Probe centre inside the world's baked bounds (inclusive).
    pub probe_inside_bounds: bool,
    /// Whether the pair's filters admit each other at this tick.
    pub filters_collide: bool,
    /// The verdict a bounds-only destination would report at this
    /// tick: inclusive bounds overlap (touching counts, the
    /// positional-sensor tie-break).
    pub bounds_contact: bool,
    /// Exact baked-geometry contact, when filters/roles admit the
    /// pair and a baked piece pair overlaps at this tick.
    pub contact: Option<Contact>,
}

/// Centre inside the visible (source) contour: even-odd over the
/// editable source contours via the C03 silhouette test; parametric
/// sources (no editable contours) fall back to their baked pieces.
fn centre_inside_visible_contour(world: &AuthoredCollider, centre: Vec2) -> bool {
    let contours = world.source_contours();
    if contours.is_empty() {
        return world
            .baked_polygons
            .iter()
            .any(|piece| piece.contains_point(centre));
    }
    Silhouette {
        contours,
        fill_rule: FillRule::NonZero,
    }
    .contains_point(centre)
}

/// Inclusive bounds overlap: touching bounds count as contact (the
/// `aabb_overlap` tie-break of the positional sensors).
fn bounds_overlap(a: &Bounds, b: &Bounds) -> bool {
    a.min.x <= b.max.x && b.min.x <= a.max.x && a.min.y <= b.max.y && b.min.y <= a.max.y
}

/// Replay `centres` (one probe centre per tick, in order) against
/// `world` and report the per-tick contrast. The world snapshot is
/// validated first — a tampered `bake_hash` or invalid baked piece
/// fails typed before any tick runs, so a tape can never certify
/// geometry that does not match its hash.
pub fn run_baked_contact_tape(
    world: &AuthoredCollider,
    probe: &BakedContactProbe,
    centres: &[Vec2],
) -> Result<Vec<TapeTickReport>, PhysicsError> {
    world.validate()?;
    BakedContactProbe::new(
        probe.id.clone(),
        probe.owner_entity.clone(),
        probe.role,
        probe.material,
        probe.filter,
        probe.half_extents,
    )?;
    let world_bounds = world.bounds().ok_or_else(|| {
        PhysicsError::InvalidState(format!("collider {} has no baked bounds", world.id))
    })?;
    let mut reports = Vec::with_capacity(centres.len());
    for (index, centre) in centres.iter().enumerate() {
        let probe_at = probe.at(*centre)?;
        reports.push(TapeTickReport {
            tick: index as u64,
            probe_center: *centre,
            probe_inside_visible_contour: centre_inside_visible_contour(world, *centre),
            probe_inside_bounds: centre.x >= world_bounds.min.x
                && centre.x <= world_bounds.max.x
                && centre.y >= world_bounds.min.y
                && centre.y <= world_bounds.max.y,
            filters_collide: world.filter.collides_with(&probe.filter),
            bounds_contact: bounds_overlap(&world_bounds, &probe.bounds_at(*centre)),
            contact: contact_between(world, &probe_at),
        });
    }
    Ok(reports)
}

/// Where baked geometry is consumed (TASK-773 AC3): the two
/// destination classes a contact tape can certify or block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactDestination {
    /// Consumes the baked polygons themselves (exact piece overlap,
    /// [`contact_between`]): the visible contour decides contacts.
    BakedPolygons,
    /// Consumes only each collider's axis-aligned bounds (the
    /// positional-sensor / pickup-hitbox class): the contour is
    /// replaced by its box, so notch false positives are inherent
    /// and compatibility with the visible contour cannot be claimed.
    BoundsOnly,
}

impl ContactDestination {
    /// True only for [`Self::BakedPolygons`]: the destination
    /// actually reads the baked geometry.
    pub fn consumes_baked_geometry(self) -> bool {
        matches!(self, ContactDestination::BakedPolygons)
    }
}

/// Compatibility verdict of one destination over one tape (AC3).
/// `Blocked` always carries the reason — and the first divergent
/// tick when the tape exhibits one — so a blocked claim is
/// explainable from the verdict alone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum CompatibilityVerdict {
    /// The destination consumes the baked geometry and the tape
    /// demonstrates contour discrimination (a contact on a piece and
    /// a no-contact inside the bounds).
    Compatible {
        /// Destination that was assessed.
        destination: ContactDestination,
        /// Ticks with an exact contact.
        contact_ticks: Vec<u64>,
        /// Ticks inside the bounds with no exact contact (notch
        /// discrimination: the contour, not its box, decided).
        discriminating_ticks: Vec<u64>,
    },
    /// Compatibility must not be claimed: geometry not consumed, or
    /// the tape does not demonstrate it, or a report names foreign
    /// collider ids.
    Blocked {
        /// Destination that was assessed.
        destination: ContactDestination,
        /// First divergent/foreign tick, when one exists.
        tick: Option<u64>,
        /// Why compatibility is blocked, verbatim for surfaces.
        reason: String,
    },
}

/// Assess one destination against one tape (AC3).
///
/// * [`ContactDestination::BoundsOnly`] is **always blocked**: it
///   does not consume the baked geometry, so contour compatibility
///   is not demonstrated — with the tape's first tick where the
///   bounds verdict and the exact verdict disagree named in the
///   reason when the tape exhibits one (the notch false positive).
/// * [`ContactDestination::BakedPolygons`] is compatible only when
///   the tape demonstrates discrimination without any box
///   substitution: at least one contact tick and at least one
///   inside-bounds no-contact tick, with every contact naming
///   exactly `world`/`probe`. Anything less is blocked with the
///   missing evidence named.
pub fn assess_contact_destination(
    destination: ContactDestination,
    world: &AuthoredCollider,
    probe: &BakedContactProbe,
    reports: &[TapeTickReport],
) -> CompatibilityVerdict {
    if destination == ContactDestination::BoundsOnly {
        let divergence = reports
            .iter()
            .find(|r| r.bounds_contact != r.contact.is_some());
        let reason = match divergence {
            Some(r) => format!(
                "destination BoundsOnly consumes only the bounds of collider {world_id} and \
                 probe {probe_id}; at tick {tick} the bounds verdict ({bounds}) contradicts \
                 the baked-geometry verdict ({exact}) with filters_collide={filters}: the \
                 visible contour is replaced by its box, so compatibility is blocked",
                world_id = world.id,
                probe_id = probe.id,
                tick = r.tick,
                bounds = if r.bounds_contact {
                    "contact"
                } else {
                    "no contact"
                },
                exact = if r.contact.is_some() {
                    "contact"
                } else {
                    "no contact"
                },
                filters = r.filters_collide,
            ),
            None => format!(
                "destination BoundsOnly consumes only the bounds of collider {world_id} and \
                 probe {probe_id}; the baked contour pieces are never read, so compatibility \
                 with the visible contour is not demonstrated on this tape and is blocked",
                world_id = world.id,
                probe_id = probe.id,
            ),
        };
        return CompatibilityVerdict::Blocked {
            destination,
            tick: divergence.map(|r| r.tick),
            reason,
        };
    }
    if reports.is_empty() {
        return CompatibilityVerdict::Blocked {
            destination,
            tick: None,
            reason: format!(
                "tape executed no ticks against collider {} / probe {}; \
                 baked-geometry compatibility is not demonstrated",
                world.id, probe.id
            ),
        };
    }
    for r in reports {
        if let Some(contact) = &r.contact
            && (contact.a != world.id || contact.b != probe.id)
        {
            return CompatibilityVerdict::Blocked {
                destination,
                tick: Some(r.tick),
                reason: format!(
                    "report at tick {} names colliders {} / {} instead of {} / {}; \
                     refusing to certify foreign reports",
                    r.tick, contact.a, contact.b, world.id, probe.id
                ),
            };
        }
    }
    let contact_ticks: Vec<u64> = reports
        .iter()
        .filter(|r| r.contact.is_some())
        .map(|r| r.tick)
        .collect();
    let discriminating_ticks: Vec<u64> = reports
        .iter()
        .filter(|r| r.probe_inside_bounds && r.contact.is_none())
        .map(|r| r.tick)
        .collect();
    if contact_ticks.is_empty() {
        return CompatibilityVerdict::Blocked {
            destination,
            tick: None,
            reason: format!(
                "tape against collider {} / probe {} never produced a contact; \
                 baked-geometry compatibility is not demonstrated",
                world.id, probe.id
            ),
        };
    }
    if discriminating_ticks.is_empty() {
        return CompatibilityVerdict::Blocked {
            destination,
            tick: None,
            reason: format!(
                "tape against collider {} / probe {} never placed the probe inside the \
                 bounds without contact (notch); contour-vs-box discrimination is not \
                 demonstrated, so compatibility is blocked",
                world.id, probe.id
            ),
        };
    }
    CompatibilityVerdict::Compatible {
        destination,
        contact_ticks,
        discriminating_ticks,
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Studio state (GUI document surface, undoable via SetPhysicsStudioState)
// ─────────────────────────────────────────────────────────────────────────

/// `extension_data` key the physics studio state persists under.
pub const PHYSICS_STUDIO_KEY: &str = "physics_studio";
/// Format version of [`PhysicsStudioState`] JSON.
pub const PHYSICS_STUDIO_FORMAT_VERSION: u32 = 1;

/// Persisted PhysicsEditor state: the authored colliders of one
/// scene document. Colliders stay in insertion order; ids are
/// unique (enforced by every mutator and by [`Self::validate`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhysicsStudioState {
    /// Schema version of this state (see [`PHYSICS_STUDIO_FORMAT_VERSION`]).
    #[serde(default = "default_physics_version")]
    pub version: u32,
    /// Authored colliders (baked snapshots included).
    #[serde(default)]
    pub colliders: Vec<AuthoredCollider>,
}

fn default_physics_version() -> u32 {
    PHYSICS_STUDIO_FORMAT_VERSION
}

impl Default for PhysicsStudioState {
    fn default() -> Self {
        Self {
            version: PHYSICS_STUDIO_FORMAT_VERSION,
            colliders: Vec::new(),
        }
    }
}

/// Baked-geometry footprint of one collider after
/// [`PhysicsStudioState::simplify_and_rebake`] (TASK-800): the
/// piece areas in baked order, their sum, the total baked vertex
/// count and the bake hash — the exact values every channel
/// (Rust service, CLI, SDK server, MCP, Code Mode) must agree on
/// for the same simplified contour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColliderFootprint {
    /// Collider this footprint describes.
    pub collider: StableId,
    /// Bake hash of the rebaked snapshot.
    pub bake_hash: String,
    /// Area of each baked convex piece, in baked order.
    pub piece_areas: Vec<f32>,
    /// Sum of the piece areas (the collider's baked area).
    pub total_area: f32,
    /// Total baked vertices across all pieces.
    pub vertex_count: usize,
}

impl ColliderFootprint {
    /// Footprint of a collider's current baked snapshot.
    pub fn of(collider: &AuthoredCollider) -> Self {
        let piece_areas: Vec<f32> = collider.baked_polygons.iter().map(|p| p.area()).collect();
        Self {
            collider: collider.id.clone(),
            bake_hash: collider.bake_hash.clone(),
            total_area: piece_areas.iter().sum(),
            vertex_count: collider.baked_polygons.iter().map(|p| p.points.len()).sum(),
            piece_areas,
        }
    }
}

impl PhysicsStudioState {
    /// Add a collider. Duplicate id or invalid collider ⇒ error and
    /// the state is unchanged.
    pub fn add_collider(&mut self, collider: AuthoredCollider) -> Result<(), PhysicsError> {
        collider.validate()?;
        if self.colliders.iter().any(|c| c.id == collider.id) {
            return Err(PhysicsError::InvalidState(format!(
                "duplicate collider id '{}'",
                collider.id
            )));
        }
        self.colliders.push(collider);
        Ok(())
    }

    /// Insert or replace the collider with the same id (an authored
    /// edit); the rest of the state is preserved.
    pub fn upsert_collider(&mut self, collider: AuthoredCollider) -> Result<(), PhysicsError> {
        collider.validate()?;
        match self.colliders.iter_mut().find(|c| c.id == collider.id) {
            Some(slot) => *slot = collider,
            None => self.colliders.push(collider),
        }
        Ok(())
    }

    /// Remove and return a collider by id.
    pub fn remove_collider(&mut self, id: &StableId) -> Result<AuthoredCollider, PhysicsError> {
        let pos = self
            .colliders
            .iter()
            .position(|c| &c.id == id)
            .ok_or_else(|| PhysicsError::UnknownCollider(id.clone()))?;
        Ok(self.colliders.remove(pos))
    }

    /// Look up a collider by id.
    pub fn get_collider(&self, id: &StableId) -> Option<&AuthoredCollider> {
        self.colliders.iter().find(|c| &c.id == id)
    }

    /// Colliders attached to one owner entity, in state order.
    pub fn colliders_for_entity<'a>(
        &'a self,
        owner: &'a StableId,
    ) -> impl Iterator<Item = &'a AuthoredCollider> + 'a {
        self.colliders
            .iter()
            .filter(move |c| c.owner_entity.as_ref() == Some(owner))
    }

    /// Move one source vertex of a stored collider and rebake it
    /// as ONE atomic operation (TASK-772): the Colisiones studio's
    /// drag gesture commits exactly this against the document, so
    /// one undo restores source, baked polygons and hash together.
    ///
    /// `point` is in model y-up source units — callers convert
    /// from their display space exactly once before calling (the
    /// bridge/panel boundary owns that single conversion; this op
    /// never flips). Unknown id ⇒
    /// [`PhysicsError::UnknownCollider`]; any refusal (range,
    /// parametric source, non-finite point, or a moved shape that
    /// fails to bake) is [`PhysicsError::InvalidVertex`] naming
    /// the vertex, and the state — including the last valid baked
    /// result — is left untouched.
    pub fn move_collider_vertex(
        &mut self,
        id: &StableId,
        contour: usize,
        vertex: usize,
        point: Vec2,
    ) -> Result<(), PhysicsError> {
        let pos = self
            .colliders
            .iter()
            .position(|c| &c.id == id)
            .ok_or_else(|| PhysicsError::UnknownCollider(id.clone()))?;
        let mut next = self.colliders[pos].clone();
        next.move_source_vertex(contour, vertex, point)?;
        next.rebake().map_err(|e| PhysicsError::InvalidVertex {
            collider: id.clone(),
            contour,
            vertex,
            reason: e.to_string(),
        })?;
        self.colliders[pos] = next;
        Ok(())
    }

    /// Explicitly re-bake one stored collider from its current
    /// source (the GUI "regenerate" action). Unknown id ⇒ error and
    /// the state is unchanged; a failed bake leaves the previous
    /// snapshot intact.
    /// Simplify one stored collider's contour at `tolerance` and
    /// recalculate its baked geometry as ONE atomic domain
    /// operation (TASK-800): the simplified silhouette/polygon
    /// becomes the new source, the bake-time simplification is
    /// cleared (so the baked snapshot is exactly the simplified
    /// source, never double-simplified), and the collider is
    /// rebaked + revalidated before the change is committed.
    ///
    /// Refusals mutate nothing: unknown id =>
    /// [`PhysicsError::UnknownCollider`]; negative or non-finite
    /// tolerance => [`PhysicsError::InvalidTolerance`]; parametric
    /// capsule/circle sources have no contour to simplify =>
    /// [`PhysicsError::InvalidShape`]; a simplification that
    /// collapses or self-intersects propagates its geometry
    /// error. On success the returned [`ColliderFootprint`]
    /// describes the new baked pieces so a headless consumer can
    /// verify the effect from one request plus one later read,
    /// without driving the GUI.
    pub fn simplify_and_rebake(
        &mut self,
        id: &StableId,
        tolerance: f32,
    ) -> Result<ColliderFootprint, PhysicsError> {
        check_simplify_tolerance(tolerance)?;
        let pos = self
            .colliders
            .iter()
            .position(|c| &c.id == id)
            .ok_or_else(|| PhysicsError::UnknownCollider(id.clone()))?;
        let mut next = self.colliders[pos].clone();
        match &next.source {
            ColliderSource::Silhouette(sil) => {
                next.source = ColliderSource::Silhouette(simplify_silhouette(sil, tolerance)?);
            }
            ColliderSource::Polygon(poly) => {
                let sil = Silhouette::single(poly.points.clone(), FillRule::NonZero);
                let simplified = simplify_silhouette(&sil, tolerance)?;
                let points = simplified.contours.into_iter().next().ok_or_else(|| {
                    PhysicsError::Geometry(GeometryError::Degenerate(
                        "simplified polygon lost its contour".to_string(),
                    ))
                })?;
                next.source = ColliderSource::Polygon(ColliderPolygon { points });
            }
            ColliderSource::Capsule { .. } | ColliderSource::Circle { .. } => {
                return Err(PhysicsError::InvalidShape(format!(
                    "collider {id} has a parametric source with no contour to simplify"
                )));
            }
        }
        next.bake_options.simplify_tolerance = None;
        next.rebake()?;
        next.validate()?;
        let footprint = ColliderFootprint::of(&next);
        self.colliders[pos] = next;
        Ok(footprint)
    }

    /// Explicitly re-bake one stored collider from its current
    /// source (the GUI "regenerate" action). Unknown id ⇒ error and
    /// the state is unchanged; a failed bake leaves the previous
    /// snapshot intact.
    pub fn rebake_collider(&mut self, id: &StableId) -> Result<(), PhysicsError> {
        let collider = self
            .colliders
            .iter_mut()
            .find(|c| &c.id == id)
            .ok_or_else(|| PhysicsError::UnknownCollider(id.clone()))?;
        let mut next = collider.clone();
        next.rebake()?;
        *collider = next;
        Ok(())
    }

    /// Whole-state validation: supported version, unique ids, every
    /// collider valid.
    pub fn validate(&self) -> Result<(), PhysicsError> {
        if self.version != PHYSICS_STUDIO_FORMAT_VERSION {
            return Err(PhysicsError::InvalidState(format!(
                "unsupported physics studio version {} (expected {})",
                self.version, PHYSICS_STUDIO_FORMAT_VERSION
            )));
        }
        let mut seen: Vec<&StableId> = Vec::with_capacity(self.colliders.len());
        for collider in &self.colliders {
            collider.validate()?;
            if seen.iter().any(|id| *id == &collider.id) {
                return Err(PhysicsError::InvalidState(format!(
                    "duplicate collider id '{}'",
                    collider.id
                )));
            }
            seen.push(&collider.id);
        }
        Ok(())
    }
}

impl SceneDocument {
    /// The persisted physics studio state, when this document has one
    /// (absent key or malformed stored value both yield `None`,
    /// mirroring `rig_studio()`; the raw value stays preserved in
    /// `extension_data` either way).
    pub fn physics_studio(&self) -> Option<PhysicsStudioState> {
        match self.extension_data.get(PHYSICS_STUDIO_KEY) {
            Some(value) => serde_json::from_value(value.clone()).ok(),
            None => None,
        }
    }

    /// Store (or with `None`, remove) the physics studio state. An
    /// invalid state is still stored verbatim — validation is the
    /// command gate, mirroring `set_rig_studio`.
    pub fn set_physics_studio(&mut self, state: Option<PhysicsStudioState>) {
        match state {
            None => {
                self.extension_data.remove(PHYSICS_STUDIO_KEY);
            }
            Some(state) => {
                if let Ok(value) = serde_json::to_value(&state) {
                    self.extension_data
                        .insert(PHYSICS_STUDIO_KEY.to_string(), value);
                }
            }
        }
    }
}
