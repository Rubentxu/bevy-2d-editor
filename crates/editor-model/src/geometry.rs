//! Common procedural geometry (TASK-209, composable-studio C03).
//!
//! The single silhouette contract every Studio surface (GUI/SDK/DSL/CLI/
//! MCP/WebMCP/Code Mode) and every consumer — sprite, mesh (C06/C07),
//! collider (C17), rig/motion paths (C05/C10) — is expected to share: one
//! pure path type, one flattening, one triangulation, one collider
//! derivation, so the same authored shape materializes coherently as a
//! render mesh and as a physics outline instead of three divergent
//! re-implementations.
//!
//! ## Conventions (read before authoring)
//!
//! - Coordinates are the existing plain [`Vec2`] pair — no new point type
//!   is introduced (composition C01 already fixed that vocabulary).
//!   [`LocalPoint`](crate::composition::LocalPoint),
//!   [`WorldPoint`](crate::composition::WorldPoint) and
//!   [`RigPoint`](crate::composition::RigPoint) convert to/from [`Vec2`]
//!   directly (all three are y-up, like this module). Image/Frame/Atlas
//!   points are y-down: flip explicitly with
//!   `Affine2D::scale(Vec2::new(1.0, -1.0))` — never silently.
//! - Y-up everywhere below: counter-clockwise winding has positive
//!   signed area. Normalized silhouettes carry outer contours CCW and
//!   hole contours CW. Triangulation classifies contours by containment
//!   depth (not by input winding), so a CW-authored contour triangulates
//!   correctly instead of producing garbage; colliders are always
//!   emitted normalized CCW.
//! - Degenerate input is an explicit [`GeometryError`], never silent
//!   garbage: empty paths, point/line-only contours, zero-area
//!   (collinear) contours, non-finite coordinates and self-intersecting
//!   contours are all rejected by validation/triangulation/collider
//!   derivation. Fill closes open subpaths implicitly (standard vector
//!   semantics); stroke preserves openness (caps apply).
//!
//! ## Operations
//!
//! - Paths: move/line/quadratic/cubic Bézier/close commands, Catmull-Rom
//!   splines lowered to cubics, adaptive flattening to polylines.
//! - Primitives: rect, rounded rect, ellipse/circle (cubic segments),
//!   regular polygon, star, polyline.
//! - Fill: ear-clipping triangulation of simple (possibly holed,
//!   multi-contour) silhouettes → vertex/index [`MeshGeometry`].
//! - Stroke: polyline → outline silhouette (miter/bevel/round joins,
//!   butt/square/round caps, miter limit with bevel fallback).
//! - Transforms: [`Affine2D`] (compose/inverse), plus
//!   [`Affine2D::from_placement`] reusing C01's `Placement` affine so a
//!   Local-space silhouette lands in World space through the exact same
//!   mapping `Placement::to_world` applies to points.
//! - Queries: signed/absolute area, perimeter, bounds, even-odd point
//!   containment, winding, simplicity (self-intersection) check.
//!
//! ## Crate evaluation (evidence first, no dependency adopted)
//!
//! Evaluated against Bevy 0.20.1 (workspace pin) with crates.io metadata
//! queried 2026-12-23 (repo rustc 1.99.0):
//!
//! | Crate | Latest stable | License (SPDX, per version) | Direct deps | Verdict |
//! |-------|---------------|------------------------------|-------------|---------|
//! | lyon | 1.0.19 | MIT OR Apache-2.0 | 3 (own subcrates) | Not adopted now: clean license and the strongest tessellator, but its euclid `Point`/`Path` types would either become editor-model's persisted serde schema or need a permanent adapter at every consumer; tessellation size also counts against the WASM budget (ADR-0029). Revisit if C06 needs tessellation of self-intersecting fills. |
//! | kurbo | 0.13.2 | Apache-2.0 OR MIT (rust ≥1.85) | 11 | Not adopted: excellent curves/area/stroke outlines, but no fill triangulation (earcut would still be needed) and the widest optional surface (euclid/mint/schemars). |
//! | tiny-skia | 0.12.0 | BSD-3-Clause | 7 | Not adopted: a rasterizer, not a mesh triangulator or collider source; BSD-3 differs from the repo's MIT OR Apache-2.0. Already in Cargo.lock transitively (0.11.4 via sctk-adwaita) with no direct use. Candidate for C16 raster work, not this core. |
//! | geo | 0.34.0 | MIT OR Apache-2.0 (rust ≥1.90) | 19 | Not adopted now: real booleans/triangulation, but f64 `Coord` types clash with the repo's f32 [`Vec2`] model and 19 direct deps is disproportionate for (paths, triangulation, collider, stroke). Candidate if C17 needs booleans/convex decomposition. |
//!
//! Decision: own minimal core with **zero new dependencies**
//! (`Cargo.toml`/`Cargo.lock` unchanged). The deliverables above are
//! exactly the subset C06/C17/C05/C10 need; each algorithm here is small,
//! deterministic and directly fixture-tested.
//!
//! ## Explicitly NOT_RUN in this slice
//!
//! - **Boolean operations** (union/intersection/difference): no adopted
//!   crate provides them at reasonable cost (geo/i_overlay rejected
//!   above); NOT_RUN/no-goal until C17 proves the need, with the
//!   evaluation above as evidence — not silently absent.
//! - **Gradients and rasterization**: tiny-skia rejected above is the
//!   candidate for C16 (Raster/Sprite Studio); NOT_RUN here. Bevy/GPU
//!   remains the renderer — no parallel rasterizer is introduced.
//! - **Surface parity** (GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode ops): this
//!   is a pure-core foundation with no Studio consumer wired yet, so
//!   those surfaces are NOT_RUN (not silently passed) until the first
//!   consumer task routes commands through the existing channels — the
//!   same stance composition.rs (C01) took. All types are
//!   serde-serializable, so adapters can carry them verbatim once wired.
//! - **WASM execution**: `editor-model` already compiles for wasm32 as
//!   part of `editor-wasm`; this module uses only `f32` math available
//!   there. A wasm32 compile check is run when the target is installed
//!   and reported in the task evidence; otherwise NOT_RUN.
//!
//! ## Consumers and risks
//!
//! - C06 (slots/skins) and C07 (mesh/skinning): consume
//!   [`MeshGeometry`] vertices/indices (positions are silhouette points,
//!   indices `u32`); skin weights are C07's layer on top of these
//!   vertices, not defined here.
//! - C17 (PhysicsEditor): consume `to_collider_polygon(s)` — simple,
//!   CCW, y-up polygons. Concave outlines are returned as-is:
//!   convex decomposition / simplification / alpha tracing are C17's
//!   job and are NOT_RUN here. Holed silhouettes are rejected for
//!   colliders with an explicit error instead of silently dropping
//!   holes.
//! - C05/C10 (motion/rig): consume flattened paths and
//!   [`Affine2D`]/`Placement` transforms; attachment semantics stay in
//!   composition.rs.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::composition::{LocalPoint, RigPoint, WorldPoint};
use crate::document::Vec2;

// ─────────────────────────────────────────────────────────────────────────
// Errors
// ─────────────────────────────────────────────────────────────────────────

/// Errors returned by geometry validation, flattening, triangulation,
/// collider derivation and stroke expansion. Degenerate or malformed
/// input always fails loudly here — never produces silent garbage
/// geometry that downstream consumers would have to guess at.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum GeometryError {
    /// The path/silhouette has no contours or no points at all.
    #[error("empty geometry: no points to process")]
    Empty,
    /// The contour has too few distinct points or zero area (all points
    /// collinear / coincident), so it encloses nothing.
    #[error("degenerate geometry: {0}")]
    Degenerate(String),
    /// A coordinate is NaN or infinite.
    #[error("non-finite coordinate in geometry")]
    NonFinite,
    /// A contour crosses itself (bowtie and friends). Colliders must be
    /// simple polygons and this triangulator refuses to guess a fill
    /// for self-intersecting input instead of inventing one.
    #[error("self-intersecting contour")]
    SelfIntersecting,
    /// The silhouette topology is unsupported for the requested
    /// derivation (e.g. holes in a single collider polygon).
    #[error("unsupported topology: {0}")]
    UnsupportedTopology(String),
    /// Invalid stroke parameters (non-positive/non-finite width, …).
    #[error("invalid stroke: {0}")]
    InvalidStroke(String),
    /// Invalid flattening tolerance (non-positive or non-finite).
    #[error("invalid flattening tolerance: {0}")]
    InvalidTolerance(String),
}

// ─────────────────────────────────────────────────────────────────────────
// Point conversions (C01 spaces, no new point types)
// ─────────────────────────────────────────────────────────────────────────

impl From<LocalPoint> for Vec2 {
    fn from(p: LocalPoint) -> Self {
        Vec2::new(p.x, p.y)
    }
}

impl From<Vec2> for LocalPoint {
    fn from(p: Vec2) -> Self {
        LocalPoint::new(p.x, p.y)
    }
}

impl From<WorldPoint> for Vec2 {
    fn from(p: WorldPoint) -> Self {
        Vec2::new(p.x, p.y)
    }
}

impl From<Vec2> for WorldPoint {
    fn from(p: Vec2) -> Self {
        WorldPoint::new(p.x, p.y)
    }
}

impl From<RigPoint> for Vec2 {
    fn from(p: RigPoint) -> Self {
        Vec2::new(p.x, p.y)
    }
}

impl From<Vec2> for RigPoint {
    fn from(p: Vec2) -> Self {
        RigPoint::new(p.x, p.y)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Path commands and Path2D
// ─────────────────────────────────────────────────────────────────────────

/// One drawing command of a [`Path2D`]. Coordinates are plain [`Vec2`]
/// in whatever space the authoring caller declares (y-up by module
/// convention); the path itself is space-agnostic data.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathCommand {
    /// Lift the pen and start a new subpath at this point.
    MoveTo(Vec2),
    /// Straight segment from the current point to this point.
    LineTo(Vec2),
    /// Quadratic Bézier segment (`control` … `end`).
    QuadTo {
        /// Bézier control point.
        control: Vec2,
        /// Segment end point (becomes the current point).
        end: Vec2,
    },
    /// Cubic Bézier segment (`c1`, `c2` … `end`).
    CubicTo {
        /// First Bézier control point.
        c1: Vec2,
        /// Second Bézier control point.
        c2: Vec2,
        /// Segment end point (becomes the current point).
        end: Vec2,
    },
    /// Close the current subpath with a straight segment back to its
    /// start point. Fill semantics treat unclosed subpaths the same;
    /// stroke semantics respect openness for caps.
    Close,
}

/// A procedural 2D path: an ordered command list (see [`PathCommand`]).
/// This is the authored form; [`Path2D::flatten`] lowers it to polylines
/// and [`Silhouette`] is the flattened, fill-ready form.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Path2D {
    /// Ordered drawing commands.
    pub commands: Vec<PathCommand>,
}

impl Path2D {
    /// Empty path (no commands). Flattening yields no subpaths;
    /// silhouette derivation fails with [`GeometryError::Empty`].
    pub fn new() -> Self {
        Self {
            commands: Vec::new(),
        }
    }

    /// Append one raw command.
    pub fn push(&mut self, command: PathCommand) -> &mut Self {
        self.commands.push(command);
        self
    }

    /// Lift the pen; start a new subpath at `p`.
    pub fn move_to(&mut self, p: Vec2) -> &mut Self {
        self.push(PathCommand::MoveTo(p))
    }

    /// Straight segment to `p`.
    pub fn line_to(&mut self, p: Vec2) -> &mut Self {
        self.push(PathCommand::LineTo(p))
    }

    /// Quadratic Bézier segment via `control` to `end`.
    pub fn quad_to(&mut self, control: Vec2, end: Vec2) -> &mut Self {
        self.push(PathCommand::QuadTo { control, end })
    }

    /// Cubic Bézier segment via `c1`, `c2` to `end`.
    pub fn cubic_to(&mut self, c1: Vec2, c2: Vec2, end: Vec2) -> &mut Self {
        self.push(PathCommand::CubicTo { c1, c2, end })
    }

    /// Close the current subpath.
    pub fn close_path(&mut self) -> &mut Self {
        self.push(PathCommand::Close)
    }
}

// Small Vec2 algebra helpers (the model Vec2 is a plain pair by design).
fn vadd(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x + b.x, a.y + b.y)
}
fn vsub(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x - b.x, a.y - b.y)
}
fn vmul(a: Vec2, s: f32) -> Vec2 {
    Vec2::new(a.x * s, a.y * s)
}
fn vdot(a: Vec2, b: Vec2) -> f32 {
    a.x * b.x + a.y * b.y
}
fn vcross(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}
fn vlen(a: Vec2) -> f32 {
    vdot(a, a).sqrt()
}
fn vfinite(a: Vec2) -> bool {
    a.x.is_finite() && a.y.is_finite()
}
fn vunit(a: Vec2) -> Vec2 {
    let l = vlen(a);
    if l > 0.0 && l.is_finite() {
        vmul(a, 1.0 / l)
    } else {
        Vec2::new(0.0, 0.0)
    }
}

/// Per-corner radii for [`Path2D::rounded_rect`], in path units.
/// Radii are clamped to half the smaller side at construction time.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CornerRadii {
    /// Top-left corner radius (y-up: the corner at min-x/max-y).
    pub top_left: f32,
    /// Top-right corner radius.
    pub top_right: f32,
    /// Bottom-right corner radius.
    pub bottom_right: f32,
    /// Bottom-left corner radius.
    pub bottom_left: f32,
}

impl CornerRadii {
    /// The same radius at every corner.
    pub fn uniform(r: f32) -> Self {
        Self {
            top_left: r,
            top_right: r,
            bottom_right: r,
            bottom_left: r,
        }
    }

    /// Square corners (a plain rect).
    pub fn square() -> Self {
        Self::uniform(0.0)
    }
}

impl Path2D {
    /// Closed polyline through `points` (no implicit close point: the
    /// regularization happens at flatten/validate time).
    pub fn from_points(points: &[Vec2], closed: bool) -> Self {
        let mut path = Path2D::new();
        for (i, p) in points.iter().enumerate() {
            if i == 0 {
                path.move_to(*p);
            } else {
                path.line_to(*p);
            }
        }
        if closed && points.len() > 1 {
            path.close_path();
        }
        path
    }

    /// Axis-aligned rectangle with corner at `origin` (min x / min y in
    /// y-up space) and the given `size`. Winding is CCW for positive
    /// sizes; negative sizes wind CW and are normalized downstream.
    pub fn rect(origin: Vec2, size: Vec2) -> Self {
        let (x, y) = (origin.x, origin.y);
        let (w, h) = (size.x, size.y);
        let corners = [
            Vec2::new(x, y),
            Vec2::new(x + w, y),
            Vec2::new(x + w, y + h),
            Vec2::new(x, y + h),
        ];
        Self::from_points(&corners, true)
    }

    /// Rectangle centered on `center` with the given `size`.
    pub fn rect_centered(center: Vec2, size: Vec2) -> Self {
        Self::rect(
            Vec2::new(center.x - size.x * 0.5, center.y - size.y * 0.5),
            size,
        )
    }

    /// Axis-aligned rounded rectangle. Corners are quadratic Béziers;
    /// each radius is clamped to `[0, min(w,h)/2]` (non-finite radii
    /// clamp to 0 — validation of the resulting path still reports
    /// non-finite coordinates explicitly).
    pub fn rounded_rect(origin: Vec2, size: Vec2, radii: CornerRadii) -> Self {
        let max_r = (size.x.abs().min(size.y.abs())) * 0.5;
        let clamp = |r: f32| {
            if r.is_finite() {
                r.clamp(0.0, max_r)
            } else {
                0.0
            }
        };
        let (tl, tr, br, bl) = (
            clamp(radii.top_left),
            clamp(radii.top_right),
            clamp(radii.bottom_right),
            clamp(radii.bottom_left),
        );
        let (x0, y0) = (origin.x, origin.y);
        let (x1, y1) = (x0 + size.x, y0 + size.y);
        let mut p = Path2D::new();
        // Start at bottom edge after the bottom-left corner, go CCW.
        p.move_to(Vec2::new(x0 + bl, y0));
        p.line_to(Vec2::new(x1 - br, y0));
        p.quad_to(Vec2::new(x1, y0), Vec2::new(x1, y0 + br));
        p.line_to(Vec2::new(x1, y1 - tr));
        p.quad_to(Vec2::new(x1, y1), Vec2::new(x1 - tr, y1));
        p.line_to(Vec2::new(x0 + tl, y1));
        p.quad_to(Vec2::new(x0, y1), Vec2::new(x0, y1 - tl));
        p.line_to(Vec2::new(x0, y0 + bl));
        p.quad_to(Vec2::new(x0, y0), Vec2::new(x0 + bl, y0));
        p.close_path();
        p
    }

    /// Axis-aligned ellipse (4 cubic Bézier segments, kappa-optimal).
    /// `radii` are the semi-axes; negative radii wind CW and are
    /// normalized downstream.
    pub fn ellipse(center: Vec2, radii: Vec2) -> Self {
        const KAPPA: f32 = 0.552_284_8; // 4/3 * tan(pi/8)
        let (cx, cy) = (center.x, center.y);
        let (rx, ry) = (radii.x, radii.y);
        let (kx, ky) = (KAPPA * rx, KAPPA * ry);
        let mut p = Path2D::new();
        p.move_to(Vec2::new(cx + rx, cy));
        p.cubic_to(
            Vec2::new(cx + rx, cy + ky),
            Vec2::new(cx + kx, cy + ry),
            Vec2::new(cx, cy + ry),
        );
        p.cubic_to(
            Vec2::new(cx - kx, cy + ry),
            Vec2::new(cx - rx, cy + ky),
            Vec2::new(cx - rx, cy),
        );
        p.cubic_to(
            Vec2::new(cx - rx, cy - ky),
            Vec2::new(cx - kx, cy - ry),
            Vec2::new(cx, cy - ry),
        );
        p.cubic_to(
            Vec2::new(cx + kx, cy - ry),
            Vec2::new(cx + rx, cy - ky),
            Vec2::new(cx + rx, cy),
        );
        p.close_path();
        p
    }

    /// Circle of the given radius around `center`.
    pub fn circle(center: Vec2, radius: f32) -> Self {
        Self::ellipse(center, Vec2::new(radius, radius))
    }

    /// Regular polygon with `sides` vertices on the circle of the given
    /// `radius` around `center`, first vertex at `rotation_rad` (CCW in
    /// y-up space). Fewer than 3 sides is rejected explicitly.
    pub fn regular_polygon(
        center: Vec2,
        radius: f32,
        sides: u32,
        rotation_rad: f32,
    ) -> Result<Self, GeometryError> {
        if sides < 3 {
            return Err(GeometryError::Degenerate(format!(
                "regular polygon needs at least 3 sides, got {sides}"
            )));
        }
        let mut pts = Vec::with_capacity(sides as usize);
        for i in 0..sides {
            let a = rotation_rad + (i as f32) * (std::f32::consts::TAU / sides as f32);
            pts.push(Vec2::new(
                center.x + radius * a.cos(),
                center.y + radius * a.sin(),
            ));
        }
        Ok(Self::from_points(&pts, true))
    }

    /// `points`-pointed star alternating outer/inner radii around
    /// `center`, first spike at `rotation_rad`. Concave by construction
    /// (when `inner_radius < outer_radius`); fewer than 2 points is
    /// rejected explicitly.
    pub fn star(
        center: Vec2,
        outer_radius: f32,
        inner_radius: f32,
        points: u32,
        rotation_rad: f32,
    ) -> Result<Self, GeometryError> {
        if points < 2 {
            return Err(GeometryError::Degenerate(format!(
                "star needs at least 2 points, got {points}"
            )));
        }
        let n = (points * 2) as usize;
        let mut pts = Vec::with_capacity(n);
        for i in 0..n {
            let a = rotation_rad + (i as f32) * (std::f32::consts::TAU / n as f32);
            let r = if i % 2 == 0 {
                outer_radius
            } else {
                inner_radius
            };
            pts.push(Vec2::new(center.x + r * a.cos(), center.y + r * a.sin()));
        }
        Ok(Self::from_points(&pts, true))
    }

    /// Catmull-Rom spline through `points`, lowered to cubic Bézier
    /// segments (passes through every control point). Open splines
    /// duplicate endpoints for the phantom neighbors; closed splines
    /// wrap. Fewer than 2 points yields a degenerate path that
    /// validation rejects (or an empty path for 0 points).
    pub fn from_catmull_rom(points: &[Vec2], closed: bool) -> Self {
        let mut path = Path2D::new();
        if points.is_empty() {
            return path;
        }
        if points.len() == 1 {
            path.move_to(points[0]);
            return path;
        }
        let n = points.len();
        let get = |i: i64| -> Vec2 {
            if closed {
                points[i.rem_euclid(n as i64) as usize]
            } else {
                points[i.clamp(0, n as i64 - 1) as usize]
            }
        };
        let segments = if closed { n } else { n - 1 };
        path.move_to(points[0]);
        for i in 0..segments as i64 {
            let p0 = get(i - 1);
            let p1 = get(i);
            let p2 = get(i + 1);
            let p3 = get(i + 2);
            // Catmull-Rom → Bézier control points (uniform tension).
            let c1 = vadd(p1, vmul(vsub(p2, p0), 1.0 / 6.0));
            let c2 = vsub(p2, vmul(vsub(p3, p1), 1.0 / 6.0));
            path.cubic_to(c1, c2, p2);
        }
        if closed {
            path.close_path();
        }
        path
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Flattening (adaptive Bézier subdivision)
// ─────────────────────────────────────────────────────────────────────────

/// One flattened subpath: polyline points plus openness. `closed`
/// subpaths repeat neither start nor end specially — consumers treat
/// the point list modulo its length.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlatSubpath {
    /// Polyline points in drawing order.
    pub points: Vec<Vec2>,
    /// True when the subpath was explicitly closed with `Close`.
    pub closed: bool,
}

const MAX_FLATTEN_DEPTH: u32 = 18;

fn flatten_quad_into(out: &mut Vec<Vec2>, a: Vec2, c: Vec2, b: Vec2, tol: f32, depth: u32) {
    // Flatness: distance from the control point to the chord.
    let chord = vsub(b, a);
    let len2 = vdot(chord, chord);
    let dist = if len2 > 0.0 {
        (vcross(chord, vsub(c, a)).abs()) / len2.sqrt()
    } else {
        vlen(vsub(c, a))
    };
    if dist <= tol || depth >= MAX_FLATTEN_DEPTH {
        out.push(b);
        return;
    }
    let ac = vmul(vadd(a, c), 0.5);
    let cb = vmul(vadd(c, b), 0.5);
    let m = vmul(vadd(ac, cb), 0.5);
    flatten_quad_into(out, a, ac, m, tol, depth + 1);
    flatten_quad_into(out, m, cb, b, tol, depth + 1);
}

fn flatten_cubic_into(
    out: &mut Vec<Vec2>,
    a: Vec2,
    c1: Vec2,
    c2: Vec2,
    b: Vec2,
    tol: f32,
    depth: u32,
) {
    let chord = vsub(b, a);
    let len2 = vdot(chord, chord);
    let dist = |p: Vec2| -> f32 {
        if len2 > 0.0 {
            vcross(chord, vsub(p, a)).abs() / len2.sqrt()
        } else {
            vlen(vsub(p, a))
        }
    };
    if (dist(c1) <= tol && dist(c2) <= tol) || depth >= MAX_FLATTEN_DEPTH {
        out.push(b);
        return;
    }
    let a1 = vmul(vadd(a, c1), 0.5);
    let mm = vmul(vadd(c1, c2), 0.5);
    let b2 = vmul(vadd(c2, b), 0.5);
    let am = vmul(vadd(a1, mm), 0.5);
    let mb = vmul(vadd(mm, b2), 0.5);
    let m = vmul(vadd(am, mb), 0.5);
    flatten_cubic_into(out, a, a1, am, m, tol, depth + 1);
    flatten_cubic_into(out, m, mb, b2, b, tol, depth + 1);
}

impl Path2D {
    /// Lower every subpath to a polyline. `tolerance` is the maximum
    /// allowed distance (path units) between a curve and its polyline
    /// chord; must be finite and positive. A command sequence that
    /// draws before moving treats the origin as the implicit start
    /// (standard lenient vector behavior, documented here).
    pub fn flatten(&self, tolerance: f32) -> Result<Vec<FlatSubpath>, GeometryError> {
        if !tolerance.is_finite() || tolerance <= 0.0 {
            return Err(GeometryError::InvalidTolerance(format!(
                "tolerance must be finite and positive, got {tolerance}"
            )));
        }
        // Reject non-finite coordinates up front: NaN comparisons would
        // otherwise force subdivision to the depth cap for no signal.
        for cmd in &self.commands {
            let finite = match *cmd {
                PathCommand::MoveTo(p) | PathCommand::LineTo(p) => vfinite(p),
                PathCommand::QuadTo { control, end } => vfinite(control) && vfinite(end),
                PathCommand::CubicTo { c1, c2, end } => vfinite(c1) && vfinite(c2) && vfinite(end),
                PathCommand::Close => true,
            };
            if !finite {
                return Err(GeometryError::NonFinite);
            }
        }
        let mut subs: Vec<FlatSubpath> = Vec::new();
        let mut current: Vec<Vec2> = Vec::new();
        let mut start: Option<Vec2> = None;
        let mut cur: Vec2 = Vec2::new(0.0, 0.0);
        let finish = |subs: &mut Vec<FlatSubpath>, current: &mut Vec<Vec2>, closed: bool| {
            if !current.is_empty() {
                subs.push(FlatSubpath {
                    points: std::mem::take(current),
                    closed,
                });
            }
        };
        for cmd in &self.commands {
            match *cmd {
                PathCommand::MoveTo(p) => {
                    finish(&mut subs, &mut current, false);
                    start = Some(p);
                    cur = p;
                    current.push(p);
                }
                PathCommand::LineTo(p) => {
                    if current.is_empty() {
                        start = Some(cur);
                        current.push(cur);
                    }
                    current.push(p);
                    cur = p;
                }
                PathCommand::QuadTo { control, end } => {
                    if current.is_empty() {
                        start = Some(cur);
                        current.push(cur);
                    }
                    flatten_quad_into(&mut current, cur, control, end, tolerance, 0);
                    cur = end;
                }
                PathCommand::CubicTo { c1, c2, end } => {
                    if current.is_empty() {
                        start = Some(cur);
                        current.push(cur);
                    }
                    flatten_cubic_into(&mut current, cur, c1, c2, end, tolerance, 0);
                    cur = end;
                }
                PathCommand::Close => {
                    if let Some(s) = start {
                        if current.last() != Some(&s) {
                            current.push(s);
                        }
                        cur = s;
                    }
                    finish(&mut subs, &mut current, true);
                    start = None;
                }
            }
        }
        finish(&mut subs, &mut current, false);
        Ok(subs)
    }

    /// Total arc length of this path at the given flattening
    /// tolerance: the sum of the flattened polyline lengths over all
    /// subpaths (pen lifts between subpaths add no length; a closed
    /// subpath includes its closing segment). The primitive C05 path
    /// constraints and C17/C19 motion consume for arc-length
    /// parametrization.
    pub fn path_length(&self, tolerance: f32) -> Result<f32, GeometryError> {
        Ok(self
            .flatten(tolerance)?
            .iter()
            .map(FlatSubpath::length)
            .sum())
    }

    /// Point (and unit tangent) at arc distance `distance` from the
    /// path start, walking subpaths in drawing order (pen lifts add
    /// no length). `distance` is clamped to `[0, total_length]`, so
    /// out-of-range distances yield the path ends instead of an
    /// error. Returns `None` only when the path flattens to no
    /// points. A single-point path yields that point with a zero
    /// tangent (no direction exists).
    pub fn point_at_distance(
        &self,
        tolerance: f32,
        distance: f32,
    ) -> Result<Option<(Vec2, Vec2)>, GeometryError> {
        let subs = self.flatten(tolerance)?;
        let mut remaining = distance.max(0.0);
        let mut last: Option<(Vec2, Vec2)> = None;
        for sub in &subs {
            if let Some(hit) = sub.point_at_distance(remaining) {
                // `remaining` may exceed this subpath; the subpath
                // helper clamps, so detect exhaustion by comparing
                // against the subpath length and only then advance.
                if remaining <= sub.length() || sub.points.len() <= 1 {
                    return Ok(Some(hit));
                }
                remaining -= sub.length();
                last = Some(hit);
            }
        }
        Ok(last)
    }

    /// Flatten into fill contours: closed subpaths and (implicitly
    /// closed) open subpaths, each without a duplicated closing point.
    /// Use [`Path2D::flatten`] when openness matters (stroke).
    pub fn flatten_contours(&self, tolerance: f32) -> Result<Vec<Vec<Vec2>>, GeometryError> {
        let subs = self.flatten(tolerance)?;
        Ok(subs
            .into_iter()
            .map(|s| {
                let mut pts = s.points;
                if s.closed {
                    if let (Some(first), Some(last)) = (pts.first(), pts.last()) {
                        if first == last && pts.len() > 1 {
                            pts.pop();
                        }
                    }
                }
                pts
            })
            .collect())
    }
}

impl FlatSubpath {
    /// Polyline arc length (including the closing segment of a
    /// `closed` subpath whose points already repeat the start, as
    /// [`Path2D::flatten`] emits them).
    pub fn length(&self) -> f32 {
        self.points
            .windows(2)
            .map(|w| vlen(vsub(w[1], w[0])))
            .sum()
    }

    /// Point (and unit tangent of the containing segment) at arc
    /// distance `distance` from this subpath's first point, clamped
    /// to `[0, length]`. `None` when the subpath has no points; a
    /// single-point subpath yields that point with a zero tangent.
    pub fn point_at_distance(&self, distance: f32) -> Option<(Vec2, Vec2)> {
        let first = *self.points.first()?;
        if self.points.len() == 1 {
            return Some((first, Vec2::new(0.0, 0.0)));
        }
        let mut remaining = distance.max(0.0);
        for w in self.points.windows(2) {
            let seg = vsub(w[1], w[0]);
            let seg_len = vlen(seg);
            if seg_len == 0.0 {
                continue;
            }
            if remaining <= seg_len {
                let t = remaining / seg_len;
                let point = Vec2::new(
                    w[0].x + seg.x * t,
                    w[0].y + seg.y * t,
                );
                return Some((point, vmul(seg, 1.0 / seg_len)));
            }
            remaining -= seg_len;
        }
        let last = *self.points.last()?;
        let prev = self.points[self.points.len() - 2];
        let seg = vsub(last, prev);
        let seg_len = vlen(seg);
        let tangent = if seg_len > 0.0 {
            vmul(seg, 1.0 / seg_len)
        } else {
            Vec2::new(0.0, 0.0)
        };
        Some((last, tangent))
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Winding, area and silhouette queries
// ─────────────────────────────────────────────────────────────────────────

/// Winding of a closed contour in y-up space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Winding {
    /// Counter-clockwise (positive signed area) — the normalized outer
    /// contour convention.
    Ccw,
    /// Clockwise (negative signed area) — the normalized hole
    /// convention, and what CW-authored input arrives as.
    Cw,
    /// Zero signed area (degenerate contour): there is no winding.
    Degenerate,
}

/// Signed area of a closed contour (shoelace; positive ⇔ CCW in y-up
/// space). The contour is treated modulo its length (a duplicated
/// closing point is harmless).
pub fn signed_area(points: &[Vec2]) -> f32 {
    if points.len() < 2 {
        return 0.0;
    }
    let mut sum = 0.0f32;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        sum += a.x * b.y - b.x * a.y;
    }
    sum * 0.5
}

/// Winding of `points`; area magnitudes below a scale-relative epsilon
/// report [`Winding::Degenerate`] instead of a coin-flip orientation.
pub fn winding_of(points: &[Vec2]) -> Winding {
    if points.len() < 3 {
        return Winding::Degenerate;
    }
    let area = signed_area(points);
    let diag = contour_diag(points);
    let eps = (diag * diag) * 1e-12;
    if area.abs() <= eps {
        Winding::Degenerate
    } else if area > 0.0 {
        Winding::Ccw
    } else {
        Winding::Cw
    }
}

fn contour_diag(points: &[Vec2]) -> f32 {
    if points.is_empty() {
        return 0.0;
    }
    let mut min = points[0];
    let mut max = points[0];
    for p in points {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    vlen(vsub(max, min))
}

/// Reverse `points` when its winding differs from `want`. Degenerate
/// contours are returned unchanged (callers validate separately).
pub fn normalize_winding(points: &[Vec2], want: Winding) -> Vec<Vec2> {
    let w = winding_of(points);
    if w == want || w == Winding::Degenerate {
        points.to_vec()
    } else {
        points.iter().rev().copied().collect()
    }
}

/// Even-odd point-in-contour test (ray cast, +x direction). Points on
/// an edge count as inside (documented tie-break, same rule
/// `contains_point` uses for silhouettes).
pub fn contour_contains_point(points: &[Vec2], p: Vec2) -> bool {
    if points.len() < 3 {
        return false;
    }
    let diag = contour_diag(points).max(1.0);
    let on_eps = diag * 1e-9;
    let mut inside = false;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        // On-edge check.
        let ab = vsub(b, a);
        let ap = vsub(p, a);
        let cross = vcross(ab, ap).abs();
        if cross <= on_eps * vlen(ab).max(1.0) && vdot(ap, vsub(p, b)) <= on_eps * on_eps.max(1.0) {
            return true;
        }
        let crosses = (a.y > p.y) != (b.y > p.y);
        if crosses {
            let x_at_y = a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y);
            if p.x < x_at_y {
                inside = !inside;
            }
        }
    }
    inside
}

fn orient_sign(a: Vec2, b: Vec2, c: Vec2) -> i32 {
    let v = vcross(vsub(b, a), vsub(c, a));
    // Scale-relative zero band handled by callers comparing against eps.
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

fn on_segment(a: Vec2, b: Vec2, p: Vec2) -> bool {
    p.x >= a.x.min(b.x) && p.x <= a.x.max(b.x) && p.y >= a.y.min(b.y) && p.y <= a.y.max(b.y)
}

/// True ⇔ segments `ab` and `cd` intersect at a point interior to both
/// (proper crossing) or overlap-touch in a way that makes a polygon
/// non-simple. Shared-endpoint adjacency is the caller's concern.
fn segments_cross(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let o1 = orient_sign(a, b, c);
    let o2 = orient_sign(a, b, d);
    let o3 = orient_sign(c, d, a);
    let o4 = orient_sign(c, d, b);
    if o1 != o2 && o3 != o4 && o1 != 0 && o2 != 0 && o3 != 0 && o4 != 0 {
        return true;
    }
    // Collinear/touching cases count as crossings for simplicity checks
    // (a contour vertex lying on a non-adjacent edge is non-simple).
    (o1 == 0 && on_segment(a, b, c))
        || (o2 == 0 && on_segment(a, b, d))
        || (o3 == 0 && on_segment(c, d, a))
        || (o4 == 0 && on_segment(c, d, b))
}

/// True when any contour crosses itself or another contour (touching
/// counts, except the shared vertices of adjacent edges within one
/// contour). Holes must not touch their outer contour either.
pub fn contours_self_intersect(contours: &[Vec<Vec2>]) -> bool {
    // Edge list with (contour, edge) identity for adjacency exclusion.
    let mut edges: Vec<(usize, usize, Vec2, Vec2)> = Vec::new();
    for (ci, pts) in contours.iter().enumerate() {
        if pts.len() < 2 {
            continue;
        }
        for i in 0..pts.len() {
            edges.push((ci, i, pts[i], pts[(i + 1) % pts.len()]));
        }
    }
    for i in 0..edges.len() {
        for j in (i + 1)..edges.len() {
            let (ca, ea, a1, a2) = edges[i];
            let (cb, eb, b1, b2) = edges[j];
            if ca == cb {
                let n = contours[ca].len();
                let adjacent = ea == eb || (ea + 1) % n == eb || (eb + 1) % n == ea;
                if adjacent {
                    continue;
                }
            }
            if segments_cross(a1, a2, b1, b2) {
                return true;
            }
        }
    }
    false
}

/// Fill rule carried by a [`Silhouette`] for raster consumers (C16).
/// Triangulation in this module classifies contours by containment
/// depth and requires simple contours, so both rules triangulate
/// identically here; the rule is part of the authored contract future
/// rasterizers must honor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FillRule {
    /// Non-zero winding number (normalized silhouette: outers CCW,
    /// holes CW cancel correctly).
    NonZero,
    /// Even-odd parity across all contours.
    EvenOdd,
}

impl Default for FillRule {
    fn default() -> Self {
        FillRule::NonZero
    }
}

/// Axis-aligned bounds of a silhouette/contour set.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    /// Minimum corner (min x, min y in y-up space).
    pub min: Vec2,
    /// Maximum corner (max x, max y in y-up space).
    pub max: Vec2,
}

impl Bounds {
    /// Width (max.x − min.x).
    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }

    /// Height (max.y − min.y).
    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }

    /// Bounds center.
    pub fn center(&self) -> Vec2 {
        Vec2::new(
            (self.min.x + self.max.x) * 0.5,
            (self.min.y + self.max.y) * 0.5,
        )
    }
}

/// A flattened, fill-ready silhouette: one or more closed contours
/// (outers and holes) plus a fill rule. Contours carry no duplicated
/// closing point. Use [`Silhouette::normalized`] for the canonical
/// outer-CCW / hole-CW winding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Silhouette {
    /// Closed contours (outers and holes together; classify by
    /// containment depth).
    pub contours: Vec<Vec<Vec2>>,
    /// Fill rule for raster consumers (see [`FillRule`]).
    pub fill_rule: FillRule,
}

/// Remove consecutive duplicate points (within `eps`) and a duplicated
/// closing point; drop consecutive collinear points lying between
/// their neighbors. Returns the cleaned contour (possibly < 3 points
/// when the input was degenerate — validation reports that).
fn clean_contour(points: &[Vec2], eps: f32) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = Vec::with_capacity(points.len());
    for &p in points {
        match out.last() {
            Some(&last) if vlen(vsub(p, last)) <= eps => {}
            _ => out.push(p),
        }
    }
    if out.len() > 1 {
        if let (Some(f), Some(l)) = (out.first(), out.last()) {
            if vlen(vsub(*f, *l)) <= eps {
                out.pop();
            }
        }
    }
    // Drop collinear middle points (on the segment between neighbors);
    // monotone edge points carry no area/topology information.
    if out.len() >= 3 {
        let diag = contour_diag(&out).max(1.0);
        let cross_eps = diag * diag * 1e-12;
        let mut i = 0;
        while i < out.len() && out.len() > 2 {
            let n = out.len();
            let prev = out[(i + n - 1) % n];
            let cur = out[i];
            let next = out[(i + 1) % n];
            let cross = vcross(vsub(cur, prev), vsub(next, cur));
            let between = vdot(vsub(cur, prev), vsub(next, cur)) >= 0.0;
            if cross.abs() <= cross_eps && between {
                out.remove(i);
            } else {
                i += 1;
            }
        }
    }
    out
}

impl Silhouette {
    /// Silhouette with a single contour.
    pub fn single(contour: Vec<Vec2>, fill_rule: FillRule) -> Self {
        Self {
            contours: vec![contour],
            fill_rule,
        }
    }

    /// Silhouette from a path at the given flattening tolerance
    /// (fill semantics: open subpaths close implicitly). May still be
    /// degenerate/self-intersecting — call [`Silhouette::validate`]
    /// (triangulation and collider derivation do it internally).
    pub fn from_path(path: &Path2D, tolerance: f32) -> Result<Self, GeometryError> {
        let contours = path.flatten_contours(tolerance)?;
        Ok(Self {
            contours,
            fill_rule: FillRule::NonZero,
        })
    }

    /// True when the silhouette has no contours at all.
    pub fn is_empty(&self) -> bool {
        self.contours.iter().all(|c| c.is_empty())
    }

    /// Cleaned contours: consecutive duplicates and collinear middle
    /// points removed, duplicated closing points dropped. This is the
    /// exact point sequence triangulation and collider derivation
    /// operate on, which is what makes mesh and collider outlines
    /// coincide by construction.
    pub fn cleaned_contours(&self) -> Vec<Vec<Vec2>> {
        let mut all: Vec<Vec2> = self
            .contours
            .iter()
            .flat_map(|c| c.iter().copied())
            .collect();
        let eps = if all.is_empty() {
            1e-6
        } else {
            let diag = contour_diag(&all).max(1.0);
            diag * 1e-9
        };
        all.clear();
        self.contours
            .iter()
            .map(|c| clean_contour(c, eps))
            .filter(|c| !c.is_empty())
            .collect()
    }

    /// Validate: non-empty, every contour finite with ≥ 3 cleaned
    /// points and non-zero area, no contour crossing another or
    /// itself. Hole/outside relations are *not* checked here (a hole
    /// outside its outer is caught by containment classification at
    /// triangulation time and reported there).
    pub fn validate(&self) -> Result<(), GeometryError> {
        let cleaned = self.cleaned_contours();
        if cleaned.is_empty() {
            return Err(GeometryError::Empty);
        }
        for pts in &self.contours {
            if pts.iter().any(|p| !vfinite(*p)) {
                return Err(GeometryError::NonFinite);
            }
        }
        for pts in &cleaned {
            if pts.len() < 3 {
                return Err(GeometryError::Degenerate(format!(
                    "contour has {} distinct point(s), needs at least 3",
                    pts.len()
                )));
            }
            if winding_of(pts) == Winding::Degenerate {
                return Err(GeometryError::Degenerate(
                    "contour has zero area (all points collinear or coincident)".to_string(),
                ));
            }
        }
        if contours_self_intersect(&cleaned) {
            return Err(GeometryError::SelfIntersecting);
        }
        Ok(())
    }

    /// True when any contour crosses itself or another contour.
    /// Unlike [`Silhouette::validate`] this does not clean or reject
    /// degenerate contours — it answers the raw geometric question.
    pub fn is_self_intersecting(&self) -> bool {
        contours_self_intersect(&self.cleaned_contours())
    }

    /// Containment depth of contour `idx` (how many *other* contours
    /// strictly contain its first vertex): 0 = outer, 1 = hole, 2 =
    /// island inside a hole, … Even depths are outers.
    fn contour_depths(cleaned: &[Vec<Vec2>]) -> Vec<usize> {
        cleaned
            .iter()
            .enumerate()
            .map(|(i, pts)| {
                let probe = pts[0];
                cleaned
                    .iter()
                    .enumerate()
                    .filter(|(j, other)| *j != i && contour_contains_point(other, probe))
                    .count()
            })
            .collect()
    }

    /// Canonical winding: outer contours CCW, hole contours CW (and,
    /// recursively, islands in holes CCW). Contour order and point
    /// sequences otherwise preserved. Degenerate contours pass through
    /// unchanged (validation rejects them separately).
    pub fn normalized(&self) -> Self {
        let cleaned = self.cleaned_contours();
        let depths = Self::contour_depths(&cleaned);
        let contours = cleaned
            .iter()
            .enumerate()
            .map(|(i, pts)| {
                let want = if depths[i] % 2 == 0 {
                    Winding::Ccw
                } else {
                    Winding::Cw
                };
                normalize_winding(pts, want)
            })
            .collect();
        Self {
            contours,
            fill_rule: self.fill_rule,
        }
    }

    /// Absolute filled area: outers minus holes (by containment depth).
    /// Degenerate contours contribute 0 (validate first for strictness).
    pub fn area(&self) -> f32 {
        let cleaned = self.cleaned_contours();
        let depths = Self::contour_depths(&cleaned);
        cleaned
            .iter()
            .enumerate()
            .map(|(i, pts)| {
                let a = signed_area(pts).abs();
                if depths[i] % 2 == 0 { a } else { -a }
            })
            .sum::<f32>()
            .max(0.0)
    }

    /// Total perimeter over all contours.
    pub fn perimeter(&self) -> f32 {
        self.cleaned_contours()
            .iter()
            .map(|pts| {
                (0..pts.len())
                    .map(|i| vlen(vsub(pts[(i + 1) % pts.len()], pts[i])))
                    .sum::<f32>()
            })
            .sum()
    }

    /// Axis-aligned bounds over all contours, or `None` when empty.
    pub fn bounds(&self) -> Option<Bounds> {
        let mut min: Option<Vec2> = None;
        let mut max: Option<Vec2> = None;
        for c in &self.contours {
            for p in c {
                min = Some(match min {
                    None => *p,
                    Some(m) => Vec2::new(m.x.min(p.x), m.y.min(p.y)),
                });
                max = Some(match max {
                    None => *p,
                    Some(m) => Vec2::new(m.x.max(p.x), m.y.max(p.y)),
                });
            }
        }
        match (min, max) {
            (Some(min), Some(max)) => Some(Bounds { min, max }),
            _ => None,
        }
    }

    /// Even-odd containment across all contours: inside an outer and
    /// outside every hole. Points on an edge count as inside.
    pub fn contains_point(&self, p: Vec2) -> bool {
        let cleaned = self.cleaned_contours();
        cleaned
            .iter()
            .filter(|c| contour_contains_point(c, p))
            .count()
            % 2
            == 1
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Affine transforms
// ─────────────────────────────────────────────────────────────────────────

/// 2D affine transform, row-major `[a c e; b d f]`:
/// `x' = a·x + c·y + e`, `y' = b·x + d·y + f`. Space-agnostic like the
/// rest of this module — the caller declares which C01 spaces it maps
/// between (typically Local → World via
/// [`Affine2D::from_placement`]).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Affine2D {
    /// `a` — x from x.
    pub a: f32,
    /// `b` — y from x.
    pub b: f32,
    /// `c` — x from y.
    pub c: f32,
    /// `d` — y from y.
    pub d: f32,
    /// `e` — x translation.
    pub e: f32,
    /// `f` — y translation.
    pub f: f32,
}

impl Default for Affine2D {
    fn default() -> Self {
        Self::identity()
    }
}

impl Affine2D {
    /// Identity transform.
    pub fn identity() -> Self {
        Self {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            e: 0.0,
            f: 0.0,
        }
    }

    /// Pure translation.
    pub fn translation(t: Vec2) -> Self {
        Self {
            e: t.x,
            f: t.y,
            ..Self::identity()
        }
    }

    /// Pure per-axis scale about the origin (negative components
    /// mirror and flip winding — normalization downstream handles it).
    pub fn scale(s: Vec2) -> Self {
        Self {
            a: s.x,
            d: s.y,
            ..Self::identity()
        }
    }

    /// Rotation about the origin, counter-clockwise in y-up space.
    pub fn rotation_rad(theta: f32) -> Self {
        let (s, c) = crate::det_math::sin_cos(theta);
        Self {
            a: c,
            b: s,
            c: -s,
            d: c,
            e: 0.0,
            f: 0.0,
        }
    }

    /// Rotation about `center` (translate–rotate–translate):
    /// `T(center) ∘ R(θ) ∘ T(−center)`.
    pub fn rotation_about(center: Vec2, theta: f32) -> Self {
        Self::translation(center)
            .compose(&Self::rotation_rad(theta))
            .compose(&Self::translation(vmul(center, -1.0)))
    }

    /// The C01 [`Placement`](crate::composition::Placement) affine
    /// (Local → World): `p' = T + R(θ)·S·p`, matrix-identical to
    /// `Placement::to_world`. Reuse, not duplication: geometry placed
    /// through this transform lands exactly where the composition
    /// contract puts the corresponding points.
    pub fn from_placement(p: &crate::composition::Placement) -> Self {
        let (s, c) = crate::det_math::sin_cos(p.rotation_rad);
        Self {
            a: c * p.scale.x,
            b: s * p.scale.x,
            c: -s * p.scale.y,
            d: c * p.scale.y,
            e: p.translation.x,
            f: p.translation.y,
        }
    }

    /// Composition: `self ∘ other` — applying the result applies
    /// `other` first, then `self`.
    pub fn compose(&self, other: &Self) -> Self {
        Self {
            a: self.a * other.a + self.c * other.b,
            b: self.b * other.a + self.d * other.b,
            c: self.a * other.c + self.c * other.d,
            d: self.b * other.c + self.d * other.d,
            e: self.a * other.e + self.c * other.f + self.e,
            f: self.b * other.e + self.d * other.f + self.f,
        }
    }

    /// Alias-style chaining helper: `self.then(next)` = `next ∘ self`
    /// (apply `self` first). Reads left-to-right at call sites.
    pub fn then(&self, next: &Self) -> Self {
        next.compose(self)
    }

    /// Determinant of the linear part; its sign is the winding flip
    /// indicator (negative mirrors).
    pub fn determinant(&self) -> f32 {
        self.a * self.d - self.b * self.c
    }

    /// Inverse transform. Fails with [`GeometryError::Degenerate`]
    /// when the linear part is singular or non-finite.
    pub fn inverse(&self) -> Result<Self, GeometryError> {
        let det = self.determinant();
        if !det.is_finite() || det == 0.0 {
            return Err(GeometryError::Degenerate(format!(
                "non-invertible affine transform (determinant {det})"
            )));
        }
        let a = self.d / det;
        let b = -self.b / det;
        let c = -self.c / det;
        let d = self.a / det;
        Ok(Self {
            a,
            b,
            c,
            d,
            e: -(a * self.e + c * self.f),
            f: -(b * self.e + d * self.f),
        })
    }

    /// Apply to one point.
    pub fn apply(&self, p: Vec2) -> Vec2 {
        Vec2::new(
            self.a * p.x + self.c * p.y + self.e,
            self.b * p.x + self.d * p.y + self.f,
        )
    }

    /// Apply to every point of a path (new path; commands preserved,
    /// Bézier control points transformed like endpoints — exact under
    /// affine maps).
    pub fn apply_to_path(&self, path: &Path2D) -> Path2D {
        let x = |p: Vec2| self.apply(p);
        Path2D {
            commands: path
                .commands
                .iter()
                .map(|c| match *c {
                    PathCommand::MoveTo(p) => PathCommand::MoveTo(x(p)),
                    PathCommand::LineTo(p) => PathCommand::LineTo(x(p)),
                    PathCommand::QuadTo { control, end } => PathCommand::QuadTo {
                        control: x(control),
                        end: x(end),
                    },
                    PathCommand::CubicTo { c1, c2, end } => PathCommand::CubicTo {
                        c1: x(c1),
                        c2: x(c2),
                        end: x(end),
                    },
                    PathCommand::Close => PathCommand::Close,
                })
                .collect(),
        }
    }

    /// Apply to every contour of a silhouette (new silhouette; fill
    /// rule preserved). Mirroring transforms flip winding — call
    /// [`Silhouette::normalized`] afterwards when canonical winding
    /// matters (colliders normalize internally).
    pub fn apply_to_silhouette(&self, sil: &Silhouette) -> Silhouette {
        Silhouette {
            contours: sil
                .contours
                .iter()
                .map(|c| c.iter().map(|p| self.apply(*p)).collect())
                .collect(),
            fill_rule: sil.fill_rule,
        }
    }

    /// Apply to every vertex of a [`MeshGeometry`].
    pub fn apply_to_mesh(&self, mesh: &MeshGeometry) -> MeshGeometry {
        MeshGeometry {
            vertices: mesh.vertices.iter().map(|p| self.apply(*p)).collect(),
            indices: mesh.indices.clone(),
        }
    }
}

impl Path2D {
    /// This path mapped Local → World through a C01 `Placement`
    /// (geometry points read as [`LocalPoint`]s — y-up pivot-relative
    /// pixels — and land as world-space points). Exactly
    /// `Affine2D::from_placement(p).apply_to_path(self)`.
    pub fn transformed_by_placement(&self, p: &crate::composition::Placement) -> Self {
        Affine2D::from_placement(p).apply_to_path(self)
    }
}

impl Silhouette {
    /// This silhouette mapped Local → World through a C01 `Placement`
    /// (see [`Path2D::transformed_by_placement`]).
    pub fn transformed_by_placement(&self, p: &crate::composition::Placement) -> Self {
        Affine2D::from_placement(p).apply_to_silhouette(self)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Triangulation → MeshGeometry
// ─────────────────────────────────────────────────────────────────────────

/// Triangle mesh (the C06/C07 render form): silhouette points as
/// vertices plus `u32` triangle indices. Triangle orientation follows
/// the normalized (CCW) source contours.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MeshGeometry {
    /// Vertex positions (silhouette contour points, in contour order).
    pub vertices: Vec<Vec2>,
    /// Triangle indices, 3 per triangle.
    pub indices: Vec<u32>,
}

impl MeshGeometry {
    /// True when there are no triangles.
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// Sum of triangle areas (absolute). For a triangulated silhouette
    /// this equals [`Silhouette::area`] up to float rounding — the
    /// fixture suite asserts exactly that.
    pub fn area(&self) -> f32 {
        let mut sum = 0.0f32;
        for tri in self.indices.chunks_exact(3) {
            let (a, b, c) = (
                self.vertices[tri[0] as usize],
                self.vertices[tri[1] as usize],
                self.vertices[tri[2] as usize],
            );
            sum += vcross(vsub(b, a), vsub(c, a)).abs() * 0.5;
        }
        sum
    }

    /// Bounds over all vertices, or `None` when empty.
    pub fn bounds(&self) -> Option<Bounds> {
        Silhouette::single(self.vertices.clone(), FillRule::NonZero).bounds()
    }
}

fn point_strictly_in_triangle(p: Vec2, a: Vec2, b: Vec2, c: Vec2, eps: f32) -> bool {
    // CCW triangle (a,b,c): inside/on-boundary ⇔ all crosses ≥ −eps.
    let c1 = vcross(vsub(b, a), vsub(p, a));
    let c2 = vcross(vsub(c, b), vsub(p, b));
    let c3 = vcross(vsub(a, c), vsub(p, c));
    c1 >= -eps && c2 >= -eps && c3 >= -eps
}

/// Ear-clipping triangulation of a CCW ring of vertex indices
/// (weakly simple rings with duplicated bridge vertices are accepted;
/// see hole bridging in [`Silhouette::triangulate`]). Fails explicitly
/// instead of emitting garbage when no ear exists.
fn ear_clip(ring: &[u32], vertices: &[Vec2], eps: f32) -> Result<Vec<u32>, GeometryError> {
    if ring.len() < 3 {
        return Err(GeometryError::Degenerate(
            "ring has fewer than 3 vertices".to_string(),
        ));
    }
    let mut ring: Vec<u32> = ring.to_vec();
    let mut out: Vec<u32> = Vec::with_capacity((ring.len() - 2) * 3);
    let mut guard = ring.len() * ring.len() + 4;
    while ring.len() > 3 {
        guard -= 1;
        if guard == 0 {
            return Err(GeometryError::Degenerate(
                "ear clipping made no progress (possible self-touching ring)".to_string(),
            ));
        }
        let n = ring.len();
        let mut found: Option<usize> = None;
        for i in 0..n {
            let prev = vertices[ring[(i + n - 1) % n] as usize];
            let cur = vertices[ring[i] as usize];
            let next = vertices[ring[(i + 1) % n] as usize];
            // Convexity (CCW ring): left turn required.
            if vcross(vsub(cur, prev), vsub(next, cur)) <= eps {
                continue;
            }
            // No other ring vertex inside the ear triangle. Vertices
            // sharing an id with the ear corners are duplicates of the
            // corners themselves (hole bridges), never blockers.
            let (pid, cid, nid) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
            let mut ear = true;
            for j in 0..n {
                if j == i || j == (i + n - 1) % n || j == (i + 1) % n {
                    continue;
                }
                if ring[j] == pid || ring[j] == cid || ring[j] == nid {
                    continue;
                }
                if point_strictly_in_triangle(vertices[ring[j] as usize], prev, cur, next, eps) {
                    ear = false;
                    break;
                }
            }
            if ear {
                found = Some(i);
                break;
            }
        }
        let i = match found {
            Some(i) => i,
            None => {
                return Err(GeometryError::Degenerate(
                    "ear clipping found no ear (ring is not a simple polygon)".to_string(),
                ));
            }
        };
        let n = ring.len();
        out.push(ring[(i + n - 1) % n]);
        out.push(ring[i]);
        out.push(ring[(i + 1) % n]);
        ring.remove(i);
    }
    out.extend_from_slice(&ring);
    Ok(out)
}

/// Proper (interior) crossing test for bridge visibility: touching at
/// shared endpoints is allowed, passing through an edge interior is not.
fn segments_properly_cross(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let o1 = vcross(vsub(b, a), vsub(c, a));
    let o2 = vcross(vsub(b, a), vsub(d, a));
    let o3 = vcross(vsub(d, c), vsub(a, c));
    let o4 = vcross(vsub(d, c), vsub(b, c));
    o1 * o2 < 0.0 && o3 * o4 < 0.0
}

impl Silhouette {
    /// Triangulate into a [`MeshGeometry`]. Validates first (same
    /// explicit errors as [`Silhouette::validate`]), normalizes winding
    /// by containment depth, bridges holes into their outer contour and
    /// ear-clips each outer. Vertices are exactly the cleaned contour
    /// points (outers CCW, holes CW), so the mesh outline and the
    /// collider outline derived from the same silhouette coincide by
    /// construction.
    pub fn triangulate(&self) -> Result<MeshGeometry, GeometryError> {
        self.validate()?;
        let cleaned = self.cleaned_contours();
        let depths = Self::contour_depths(&cleaned);
        // Normalized contours (outer CCW / hole CW) in cleaned order.
        let contours: Vec<Vec<Vec2>> = cleaned
            .iter()
            .enumerate()
            .map(|(i, pts)| {
                normalize_winding(
                    pts,
                    if depths[i] % 2 == 0 {
                        Winding::Ccw
                    } else {
                        Winding::Cw
                    },
                )
            })
            .collect();
        // Global vertex table + per-contour index ranges.
        let mut vertices: Vec<Vec2> = Vec::new();
        let mut ranges: Vec<(usize, usize)> = Vec::with_capacity(contours.len());
        for pts in &contours {
            let start = vertices.len();
            vertices.extend_from_slice(pts);
            ranges.push((start, vertices.len()));
        }
        if vertices.len() > u32::MAX as usize {
            return Err(GeometryError::UnsupportedTopology(
                "vertex count exceeds u32 indexing".to_string(),
            ));
        }
        let diag = contour_diag(&vertices).max(1.0);
        let eps = diag * diag * 1e-12;
        let idx = |ci: usize, k: usize| -> u32 { (ranges[ci].0 + k) as u32 };

        // Assign each hole to its parent outer: among even-depth
        // contours containing it, the deepest, then the smallest.
        let outers: Vec<usize> = (0..contours.len())
            .filter(|&i| depths[i] % 2 == 0)
            .collect();
        let mut holes_of: Vec<Vec<usize>> = vec![Vec::new(); contours.len()];
        for h in 0..contours.len() {
            if depths[h] % 2 == 0 {
                continue;
            }
            let probe = contours[h][0];
            let mut parent: Option<usize> = None;
            for &o in &outers {
                if contour_contains_point(&contours[o], probe) {
                    let better = match parent {
                        None => true,
                        Some(p) => {
                            depths[o] > depths[p]
                                || (depths[o] == depths[p]
                                    && signed_area(&contours[o]).abs()
                                        < signed_area(&contours[p]).abs())
                        }
                    };
                    if better {
                        parent = Some(o);
                    }
                }
            }
            match parent {
                Some(p) => holes_of[p].push(h),
                None => {
                    return Err(GeometryError::UnsupportedTopology(format!(
                        "hole contour {h} is not inside any outer contour"
                    )));
                }
            }
        }

        let mut indices: Vec<u32> = Vec::new();
        for &o in &outers {
            let mut ring: Vec<u32> = (0..contours[o].len()).map(|k| idx(o, k)).collect();
            // Obstacle edges for bridge visibility: outer + all holes
            // of this outer (original contours) + accepted bridges.
            let mut obstacles: Vec<(Vec2, Vec2)> = Vec::new();
            let collect_edges = |ci: usize, obstacles: &mut Vec<(Vec2, Vec2)>| {
                let pts = &contours[ci];
                for i in 0..pts.len() {
                    obstacles.push((pts[i], pts[(i + 1) % pts.len()]));
                }
            };
            collect_edges(o, &mut obstacles);
            for &h in &holes_of[o] {
                collect_edges(h, &mut obstacles);
            }
            for &h in &holes_of[o] {
                let hole_pts = &contours[h];
                // Rightmost hole vertex (max x, then max y) starts the bridge.
                let mut hp_local = 0usize;
                for k in 1..hole_pts.len() {
                    if hole_pts[k].x > hole_pts[hp_local].x
                        || (hole_pts[k].x == hole_pts[hp_local].x
                            && hole_pts[k].y > hole_pts[hp_local].y)
                    {
                        hp_local = k;
                    }
                }
                let hp = hole_pts[hp_local];
                // Nearest visible ring vertex: bridge segment must not
                // properly cross any obstacle edge and its midpoint
                // must lie in the filled region (inside outer, outside
                // every hole of this outer).
                let mut candidates: Vec<usize> = (0..ring.len()).collect();
                candidates.sort_by(|&a, &b| {
                    let da = vlen(vsub(vertices[ring[a] as usize], hp));
                    let db = vlen(vsub(vertices[ring[b] as usize], hp));
                    da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                });
                let mut target_pos: Option<usize> = None;
                for &pos in &candidates {
                    let cand = vertices[ring[pos] as usize];
                    if vlen(vsub(cand, hp)) <= eps.sqrt() {
                        continue;
                    }
                    // Proper crossing excludes edges incident to hp/cand
                    // automatically (a zero orientation kills strictness).
                    let blocked = obstacles
                        .iter()
                        .any(|&(e1, e2)| segments_properly_cross(hp, cand, e1, e2));
                    if blocked {
                        continue;
                    }
                    let mid = vmul(vadd(hp, cand), 0.5);
                    let in_region = contour_contains_point(&contours[o], mid)
                        && holes_of[o]
                            .iter()
                            .all(|&hh| !contour_contains_point(&contours[hh], mid));
                    if in_region {
                        target_pos = Some(pos);
                        break;
                    }
                }
                let pos = target_pos.ok_or_else(|| {
                    GeometryError::UnsupportedTopology(format!(
                        "hole contour {h} cannot be bridged into outer contour {o}"
                    ))
                })?;
                let target = ring[pos];
                let hp_global = idx(h, hp_local);
                obstacles.push((hp, vertices[target as usize]));
                // Splice: [.., target, hole…(CW from hp), hp, target, ..]
                let hole_ring: Vec<u32> = (0..hole_pts.len())
                    .map(|k| idx(h, (hp_local + k) % hole_pts.len()))
                    .collect();
                let mut merged: Vec<u32> = Vec::with_capacity(ring.len() + hole_ring.len() + 2);
                merged.extend_from_slice(&ring[..=pos]);
                merged.extend_from_slice(&hole_ring);
                merged.push(hp_global);
                merged.push(target);
                merged.extend_from_slice(&ring[pos + 1..]);
                ring = merged;
            }
            let tris = ear_clip(&ring, &vertices, eps)?;
            indices.extend_from_slice(&tris);
        }
        Ok(MeshGeometry { vertices, indices })
    }
}

impl Path2D {
    /// Flatten at `tolerance` and triangulate (see
    /// [`Silhouette::triangulate`]).
    pub fn triangulate(&self, tolerance: f32) -> Result<MeshGeometry, GeometryError> {
        Silhouette::from_path(self, tolerance)?.triangulate()
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Collider polygons (C17 contract)
// ─────────────────────────────────────────────────────────────────────────

/// Simple collider polygon: CCW winding (y-up), no duplicated closing
/// point, exactly the cleaned contour points of its source silhouette
/// — the same outline the render mesh triangulates from. Whether the
/// polygon is convex, and any decomposition/simplification of concave
/// outlines, is C17's layer (not defined here).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColliderPolygon {
    /// Contour points, CCW, no duplicated closing point.
    pub points: Vec<Vec2>,
}

impl ColliderPolygon {
    /// Signed area (positive by construction for valid colliders).
    pub fn signed_area(&self) -> f32 {
        signed_area(&self.points)
    }

    /// Absolute area.
    pub fn area(&self) -> f32 {
        self.signed_area().abs()
    }

    /// Perimeter.
    pub fn perimeter(&self) -> f32 {
        if self.points.len() < 2 {
            return 0.0;
        }
        (0..self.points.len())
            .map(|i| {
                vlen(vsub(
                    self.points[(i + 1) % self.points.len()],
                    self.points[i],
                ))
            })
            .sum()
    }

    /// Bounds, or `None` when empty.
    pub fn bounds(&self) -> Option<Bounds> {
        Silhouette::single(self.points.clone(), FillRule::NonZero).bounds()
    }

    /// Even-odd containment (on-edge counts as inside).
    pub fn contains_point(&self, p: Vec2) -> bool {
        contour_contains_point(&self.points, p)
    }
}

impl Silhouette {
    /// One collider polygon per outer contour (CCW normalized).
    /// Rejects holed silhouettes explicitly: a hole cannot be dropped
    /// silently, and a single simple polygon cannot represent it —
    /// C17 receives hole-free outers or a loud error, never a guess.
    pub fn to_collider_polygons(&self) -> Result<Vec<ColliderPolygon>, GeometryError> {
        self.validate()?;
        let cleaned = self.cleaned_contours();
        let depths = Self::contour_depths(&cleaned);
        if depths.iter().any(|&d| d % 2 == 1) {
            return Err(GeometryError::UnsupportedTopology(
                "silhouette has holes; a single collider polygon per outer cannot represent them (C17 decomposition needed)"
                    .to_string(),
            ));
        }
        Ok(cleaned
            .iter()
            .map(|pts| ColliderPolygon {
                points: normalize_winding(pts, Winding::Ccw),
            })
            .collect())
    }

    /// The single collider polygon of a one-outer, hole-free
    /// silhouette (the common sprite/collider authoring shape).
    pub fn to_collider_polygon(&self) -> Result<ColliderPolygon, GeometryError> {
        let polys = self.to_collider_polygons()?;
        if polys.len() == 1 {
            Ok(polys.into_iter().next().unwrap())
        } else {
            Err(GeometryError::UnsupportedTopology(format!(
                "expected exactly one outer contour, found {}",
                polys.len()
            )))
        }
    }
}

impl Path2D {
    /// Flatten at `tolerance` and derive the single collider polygon
    /// (see [`Silhouette::to_collider_polygon`]).
    pub fn to_collider_polygon(&self, tolerance: f32) -> Result<ColliderPolygon, GeometryError> {
        Silhouette::from_path(self, tolerance)?.to_collider_polygon()
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Stroke → silhouette
// ─────────────────────────────────────────────────────────────────────────

/// End treatment of an open stroked subpath.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrokeCap {
    /// Flat cut at the endpoint (perpendicular to the direction).
    Butt,
    /// Extended half-width beyond the endpoint, flat cut.
    Square,
    /// Semicircular cap of radius = half-width.
    Round,
}

/// Corner treatment of a stroked subpath join (outer side only; the
/// inner side always trims to the offset-line intersection).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrokeJoin {
    /// Sharp miter point, falling back to bevel past the miter limit.
    Miter,
    /// Flat bevel between the two offset points.
    Bevel,
    /// Arc of radius = half-width around the vertex.
    Round,
}

/// Stroke expansion parameters. `width` is the full stroke width in
/// path units; `miter_limit` is the ratio bound `|miter − vertex| /
/// (width/2)` beyond which a miter join degrades to bevel.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StrokeOptions {
    /// Full stroke width (finite, > 0).
    pub width: f32,
    /// End treatment for open subpaths.
    pub cap: StrokeCap,
    /// Join treatment at interior vertices.
    pub join: StrokeJoin,
    /// Miter length limit as a ratio of the half-width (≥ 0; 0 always
    /// bevels). Ignored for bevel/round joins.
    pub miter_limit: f32,
}

impl StrokeOptions {
    /// Options with the given width, butt caps, miter joins and the
    /// customary miter limit of 4.0.
    pub fn new(width: f32) -> Self {
        Self {
            width,
            cap: StrokeCap::Butt,
            join: StrokeJoin::Miter,
            miter_limit: 4.0,
        }
    }

    fn validate(&self) -> Result<(), GeometryError> {
        if !self.width.is_finite() || self.width <= 0.0 {
            return Err(GeometryError::InvalidStroke(format!(
                "width must be finite and positive, got {}",
                self.width
            )));
        }
        if !self.miter_limit.is_finite() || self.miter_limit < 0.0 {
            return Err(GeometryError::InvalidStroke(format!(
                "miter_limit must be finite and non-negative, got {}",
                self.miter_limit
            )));
        }
        Ok(())
    }
}

impl Default for StrokeOptions {
    fn default() -> Self {
        Self::new(1.0)
    }
}

fn left_normal(d: Vec2) -> Vec2 {
    Vec2::new(-d.y, d.x)
}

fn offset_line_intersection(
    v: Vec2,
    d1: Vec2,
    n1: Vec2,
    d2: Vec2,
    n2: Vec2,
    h: f32,
) -> Option<Vec2> {
    let p1 = vadd(v, vmul(n1, h));
    let p2 = vadd(v, vmul(n2, h));
    let denom = vcross(d1, d2);
    if denom.abs() <= 1e-12 {
        return None;
    }
    let t = vcross(vsub(p2, p1), d2) / denom;
    Some(vadd(p1, vmul(d1, t)))
}

fn arc_points(center: Vec2, radius: f32, a0: f32, sweep: f32) -> Vec<Vec2> {
    let steps = ((sweep.abs() / (std::f32::consts::FRAC_PI_8)).ceil() as u32).max(1);
    (0..=steps)
        .map(|k| {
            let a = a0 + sweep * (k as f32 / steps as f32);
            Vec2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
        })
        .collect()
}

/// Join points for one vertex on one side (`side` +1 = left of travel,
/// −1 = right), in forward-walk order (incoming offset → outgoing
/// offset, rotating with the turn).
fn stroke_join_points(
    v: Vec2,
    d_in: Vec2,
    d_out: Vec2,
    side: f32,
    h: f32,
    opts: &StrokeOptions,
) -> Vec<Vec2> {
    let n1 = vmul(left_normal(d_in), side);
    let n2 = vmul(left_normal(d_out), side);
    let turn = vcross(d_in, d_out);
    let outer = (turn > 1e-12 && side < 0.0) || (turn < -1e-12 && side > 0.0);
    if !outer {
        // Inner side (or straight-through): single trim point.
        return match offset_line_intersection(v, d_in, n1, d_out, n2, h) {
            Some(p) => vec![p],
            None => vec![vadd(v, vmul(n1, h))],
        };
    }
    match opts.join {
        StrokeJoin::Bevel => vec![vadd(v, vmul(n1, h)), vadd(v, vmul(n2, h))],
        StrokeJoin::Round => {
            let a1 = n1.y.atan2(n1.x);
            // Signed sweep in the turn direction from n1 to n2.
            let mut sweep = n2.y.atan2(n2.x) - a1;
            while sweep > std::f32::consts::PI {
                sweep -= std::f32::consts::TAU;
            }
            while sweep < -std::f32::consts::PI {
                sweep += std::f32::consts::TAU;
            }
            if turn < 0.0 && sweep > 0.0 {
                sweep -= std::f32::consts::TAU;
            } else if turn > 0.0 && sweep < 0.0 {
                sweep += std::f32::consts::TAU;
            }
            arc_points(v, h, a1, sweep)
        }
        StrokeJoin::Miter => match offset_line_intersection(v, d_in, n1, d_out, n2, h) {
            Some(p) if vlen(vsub(p, v)) <= opts.miter_limit * h => vec![p],
            _ => vec![vadd(v, vmul(n1, h)), vadd(v, vmul(n2, h))],
        },
    }
}

/// One side's outline points for a (possibly closed) polyline.
/// `side` +1 walks the left offsets in vertex order; −1 the right.
fn stroke_side_outline(
    pts: &[Vec2],
    dirs: &[Vec2],
    closed: bool,
    side: f32,
    h: f32,
    opts: &StrokeOptions,
) -> Vec<Vec2> {
    let n = pts.len();
    let idxs: Vec<usize> = (0..n).collect();
    let mut out: Vec<Vec2> = Vec::new();
    for &i in &idxs {
        if !closed && (i == 0 || i == n - 1) {
            let d = if i == 0 { dirs[0] } else { dirs[n - 2] };
            out.push(vadd(pts[i], vmul(vmul(left_normal(d), side), h)));
            continue;
        }
        // Open polylines have pts.len()-1 dirs (endpoints handled above,
        // so interior vertices never wrap); closed ones have pts.len().
        let d_in = dirs[(i + dirs.len() - 1) % dirs.len()];
        let d_out = dirs[i % dirs.len()];
        out.extend(stroke_join_points(pts[i], d_in, d_out, side, h, opts));
    }
    out
}

fn clean_polyline(points: &[Vec2], closed: bool) -> Vec<Vec2> {
    if points.is_empty() {
        return Vec::new();
    }
    let diag = contour_diag(points).max(1.0);
    let eps = diag * 1e-9;
    let mut out: Vec<Vec2> = Vec::with_capacity(points.len());
    for &p in points {
        match out.last() {
            Some(&last) if vlen(vsub(p, last)) <= eps => {}
            _ => out.push(p),
        }
    }
    if closed && out.len() > 1 {
        if let (Some(f), Some(l)) = (out.first(), out.last()) {
            if vlen(vsub(*f, *l)) <= eps {
                out.pop();
            }
        }
    }
    out
}

/// Stroke one polyline to outline contour(s): one contour for an open
/// polyline, a ring (outer + hole contours, winding normalized by
/// depth downstream) for a closed one. The result is validated as a
/// silhouette — outlines that self-intersect (turn radii tighter than
/// the half-width) fail with [`GeometryError::SelfIntersecting`]
/// instead of silently returning a broken ring.
pub fn stroke_polyline(
    points: &[Vec2],
    closed: bool,
    opts: &StrokeOptions,
) -> Result<Silhouette, GeometryError> {
    opts.validate()?;
    if points.iter().any(|p| !vfinite(*p)) {
        return Err(GeometryError::NonFinite);
    }
    let pts = clean_polyline(points, closed);
    let need = if closed { 3 } else { 2 };
    if pts.len() < need {
        return Err(GeometryError::Degenerate(format!(
            "stroke needs at least {need} distinct points ({}), got {}",
            if closed { "closed" } else { "open" },
            pts.len()
        )));
    }
    let h = opts.width * 0.5;
    let seg_count = if closed { pts.len() } else { pts.len() - 1 };
    let mut dirs: Vec<Vec2> = Vec::with_capacity(seg_count);
    for i in 0..seg_count {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        dirs.push(vunit(vsub(b, a)));
    }
    let left = stroke_side_outline(&pts, &dirs, closed, 1.0, h, opts);
    let right_rev = stroke_side_outline(&pts, &dirs, closed, -1.0, h, opts);
    let contours: Vec<Vec<Vec2>> = if closed {
        vec![left, right_rev]
    } else {
        // Outline walk: left start→end, end cap, right end→start, start cap.
        let n = pts.len();
        let d_first = dirs[0];
        let d_last = dirs[n - 2];
        let left_first = left[0];
        let left_last = *left.last().unwrap();
        let right_first = right_rev[0];
        let right_last = *right_rev.last().unwrap();
        let mut outline: Vec<Vec2> = Vec::new();
        outline.extend_from_slice(&left);
        // End cap: left_last → right_last around the path end.
        match opts.cap {
            StrokeCap::Butt => {}
            StrokeCap::Square => {
                outline.push(vadd(left_last, vmul(d_last, h)));
                outline.push(vadd(right_last, vmul(d_last, h)));
            }
            StrokeCap::Round => {
                let a_left = left_normal(d_last).y.atan2(left_normal(d_last).x);
                let arc = arc_points(pts[n - 1], h, a_left, -std::f32::consts::PI);
                // arc[0] == left_last, arc[last] == right_last: emit interiors.
                outline.extend_from_slice(&arc[1..arc.len() - 1]);
            }
        }
        outline.extend(right_rev.iter().rev().copied());
        // Start cap: right_first → left_first around the path start.
        match opts.cap {
            StrokeCap::Butt => {}
            StrokeCap::Square => {
                outline.push(vadd(right_first, vmul(d_first, -h)));
                outline.push(vadd(left_first, vmul(d_first, -h)));
            }
            StrokeCap::Round => {
                let a_right = vmul(left_normal(d_first), -1.0);
                let a0 = a_right.y.atan2(a_right.x);
                let arc = arc_points(pts[0], h, a0, -std::f32::consts::PI);
                outline.extend_from_slice(&arc[1..arc.len() - 1]);
            }
        }
        vec![outline]
    };
    let sil = Silhouette {
        contours,
        fill_rule: FillRule::NonZero,
    };
    sil.validate()?;
    Ok(sil)
}

impl Path2D {
    /// Stroke every subpath (flattened at `tolerance`) into one outline
    /// silhouette. Open subpaths get caps, closed subpaths become rings.
    /// Self-crossing stroke outlines are rejected explicitly (see
    /// [`stroke_polyline`]).
    pub fn stroke_silhouette(
        &self,
        tolerance: f32,
        opts: &StrokeOptions,
    ) -> Result<Silhouette, GeometryError> {
        opts.validate()?;
        let subs = self.flatten(tolerance)?;
        if subs.is_empty() {
            return Err(GeometryError::Empty);
        }
        let mut contours: Vec<Vec<Vec2>> = Vec::new();
        for sub in &subs {
            let sil = stroke_polyline(&sub.points, sub.closed, opts)?;
            contours.extend(sil.contours);
        }
        let sil = Silhouette {
            contours,
            fill_rule: FillRule::NonZero,
        };
        sil.validate()?;
        Ok(sil)
    }
}
