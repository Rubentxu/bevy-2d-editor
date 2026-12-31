//! TASK-223 (composable-studio C17) acceptance fixtures: PhysicsEditor
//! geometry and authoring.
//!
//! Covers AC1 (valid contours with holes and degenerates; stable
//! silhouette-independent collider; contact/filter tests at the
//! sensor level — body dynamics are NOT_RUN pending the C23 backend
//! decision, see the `physics` module evaluation) and the shared
//! contract half of AC2 (pure serde types + the
//! `SetPhysicsStudioState` document command). TASK-772 adds the
//! vertex-move operation and the studio overlay used by the
//! Colisiones GUI/CLI surfaces.
//!
//! TASK-773 adds the baked-contour contact tape fixtures (AC1
//! same-tick contour contrast on a concave L, AC2 tape vs
//! `find_contacts` + filter gating, AC3 destination blocking).
//!
//! Run: `CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-model --test physics_authoring`

use editor_model::document::Vec2;
use editor_model::geometry::{
    ColliderPolygon, FillRule, GeometryError, Path2D, Silhouette, signed_area,
};
use editor_model::ids::StableId;
use editor_model::physics::{
    AlphaImage, AuthoredCollider, BakeOptions, BakedContactProbe, ColliderRole, ColliderSource,
    CollisionFilter, CompatibilityVerdict, ContactDestination, ContactKind, LAYER_ALL, LAYER_ENEMY,
    LAYER_HITBOX, LAYER_HURTBOX, LAYER_PLAYER, LAYER_SENSOR, LAYER_WORLD, PhysicsError,
    PhysicsMaterial, PhysicsStudioState, TraceOptions, assess_contact_destination, capsule_polygon,
    circle_polygon, contact_between, convex_decompose, convex_decompose_polygon, find_contacts,
    is_convex, polygons_overlap, run_baked_contact_tape, simplify_polyline, simplify_silhouette,
    trace_alpha,
};

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

fn approx(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

/// Build an alpha image from a predicate over (col, row-from-top).
fn alpha_where(w: u32, h: u32, f: impl Fn(u32, u32) -> bool) -> AlphaImage {
    let mut alpha = vec![0u8; (w * h) as usize];
    for row in 0..h {
        for col in 0..w {
            if f(col, row) {
                alpha[(row * w + col) as usize] = 255;
            }
        }
    }
    AlphaImage::new(w, h, alpha).unwrap()
}

fn rect_poly(x: f32, y: f32, w: f32, h: f32) -> ColliderPolygon {
    ColliderPolygon {
        points: vec![v(x, y), v(x + w, y), v(x + w, y + h), v(x, y + h)],
    }
}

fn collider(
    id: &str,
    role: ColliderRole,
    filter: CollisionFilter,
    source: ColliderSource,
) -> AuthoredCollider {
    AuthoredCollider::bake(
        StableId::new(id),
        None,
        role,
        PhysicsMaterial::default(),
        filter,
        source,
        BakeOptions::default(),
    )
    .unwrap()
}

fn box_collider(id: &str, x: f32, y: f32, w: f32, h: f32) -> AuthoredCollider {
    collider(
        id,
        ColliderRole::Solid,
        CollisionFilter::permissive(LAYER_WORLD).unwrap(),
        ColliderSource::Polygon(rect_poly(x, y, w, h)),
    )
}

// ── Alpha trace: known shapes ────────────────────────────────────────────

#[test]
fn trace_rect_area_bounds_and_containment() {
    // 8x6 image, opaque rect cols 1..5, rows 1..4 (y-down).
    let img = alpha_where(8, 6, |c, r| (1..5).contains(&c) && (1..4).contains(&r));
    let sil = trace_alpha(&img, &TraceOptions::default()).unwrap();
    sil.validate().unwrap();
    assert!(approx(sil.area(), 12.0, 1e-4), "area {}", sil.area());
    let b = sil.bounds().unwrap();
    assert!(
        approx(b.min.x, 1.0, 1e-6) && approx(b.max.x, 5.0, 1e-6),
        "{b:?}"
    );
    // y-up flip: image rows 1..4 of 6 -> y cells 2..5.
    assert!(
        approx(b.min.y, 2.0, 1e-6) && approx(b.max.y, 5.0, 1e-6),
        "{b:?}"
    );
    assert!(sil.contains_point(v(3.0, 3.5)));
    assert!(!sil.contains_point(v(3.0, 5.5)));
    assert!(!sil.contains_point(v(0.5, 3.5)));
}

#[test]
fn trace_donut_has_real_hole() {
    // 7x7 fully opaque except the central 3x3.
    let img = alpha_where(7, 7, |c, r| !(2..5).contains(&c) || !(2..5).contains(&r));
    let sil = trace_alpha(&img, &TraceOptions::default()).unwrap();
    sil.validate().unwrap();
    assert_eq!(img.opaque_count(128), 40);
    assert!(approx(sil.area(), 40.0, 1e-4), "area {}", sil.area());
    assert_eq!(sil.contours.len(), 2, "outer + hole contours");
    // Hole center in y-up space: col 3, row 3 -> cell (3,3), center (3.5,3.5).
    assert!(
        !sil.contains_point(v(3.5, 3.5)),
        "hole center must be outside"
    );
    assert!(sil.contains_point(v(0.5, 0.5)));
    // Normalized winding: outer CCW, hole CW.
    let areas: Vec<f32> = sil.contours.iter().map(|c| signed_area(c)).collect();
    assert!(
        areas.iter().any(|a| *a > 0.0) && areas.iter().any(|a| *a < 0.0),
        "{areas:?}"
    );
}

#[test]
fn trace_two_islands_are_two_outers() {
    let img = alpha_where(9, 3, |c, _r| (0..3).contains(&c) || (6..9).contains(&c));
    let sil = trace_alpha(&img, &TraceOptions::default()).unwrap();
    sil.validate().unwrap();
    assert!(approx(sil.area(), 18.0, 1e-4), "area {}", sil.area());
    assert_eq!(sil.contours.len(), 2);
    assert!(sil.contains_point(v(1.5, 1.5)));
    assert!(sil.contains_point(v(7.5, 1.5)));
    assert!(!sil.contains_point(v(4.5, 1.5)), "gap between islands");
}

#[test]
fn trace_area_equals_opaque_count_for_irregular_shape() {
    // Staircase-ish blob; traced area must equal pixel count exactly.
    let img = alpha_where(6, 6, |c, r| {
        let c = c as i32;
        let r = r as i32;
        c >= r % 3 && c < 5
    });
    let sil = trace_alpha(&img, &TraceOptions::default()).unwrap();
    sil.validate().unwrap();
    assert!(
        approx(sil.area(), img.opaque_count(128) as f32, 1e-3),
        "area {} vs count {}",
        sil.area(),
        img.opaque_count(128)
    );
}

// ── Alpha trace: degenerates are explicit ────────────────────────────────

#[test]
fn trace_empty_alpha_is_typed_error() {
    let img = AlphaImage::filled(4, 4, 0).unwrap();
    assert_eq!(
        trace_alpha(&img, &TraceOptions::default()),
        Err(PhysicsError::EmptyAlpha)
    );
    // Below-threshold alpha is empty at this threshold, solid at a lower one.
    let faint = AlphaImage::filled(2, 2, 100).unwrap();
    assert_eq!(
        trace_alpha(&faint, &TraceOptions { threshold: 128 }),
        Err(PhysicsError::EmptyAlpha)
    );
    let sil = trace_alpha(&faint, &TraceOptions { threshold: 50 }).unwrap();
    assert!(approx(sil.area(), 4.0, 1e-4));
}

#[test]
fn trace_invalid_dimensions_are_typed_errors() {
    assert!(matches!(
        AlphaImage::new(0, 4, vec![]),
        Err(PhysicsError::InvalidAlpha(_))
    ));
    assert!(matches!(
        AlphaImage::new(2, 2, vec![255, 255]),
        Err(PhysicsError::InvalidAlpha(_))
    ));
    // A hand-built struct bypassing the constructor is re-validated.
    let lying = AlphaImage {
        width: 3,
        height: 3,
        alpha: vec![255],
    };
    assert!(matches!(
        trace_alpha(&lying, &TraceOptions::default()),
        Err(PhysicsError::InvalidAlpha(_))
    ));
}

#[test]
fn trace_single_pixel_and_all_opaque() {
    let one = AlphaImage::filled(1, 1, 255).unwrap();
    let sil = trace_alpha(&one, &TraceOptions::default()).unwrap();
    assert!(approx(sil.area(), 1.0, 1e-6));
    let b = sil.bounds().unwrap();
    assert!(approx(b.min.x, 0.0, 1e-6) && approx(b.max.y, 1.0, 1e-6));

    let full = AlphaImage::filled(3, 2, 255).unwrap();
    let sil = trace_alpha(&full, &TraceOptions::default()).unwrap();
    assert!(approx(sil.area(), 6.0, 1e-6));
    assert_eq!(sil.contours.len(), 1);
}

#[test]
fn trace_is_deterministic_across_runs() {
    // Stitching starts from a hash-map edge (per-process seed): the
    // canonical ordering must still yield identical contours, so a
    // rebake in another process reproduces the same bake hash.
    let img = alpha_where(9, 3, |c, _r| (0..3).contains(&c) || (6..9).contains(&c));
    let a = trace_alpha(&img, &TraceOptions::default()).unwrap();
    let b = trace_alpha(&img, &TraceOptions::default()).unwrap();
    assert_eq!(a.contours, b.contours);
}

#[test]
fn trace_diagonal_pinch_is_explicit_unsupported_topology() {
    // Pixels (0,1) and (1,0) in image space touch only at a corner:
    // a lattice pinch, not a simple silhouette (C03 contract).
    let img = alpha_where(2, 2, |c, r| (c, r) == (0, 1) || (c, r) == (1, 0));
    assert!(matches!(
        trace_alpha(&img, &TraceOptions::default()),
        Err(PhysicsError::Geometry(GeometryError::UnsupportedTopology(
            _
        )))
    ));
    // The same pixels separated by a gap trace fine as two islands.
    let img = alpha_where(4, 2, |c, r| (c, r) == (0, 1) || (c, r) == (3, 0));
    let sil = trace_alpha(&img, &TraceOptions::default()).unwrap();
    sil.validate().unwrap();
    assert!(approx(sil.area(), 2.0, 1e-4));
    assert_eq!(sil.contours.len(), 2);
}

#[test]
fn trace_hole_touching_border_becomes_notch() {
    // 4x4 opaque except the top-row pixel at col 1: connected to the
    // outside, so it is a notch in the single outer contour.
    let img = alpha_where(4, 4, |c, r| !(c == 1 && r == 0));
    let sil = trace_alpha(&img, &TraceOptions::default()).unwrap();
    sil.validate().unwrap();
    assert!(approx(sil.area(), 15.0, 1e-4), "area {}", sil.area());
    assert_eq!(sil.contours.len(), 1, "no hole contour for a border notch");
    // Notch cell: col 1, row 0 -> y-up cell (1,3), center (1.5, 3.5).
    assert!(!sil.contains_point(v(1.5, 3.5)));
    assert!(sil.contains_point(v(0.5, 3.5)));
}

// ── Simplification ───────────────────────────────────────────────────────

fn point_seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let len2 = abx * abx + aby * aby;
    if len2 == 0.0 {
        return ((p.x - a.x).powi(2) + (p.y - a.y).powi(2)).sqrt();
    }
    let t = (((p.x - a.x) * abx + (p.y - a.y) * aby) / len2).clamp(0.0, 1.0);
    let qx = a.x + abx * t;
    let qy = a.y + aby * t;
    ((p.x - qx).powi(2) + (p.y - qy).powi(2)).sqrt()
}

fn max_distance_to_polyline(points: &[Vec2], simplified: &[Vec2]) -> f32 {
    let mut worst = 0.0f32;
    for p in points {
        let mut best = f32::INFINITY;
        if simplified.len() == 1 {
            best = ((p.x - simplified[0].x).powi(2) + (p.y - simplified[0].y).powi(2)).sqrt();
        }
        for w in simplified.windows(2) {
            best = best.min(point_seg_dist(*p, w[0], w[1]));
        }
        worst = worst.max(best);
    }
    worst
}

#[test]
fn simplify_respects_tolerance_guarantee() {
    // Wiggly open polyline with sub-tolerance and supra-tolerance features.
    let mut pts = Vec::new();
    for i in 0..=20 {
        let x = i as f32;
        let y = (x * 0.7).sin() * 2.0 + if i % 5 == 0 { 1.5 } else { 0.0 };
        pts.push(v(x, y));
    }
    let tol = 0.45;
    let simplified = simplify_polyline(&pts, false, tol).unwrap();
    assert!(simplified.len() < pts.len(), "must actually simplify");
    assert_eq!(simplified.first(), pts.first());
    assert_eq!(simplified.last(), pts.last());
    let worst = max_distance_to_polyline(&pts, &simplified);
    assert!(
        worst <= tol + 1e-4,
        "worst deviation {worst} exceeds tol {tol}"
    );
}

#[test]
fn simplify_negative_and_nan_tolerance_are_errors() {
    let pts = vec![v(0.0, 0.0), v(1.0, 1.0), v(2.0, 0.0)];
    assert!(matches!(
        simplify_polyline(&pts, false, -0.5),
        Err(PhysicsError::InvalidTolerance(_))
    ));
    assert!(matches!(
        simplify_polyline(&pts, false, f32::NAN),
        Err(PhysicsError::InvalidTolerance(_))
    ));
    assert!(matches!(
        simplify_polyline(&pts, false, f32::INFINITY),
        Err(PhysicsError::InvalidTolerance(_))
    ));
}

#[test]
fn simplify_collinear_degenerates_follow_the_declared_contract() {
    // Open collinear -> two endpoints.
    let line: Vec<Vec2> = (0..6).map(|i| v(i as f32, 2.0)).collect();
    let out = simplify_polyline(&line, false, 0.1).unwrap();
    assert_eq!(out, vec![v(0.0, 2.0), v(5.0, 2.0)]);

    // Closed collinear (zero area) -> Degenerate error, never a ring.
    let ring = vec![v(0.0, 0.0), v(1.0, 0.0), v(2.0, 0.0), v(3.0, 0.0)];
    assert!(matches!(
        simplify_polyline(&ring, true, 0.1),
        Err(PhysicsError::Geometry(GeometryError::Degenerate(_)))
    ));

    // Closed contour with < 3 distinct points -> Degenerate.
    assert!(matches!(
        simplify_polyline(&[v(0.0, 0.0), v(1.0, 0.0)], true, 0.1),
        Err(PhysicsError::Geometry(GeometryError::Degenerate(_)))
    ));
}

#[test]
fn simplify_introduces_no_self_intersections_on_fixtures() {
    // Dense circle: simplify hard, result must stay a valid silhouette
    // with area close to the original.
    let circle = Path2D::regular_polygon(v(0.0, 0.0), 10.0, 72, 0.0).unwrap();
    let sil = Silhouette::from_path(&circle, 0.01).unwrap();
    let simplified = simplify_silhouette(&sil, 0.4).unwrap();
    simplified.validate().unwrap();
    assert!(
        approx(simplified.area(), sil.area(), sil.area() * 0.03),
        "{} vs {}",
        simplified.area(),
        sil.area()
    );
    assert!(simplified.contours[0].len() < sil.contours[0].len());

    // Concave star at a modest tolerance stays valid (no crossings).
    let star = Path2D::star(v(0.0, 0.0), 10.0, 4.0, 5, 0.3).unwrap();
    let sil = Silhouette::from_path(&star, 0.01).unwrap();
    let simplified = simplify_silhouette(&sil, 0.15).unwrap();
    simplified.validate().unwrap();
    assert!(approx(simplified.area(), sil.area(), sil.area() * 0.05));

    // Rect with collinear edge midpoints simplifies back to 4 corners exactly.
    let rect_pts = vec![
        v(0.0, 0.0),
        v(2.0, 0.0),
        v(4.0, 0.0),
        v(4.0, 1.5),
        v(4.0, 3.0),
        v(2.0, 3.0),
        v(0.0, 3.0),
        v(0.0, 1.5),
    ];
    let rect = Silhouette::single(rect_pts, FillRule::NonZero);
    let simplified = simplify_silhouette(&rect, 0.1).unwrap();
    assert_eq!(simplified.contours[0].len(), 4);
    assert!(approx(simplified.area(), 12.0, 1e-4));
}

// ── Convex decomposition ─────────────────────────────────────────────────

fn assert_decomposition(sil: &Silhouette) -> Vec<ColliderPolygon> {
    let pieces = convex_decompose(sil).unwrap();
    assert!(!pieces.is_empty());
    let total: f32 = pieces.iter().map(|p| p.area()).sum();
    assert!(
        approx(total, sil.area(), sil.area() * 1e-3 + 1e-4),
        "piece area sum {total} vs silhouette {}",
        sil.area()
    );
    for piece in &pieces {
        assert!(
            is_convex(&piece.points),
            "piece not convex: {:?}",
            piece.points
        );
        assert!(piece.signed_area() > 0.0, "piece must be CCW");
        let s = Silhouette::single(piece.points.clone(), FillRule::NonZero);
        s.validate().unwrap();
    }
    pieces
}

#[test]
fn decompose_concave_l_shape_unions_to_original() {
    // L: 4x2 bar + 2x2 tower = area 12, one reflex vertex.
    let pts = vec![
        v(0.0, 0.0),
        v(4.0, 0.0),
        v(4.0, 2.0),
        v(2.0, 2.0),
        v(2.0, 4.0),
        v(0.0, 4.0),
    ];
    let sil = Silhouette::single(pts, FillRule::NonZero);
    let pieces = assert_decomposition(&sil);
    // Hertel–Mehlhorn merging must do better than raw triangles (4 ears -> fewer).
    assert!(
        pieces.len() < 4,
        "expected merging, got {} pieces",
        pieces.len()
    );
    assert_eq!(pieces.len(), 2, "L decomposes into its two rects");
}

#[test]
fn decompose_star_and_rect() {
    let star = Path2D::star(v(0.0, 0.0), 10.0, 4.0, 5, 0.3).unwrap();
    let sil = Silhouette::from_path(&star, 0.05).unwrap();
    let pieces = assert_decomposition(&sil);
    assert!(pieces.len() >= 5, "star needs several convex pieces");

    // A convex rect merges back into a single piece.
    let rect = Silhouette::single(rect_poly(0.0, 0.0, 4.0, 3.0).points, FillRule::NonZero);
    let pieces = assert_decomposition(&rect);
    assert_eq!(pieces.len(), 1);
    assert!(approx(pieces[0].area(), 12.0, 1e-4));

    // Polygon entry point agrees.
    let via_poly = convex_decompose_polygon(&rect_poly(0.0, 0.0, 4.0, 3.0)).unwrap();
    assert_eq!(via_poly.len(), 1);
}

#[test]
fn decompose_holed_silhouette_never_covers_the_hole() {
    let img = alpha_where(7, 7, |c, r| !(2..5).contains(&c) || !(2..5).contains(&r));
    let sil = trace_alpha(&img, &TraceOptions::default()).unwrap();
    let pieces = assert_decomposition(&sil);
    for piece in &pieces {
        assert!(
            !piece.contains_point(v(3.5, 3.5)),
            "no convex piece may cover the hole center"
        );
    }
}

// ── Authoring: stability and independence ────────────────────────────────

fn rect_silhouette(w: f32, h: f32) -> Silhouette {
    Silhouette::from_path(&Path2D::rect(v(0.0, 0.0), v(w, h)), 0.1).unwrap()
}

#[test]
fn bake_is_deterministic_with_same_parameters() {
    let make = |id: &str| {
        collider(
            id,
            ColliderRole::Solid,
            CollisionFilter::permissive(LAYER_WORLD).unwrap(),
            ColliderSource::Silhouette(rect_silhouette(4.0, 3.0)),
        )
    };
    let a = make("col-a");
    let b = make("col-b");
    assert_eq!(a.bake_hash, b.bake_hash, "same params -> same hash");
    assert_eq!(a.baked_polygons, b.baked_polygons);
    let mut a2 = a.clone();
    a2.rebake().unwrap();
    assert_eq!(
        a2.bake_hash, a.bake_hash,
        "rebake of unchanged source is stable"
    );
    assert!(!a.is_stale());
    a.validate().unwrap();
}

#[test]
fn editing_source_does_not_mutate_baked_until_rebake() {
    let mut col = collider(
        "player-body",
        ColliderRole::Solid,
        CollisionFilter::permissive(LAYER_PLAYER).unwrap(),
        ColliderSource::Silhouette(rect_silhouette(4.0, 3.0)),
    );
    // Collider identity is its own, independent of the owner entity.
    col.owner_entity = Some(StableId::new("player"));
    assert_ne!(col.id, col.owner_entity.clone().unwrap());
    let baked_before = col.baked_polygons.clone();
    let hash_before = col.bake_hash.clone();
    assert!(approx(col.area(), 12.0, 1e-4));

    // Edit the authored silhouette: baked snapshot must NOT move.
    col.source = ColliderSource::Silhouette(rect_silhouette(8.0, 3.0));
    assert_eq!(col.baked_polygons, baked_before);
    assert_eq!(col.bake_hash, hash_before);
    assert!(approx(col.area(), 12.0, 1e-4));
    assert!(col.is_stale(), "edited source without rebake is stale");
    col.validate().unwrap(); // stale is not invalid: snapshot is coherent

    // Explicit rebake refreshes snapshot + hash.
    col.rebake().unwrap();
    assert!(approx(col.area(), 24.0, 1e-4));
    assert_ne!(col.bake_hash, hash_before);
    assert!(!col.is_stale());
    col.validate().unwrap();
}

#[test]
fn tampered_bake_hash_fails_validation() {
    let mut col = box_collider("tampered", 0.0, 0.0, 2.0, 2.0);
    col.bake_hash = "00".repeat(32);
    assert!(matches!(col.validate(), Err(PhysicsError::InvalidState(_))));
}

#[test]
fn bake_from_traced_alpha_with_hole_decomposes() {
    let img = alpha_where(7, 7, |c, r| !(2..5).contains(&c) || !(2..5).contains(&r));
    let sil = trace_alpha(&img, &TraceOptions::default()).unwrap();
    let col = collider(
        "donut",
        ColliderRole::Solid,
        CollisionFilter::permissive(LAYER_WORLD).unwrap(),
        ColliderSource::Silhouette(sil.clone()),
    );
    assert!(
        approx(col.area(), sil.area(), 1e-3),
        "{} vs {}",
        col.area(),
        sil.area()
    );
    assert!(col.baked_polygons.len() > 1, "holed bake must decompose");
    for piece in &col.baked_polygons {
        assert!(is_convex(&piece.points));
    }
}

#[test]
fn bake_with_simplify_and_decompose_options() {
    let circle = Path2D::regular_polygon(v(0.0, 0.0), 10.0, 72, 0.0).unwrap();
    let sil = Silhouette::from_path(&circle, 0.01).unwrap();
    let col = AuthoredCollider::bake(
        StableId::new("blob"),
        None,
        ColliderRole::Solid,
        PhysicsMaterial::default(),
        CollisionFilter::permissive(LAYER_WORLD).unwrap(),
        ColliderSource::Silhouette(sil),
        BakeOptions {
            simplify_tolerance: Some(0.4),
            decompose_convex: true,
        },
    )
    .unwrap();
    col.validate().unwrap();
    for piece in &col.baked_polygons {
        assert!(is_convex(&piece.points));
    }
    let total = col.area();
    assert!(total > 290.0 && total < 330.0, "area {total} vs pi*100=314");
}

// ── Capsules and circles ─────────────────────────────────────────────────

#[test]
fn capsule_area_matches_analytic_within_chord_tolerance() {
    // Segment length 10, radius 2: true area = 2*r*L + pi*r^2.
    let poly = capsule_polygon(v(0.0, 0.0), v(10.0, 0.0), 2.0, 24).unwrap();
    let expected = 2.0 * 2.0 * 10.0 + std::f32::consts::PI * 4.0;
    assert!(
        approx(poly.area(), expected, 1.0),
        "capsule area {} vs {expected}",
        poly.area()
    );
    assert!(poly.area() < expected, "inscribed polygon underestimates");
    assert!(poly.signed_area() > 0.0, "CCW");
    assert!(is_convex(&poly.points));

    // Diagonal capsule has the same area (rotation invariance).
    let diag = capsule_polygon(v(1.0, 1.0), v(8.0, 8.0), 2.0, 24).unwrap();
    let len = (7.0f32 * 7.0 + 7.0 * 7.0).sqrt();
    let expected_diag = 2.0 * 2.0 * len + std::f32::consts::PI * 4.0;
    assert!(
        approx(diag.area(), expected_diag, 1.0),
        "{} vs {expected_diag}",
        diag.area()
    );

    // Degenerate a == b is a declared circle.
    let dot = capsule_polygon(v(3.0, 3.0), v(3.0, 3.0), 2.0, 24).unwrap();
    assert!(
        approx(dot.area(), std::f32::consts::PI * 4.0, 0.2),
        "{}",
        dot.area()
    );
}

#[test]
fn capsule_and_circle_invalid_parameters_are_typed_errors() {
    assert!(matches!(
        capsule_polygon(v(0.0, 0.0), v(1.0, 0.0), 0.0, 8),
        Err(PhysicsError::InvalidRadius(_))
    ));
    assert!(matches!(
        capsule_polygon(v(0.0, 0.0), v(1.0, 0.0), -1.0, 8),
        Err(PhysicsError::InvalidRadius(_))
    ));
    assert!(matches!(
        capsule_polygon(v(0.0, 0.0), v(1.0, 0.0), f32::NAN, 8),
        Err(PhysicsError::InvalidRadius(_))
    ));
    assert!(matches!(
        capsule_polygon(v(0.0, 0.0), v(1.0, 0.0), 1.0, 2),
        Err(PhysicsError::InvalidShape(_))
    ));
    assert!(matches!(
        circle_polygon(v(0.0, 0.0), 0.0, 16),
        Err(PhysicsError::InvalidRadius(_))
    ));
    assert!(matches!(
        circle_polygon(v(0.0, 0.0), 1.0, 2),
        Err(PhysicsError::InvalidShape(_))
    ));
    let c = circle_polygon(v(0.0, 0.0), 3.0, 48).unwrap();
    assert!(
        approx(c.area(), std::f32::consts::PI * 9.0, 0.15),
        "{}",
        c.area()
    );
}

// ── Materials and filters ────────────────────────────────────────────────

#[test]
fn material_validation_and_combining() {
    assert!(matches!(
        PhysicsMaterial::new(-0.1, 0.0, 1.0),
        Err(PhysicsError::InvalidMaterial(_))
    ));
    assert!(matches!(
        PhysicsMaterial::new(0.5, 1.5, 1.0),
        Err(PhysicsError::InvalidMaterial(_))
    ));
    assert!(matches!(
        PhysicsMaterial::new(0.5, 0.0, 0.0),
        Err(PhysicsError::InvalidMaterial(_))
    ));
    assert!(matches!(
        PhysicsMaterial::new(f32::NAN, 0.0, 1.0),
        Err(PhysicsError::InvalidMaterial(_))
    ));

    let a = PhysicsMaterial::new(0.25, 0.2, 4.0).unwrap();
    let b = PhysicsMaterial::new(1.0, 0.8, 1.0).unwrap();
    let c = a.combined_with(&b);
    assert!(
        approx(c.friction, 0.5, 1e-6),
        "geometric mean {}",
        c.friction
    );
    assert!(approx(c.restitution, 0.8, 1e-6), "max {}", c.restitution);
    assert!(approx(c.density, 2.0, 1e-6));
}

#[test]
fn filter_symmetry_rule_and_validation() {
    let player = CollisionFilter::new(LAYER_PLAYER, LAYER_WORLD | LAYER_ENEMY).unwrap();
    let world = CollisionFilter::new(LAYER_WORLD, LAYER_PLAYER).unwrap();
    let enemy = CollisionFilter::new(LAYER_ENEMY, LAYER_ALL).unwrap();
    assert!(player.collides_with(&world));
    assert!(world.collides_with(&player));
    assert!(player.collides_with(&enemy));

    // One-way admission is denial: enemy mask excludes the player layer.
    let blind_enemy = CollisionFilter::new(LAYER_ENEMY, LAYER_WORLD).unwrap();
    assert!(!player.collides_with(&blind_enemy));
    assert!(!blind_enemy.collides_with(&player));

    // Mask 0 collides with nothing.
    let ghost = CollisionFilter::new(LAYER_SENSOR, 0).unwrap();
    assert!(!ghost.collides_with(&world));
    assert!(!world.collides_with(&ghost));

    assert!(matches!(
        CollisionFilter::new(0, LAYER_ALL),
        Err(PhysicsError::InvalidFilter(_))
    ));
}

// ── Contacts: filters, sensors, hit/hurt (sensor-level simulation) ──────

#[test]
fn overlapping_solids_produce_blocking_contact() {
    let ground = box_collider("ground", 0.0, 0.0, 10.0, 2.0);
    let crate_col = box_collider("crate", 4.0, 1.0, 2.0, 2.0); // overlaps ground top
    let contact = contact_between(&ground, &crate_col).expect("overlap must contact");
    assert_eq!(contact.kind, ContactKind::Blocking);
    assert!(contact.is_blocking());
    assert_eq!(contact.a, ground.id);
    assert_eq!(contact.b, crate_col.id);

    let apart = box_collider("apart", 4.0, 5.0, 2.0, 2.0);
    assert!(
        contact_between(&ground, &apart).is_none(),
        "separated: no contact"
    );

    // Sharing an edge counts as contact (inclusive tie-break).
    let resting = box_collider("resting", 4.0, 2.0, 2.0, 2.0); // bottom == ground top
    assert!(contact_between(&ground, &resting).is_some());

    // A collider never contacts itself.
    assert!(contact_between(&ground, &ground).is_none());
}

#[test]
fn filter_denied_pair_passes_through_without_contact() {
    // Geometrically overlapping, but the enemy filter admits nobody:
    // contact query must say None (the pass-through negative test).
    let ground = box_collider("ground", 0.0, 0.0, 10.0, 2.0);
    let enemy = collider(
        "enemy",
        ColliderRole::Solid,
        CollisionFilter::new(LAYER_ENEMY, 0).unwrap(),
        ColliderSource::Polygon(rect_poly(4.0, 1.0, 2.0, 2.0)),
    );
    assert!(polygons_overlap(
        &ground.baked_polygons[0],
        &enemy.baked_polygons[0]
    ));
    assert!(contact_between(&ground, &enemy).is_none());
}

#[test]
fn sensor_detects_passage_without_blocking() {
    let mut sensor = collider(
        "zone",
        ColliderRole::Sensor,
        CollisionFilter::new(LAYER_SENSOR, LAYER_PLAYER).unwrap(),
        ColliderSource::Polygon(rect_poly(0.0, 0.0, 6.0, 6.0)),
    );
    sensor.owner_entity = Some(StableId::new("zone-entity"));
    let player = collider(
        "hero",
        ColliderRole::Solid,
        CollisionFilter::new(LAYER_PLAYER, LAYER_SENSOR | LAYER_WORLD).unwrap(),
        ColliderSource::Polygon(rect_poly(2.0, 2.0, 1.0, 1.0)),
    );
    assert!(!sensor.role.is_blocking());
    let contact = contact_between(&sensor, &player).expect("sensor must detect");
    assert_eq!(contact.kind, ContactKind::Sensing);
    assert!(!contact.is_blocking(), "sensors report, never resolve");

    // Outside the zone: no detection.
    let far = collider(
        "far",
        ColliderRole::Solid,
        CollisionFilter::new(LAYER_PLAYER, LAYER_SENSOR).unwrap(),
        ColliderSource::Polygon(rect_poly(20.0, 20.0, 1.0, 1.0)),
    );
    assert!(contact_between(&sensor, &far).is_none());
}

#[test]
fn hitbox_hurtbox_register_hits_and_other_pairs_do_not() {
    let hit = collider(
        "sword",
        ColliderRole::Hitbox,
        CollisionFilter::permissive(LAYER_HITBOX).unwrap(),
        ColliderSource::Polygon(rect_poly(3.0, 1.0, 3.0, 1.0)),
    );
    let hurt = collider(
        "goblin",
        ColliderRole::Hurtbox,
        CollisionFilter::permissive(LAYER_HURTBOX).unwrap(),
        ColliderSource::Polygon(rect_poly(4.0, 1.0, 2.0, 2.0)),
    );
    let contact = contact_between(&hit, &hurt).expect("hit must register");
    assert_eq!(contact.kind, ContactKind::Hit);
    assert!(!contact.is_blocking());

    let hit2 = collider(
        "sword2",
        ColliderRole::Hitbox,
        CollisionFilter::permissive(LAYER_HITBOX).unwrap(),
        ColliderSource::Polygon(rect_poly(3.0, 1.0, 3.0, 1.0)),
    );
    assert!(
        contact_between(&hit, &hit2).is_none(),
        "hitbox vs hitbox: no interaction"
    );

    // Solid stepping on a hurtbox senses (damage-over-time zones), not a hit.
    let spikes = collider(
        "spikes",
        ColliderRole::Solid,
        CollisionFilter::permissive(LAYER_WORLD).unwrap(),
        ColliderSource::Polygon(rect_poly(4.0, 0.0, 2.0, 1.5)),
    );
    assert_eq!(
        contact_between(&spikes, &hurt).unwrap().kind,
        ContactKind::Sensing
    );
}

#[test]
fn falling_box_reaches_contact_event_at_resting_height() {
    // Sensor-level event simulation (no dynamics engine in this slice):
    // a box stepped down toward traced ground reports its first
    // Blocking contact exactly when its bottom reaches the ground top.
    let ground_img = alpha_where(12, 2, |_, _| true);
    let ground_sil = trace_alpha(&ground_img, &TraceOptions::default()).unwrap();
    let ground = collider(
        "ground",
        ColliderRole::Solid,
        CollisionFilter::permissive(LAYER_WORLD).unwrap(),
        ColliderSource::Silhouette(ground_sil),
    );
    assert!(approx(ground.area(), 24.0, 1e-4));

    let mut first_contact_at: Option<f32> = None;
    let mut y = 6.0f32;
    while y >= 0.0 {
        let falling = box_collider("falling", 5.0, y, 2.0, 2.0);
        if let Some(contact) = contact_between(&falling, &ground) {
            assert_eq!(contact.kind, ContactKind::Blocking);
            first_contact_at = Some(y);
            break;
        }
        y -= 0.5;
    }
    // Ground occupies y in [0, 2]; the 2-tall box first touches at y == 2.
    assert_eq!(first_contact_at, Some(2.0));
}

#[test]
fn find_contacts_collects_pairwise_events() {
    let a = box_collider("a", 0.0, 0.0, 4.0, 4.0);
    let b = box_collider("b", 2.0, 2.0, 4.0, 4.0); // overlaps a
    let c = box_collider("c", 20.0, 20.0, 2.0, 2.0); // isolated
    let contacts = find_contacts(&[a, b, c]);
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts[0].a, StableId::new("a"));
    assert_eq!(contacts[0].b, StableId::new("b"));

    // Containment without edge crossings still overlaps.
    let big = ColliderPolygon {
        points: vec![v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0), v(0.0, 10.0)],
    };
    let small = rect_poly(2.0, 2.0, 2.0, 2.0);
    assert!(polygons_overlap(&big, &small));
    assert!(polygons_overlap(&small, &big));
    let elsewhere = rect_poly(20.0, 0.0, 2.0, 2.0);
    assert!(!polygons_overlap(&big, &elsewhere));
}

// ── Studio state and document persistence ────────────────────────────────

#[test]
fn studio_state_crud_rebake_and_validation() {
    let mut state = PhysicsStudioState::default();
    let ground = box_collider("ground", 0.0, 0.0, 10.0, 2.0);
    state.add_collider(ground.clone()).unwrap();
    assert!(matches!(
        state.add_collider(ground.clone()),
        Err(PhysicsError::InvalidState(_))
    ));
    assert_eq!(state.get_collider(&StableId::new("ground")), Some(&ground));

    // Edit the stored source, then rebake through the state.
    let stored = state
        .get_collider(&StableId::new("ground"))
        .unwrap()
        .clone();
    let mut edited = stored.clone();
    edited.source = ColliderSource::Polygon(rect_poly(0.0, 0.0, 12.0, 2.0));
    state.upsert_collider(edited).unwrap();
    let stale = state.get_collider(&StableId::new("ground")).unwrap();
    assert!(stale.is_stale());
    assert!(
        approx(stale.area(), 20.0, 1e-4),
        "baked snapshot unchanged pre-rebake"
    );
    state.rebake_collider(&StableId::new("ground")).unwrap();
    let fresh = state.get_collider(&StableId::new("ground")).unwrap();
    assert!(!fresh.is_stale());
    assert!(approx(fresh.area(), 24.0, 1e-4));

    assert!(matches!(
        state.rebake_collider(&StableId::new("nope")),
        Err(PhysicsError::UnknownCollider(_))
    ));
    assert!(matches!(
        state.remove_collider(&StableId::new("nope")),
        Err(PhysicsError::UnknownCollider(_))
    ));
    let removed = state.remove_collider(&StableId::new("ground")).unwrap();
    assert_eq!(removed.id, StableId::new("ground"));
    assert!(state.colliders.is_empty());
    state.validate().unwrap();

    // Unsupported version is rejected.
    let mut bad = PhysicsStudioState::default();
    bad.version = 99;
    assert!(matches!(bad.validate(), Err(PhysicsError::InvalidState(_))));
}

#[test]
fn studio_state_roundtrips_through_document_and_serde() {
    let mut state = PhysicsStudioState::default();
    let mut hero = box_collider("hero-body", 0.0, 0.0, 2.0, 3.0);
    hero.owner_entity = Some(StableId::new("hero"));
    state.add_collider(hero).unwrap();

    // Serde round-trip.
    let json = serde_json::to_string(&state).unwrap();
    let back: PhysicsStudioState = serde_json::from_str(&json).unwrap();
    assert_eq!(back, state);

    // Document extension_data round-trip (the persistence seam).
    let mut doc = editor_model::document::SceneDocument::default();
    assert!(doc.physics_studio().is_none());
    doc.set_physics_studio(Some(state.clone()));
    assert!(
        doc.extension_data
            .contains_key(editor_model::physics::PHYSICS_STUDIO_KEY)
    );
    assert_eq!(doc.physics_studio(), Some(state));
    doc.set_physics_studio(None);
    assert!(doc.physics_studio().is_none());

    // Per-entity lookup.
    let mut state2 = PhysicsStudioState::default();
    let mut mine = box_collider("mine", 0.0, 0.0, 1.0, 1.0);
    mine.owner_entity = Some(StableId::new("hero"));
    state2.add_collider(mine).unwrap();
    let hero_id = StableId::new("hero");
    let owned: Vec<StableId> = state2
        .colliders_for_entity(&hero_id)
        .map(|c| c.id.clone())
        .collect();
    assert_eq!(owned, vec![StableId::new("mine")]);
    assert_eq!(
        state2
            .colliders_for_entity(&StableId::new("nobody"))
            .count(),
        0
    );
}

// ── TASK-772: vertex moves + studio overlay ──────────────────────────────

/// Asymmetric L traced from alpha (y-down input): vertical bar at
/// cols 0..2 plus a foot at rows 4..6. Opaque count 20.
fn traced_l_collider(id: &str) -> AuthoredCollider {
    let img = alpha_where(6, 6, |c, r| c < 2 || r >= 4);
    let sil = trace_alpha(&img, &TraceOptions::default()).unwrap();
    AuthoredCollider::bake(
        StableId::new(id),
        Some(StableId::new("hero")),
        ColliderRole::Solid,
        PhysicsMaterial::default(),
        CollisionFilter::permissive(LAYER_PLAYER).unwrap(),
        ColliderSource::Silhouette(sil),
        BakeOptions {
            simplify_tolerance: None,
            decompose_convex: true,
        },
    )
    .unwrap()
}

#[test]
fn move_collider_vertex_rebakes_atomically_and_clears_stale() {
    let mut state = PhysicsStudioState::default();
    state
        .add_collider(box_collider("hero-body", 0.0, 0.0, 10.0, 10.0))
        .unwrap();
    let before = state
        .get_collider(&StableId::new("hero-body"))
        .unwrap()
        .clone();
    // Vertex 2 of the rect is (10, 10); widen the top-right corner.
    state
        .move_collider_vertex(&StableId::new("hero-body"), 0, 2, v(12.0, 10.0))
        .unwrap();
    let after = state
        .get_collider(&StableId::new("hero-body"))
        .unwrap()
        .clone();
    assert!(!after.is_stale(), "atomic move+rebake leaves no drift");
    // Trapezoid: bases 10 (bottom) and 12 (top), height 10.
    assert!(
        approx(after.area(), 110.0, 1e-4),
        "area {}",
        after.area()
    );
    assert_ne!(after.bake_hash, before.bake_hash);
    // The source moved too (one operation, both halves).
    assert_eq!(after.source_contours()[0][2], v(12.0, 10.0));
    state.validate().unwrap();
}

#[test]
fn move_source_vertex_without_rebake_goes_stale_but_keeps_baked_snapshot() {
    let mut c = box_collider("hero-body", 0.0, 0.0, 10.0, 10.0);
    let baked_before = c.baked_polygons.clone();
    c.move_source_vertex(0, 1, v(10.0, -2.0)).unwrap();
    assert!(c.is_stale());
    assert_eq!(c.baked_polygons, baked_before, "snapshot untouched");
    assert!(approx(c.area(), 100.0, 1e-4));
    c.rebake().unwrap();
    assert!(!c.is_stale());
    assert!(approx(c.area(), 110.0, 1e-4), "area {}", c.area());
}

#[test]
fn invalid_vertex_move_preserves_last_valid_result_and_names_the_vertex() {
    let mut state = PhysicsStudioState::default();
    state
        .add_collider(box_collider("hero-body", 0.0, 0.0, 10.0, 10.0))
        .unwrap();
    let before = state
        .get_collider(&StableId::new("hero-body"))
        .unwrap()
        .clone();
    // Dragging vertex 2 onto vertex 0 repeats a point: the moved
    // shape cannot bake.
    let err = state
        .move_collider_vertex(&StableId::new("hero-body"), 0, 2, v(0.0, 0.0))
        .unwrap_err();
    match &err {
        PhysicsError::InvalidVertex {
            collider,
            contour,
            vertex,
            reason,
        } => {
            assert_eq!(collider, &StableId::new("hero-body"));
            assert_eq!(*contour, 0);
            assert_eq!(*vertex, 2);
            assert!(!reason.is_empty());
        }
        other => panic!("expected InvalidVertex, got {other:?}"),
    }
    assert!(
        err.to_string().contains("vertex 2"),
        "message names the vertex: {err}"
    );
    let after = state
        .get_collider(&StableId::new("hero-body"))
        .unwrap()
        .clone();
    assert_eq!(after, before, "last valid result preserved verbatim");
    assert!(!after.is_stale());
}

#[test]
fn vertex_move_refusals_are_typed_and_leave_state_untouched() {
    let mut state = PhysicsStudioState::default();
    state
        .add_collider(box_collider("hero-body", 0.0, 0.0, 10.0, 10.0))
        .unwrap();
    let before = state.get_collider(&c_id("hero-body")).unwrap().clone();
    for (contour, vertex, why) in [
        (9usize, 0usize, "contour"),
        (0, 99, "vertex"),
        (0, 1, "finite"),
    ] {
        let point = if why == "finite" {
            v(f32::NAN, 0.0)
        } else {
            v(5.0, 5.0)
        };
        let err = state
            .move_collider_vertex(&c_id("hero-body"), contour, vertex, point)
            .unwrap_err();
        assert!(
            matches!(err, PhysicsError::InvalidVertex { .. }),
            "{why}: {err:?}"
        );
        assert_eq!(
            state.get_collider(&c_id("hero-body")).unwrap().clone(),
            before,
            "{why} refusal must not mutate"
        );
    }
    // Unknown collider keeps its own typed error.
    assert!(matches!(
        state.move_collider_vertex(&c_id("ghost"), 0, 0, v(0.0, 0.0)),
        Err(PhysicsError::UnknownCollider(_))
    ));
    // Parametric sources have no editable vertices.
    let capsule = collider(
        "cap",
        ColliderRole::Solid,
        CollisionFilter::permissive(LAYER_WORLD).unwrap(),
        ColliderSource::Capsule {
            a: v(0.0, 0.0),
            b: v(4.0, 0.0),
            radius: 1.0,
            segments_per_cap: 6,
        },
    );
    let mut capsule_state = PhysicsStudioState::default();
    capsule_state.add_collider(capsule).unwrap();
    let err = capsule_state
        .move_collider_vertex(&c_id("cap"), 0, 0, v(1.0, 1.0))
        .unwrap_err();
    match &err {
        PhysicsError::InvalidVertex { reason, .. } => {
            assert!(reason.contains("parametric"), "reason: {reason}");
        }
        other => panic!("expected InvalidVertex, got {other:?}"),
    }
}

fn c_id(id: &str) -> StableId {
    StableId::new(id)
}

#[test]
fn overlay_layers_agree_with_trace_and_bake() {
    let c = traced_l_collider("hero-body");
    assert!(approx(c.area(), 20.0, 1e-4), "traced area {}", c.area());
    let overlay = c.overlay(None).unwrap();
    // Contour verbatim from the traced source: one outer ring whose
    // area equals the opaque pixel count exactly.
    assert_eq!(overlay.contour.len(), 1);
    assert!(approx(
        signed_area(&overlay.contour[0]).abs(),
        20.0,
        1e-4
    ));
    assert_eq!(overlay.simplified, overlay.contour, "no tolerance=None");
    // Pieces are the baked snapshot: convex, CCW, union = traced area.
    assert_eq!(overlay.pieces, c.baked_polygons);
    let pieces_area: f32 = overlay.pieces.iter().map(|p| p.area()).sum();
    assert!(approx(pieces_area, 20.0, 1e-4));
    assert!(overlay.pieces.iter().all(|p| is_convex(&p.points)));
    assert!(!overlay.pieces.is_empty());
    // Simplified layer never invents vertices.
    let simplified = c.overlay(Some(0.75)).unwrap();
    assert_eq!(simplified.simplified.len(), overlay.contour.len());
    for (s, o) in simplified
        .simplified
        .iter()
        .zip(overlay.contour.iter())
    {
        assert!(s.len() <= o.len(), "simplified grew: {} > {}", s.len(), o.len());
        assert!(s.len() >= 3);
    }
}

#[test]
fn vertex_move_on_traced_silhouette_updates_overlay_verbatim() {
    let mut state = PhysicsStudioState::default();
    state.add_collider(traced_l_collider("hero-body")).unwrap();
    // Trace canonicalizes contour 0 to start at its smallest point
    // (0, 0); nudging it inward keeps the ring simple.
    state
        .move_collider_vertex(&StableId::new("hero-body"), 0, 0, v(0.5, 0.0))
        .unwrap();
    let c = state
        .get_collider(&StableId::new("hero-body"))
        .unwrap()
        .clone();
    assert!(!c.is_stale());
    let overlay = c.overlay(None).unwrap();
    assert_eq!(overlay.contour[0][0], v(0.5, 0.0));
    assert!(c.area() < 20.0, "corner cut shrinks the bake: {}", c.area());
    assert!(approx(c.area(), 18.5, 1e-4), "area {}", c.area());
}

// ── Baked-contour contact tape (TASK-773) ──────────────────────────────────

/// Concave L world (6×6 bounds, notch x∈(2,6] × y∈(2,6]) baked to
/// convex pieces: the visible contour, not its box, must decide.
fn l_world_collider() -> AuthoredCollider {
    AuthoredCollider::bake(
        StableId::new("l-world"),
        Some(StableId::new("level")),
        ColliderRole::Solid,
        PhysicsMaterial::default(),
        CollisionFilter::permissive(LAYER_WORLD).unwrap(),
        ColliderSource::Polygon(ColliderPolygon {
            points: vec![
                v(0.0, 0.0),
                v(6.0, 0.0),
                v(6.0, 2.0),
                v(2.0, 2.0),
                v(2.0, 6.0),
                v(0.0, 6.0),
            ],
        }),
        BakeOptions {
            decompose_convex: true,
            ..BakeOptions::default()
        },
    )
    .unwrap()
}

fn tape_probe(filter: CollisionFilter) -> BakedContactProbe {
    BakedContactProbe::new(
        StableId::new("player-body"),
        Some(StableId::new("Player")),
        ColliderRole::Solid,
        PhysicsMaterial::default(),
        filter,
        v(0.5, 0.5),
    )
    .unwrap()
}

/// Tape: tick 0 outside / tick 1 in the notch / tick 2 on the piece.
fn tape_centres() -> [Vec2; 3] {
    [v(10.0, 10.0), v(4.0, 4.0), v(1.5, 1.0)]
}

#[test]
fn tape_concave_notch_and_piece_contrast_visible_contour_same_tick() {
    // AC1: same tick report carries the observed contact beside the
    // visible-contour classification.
    let world = l_world_collider();
    assert!(
        world.baked_polygons.iter().all(|p| is_convex(&p.points)),
        "L must bake to convex pieces"
    );
    let probe = tape_probe(CollisionFilter::permissive(LAYER_PLAYER).unwrap());
    let reports = run_baked_contact_tape(&world, &probe, &tape_centres()).unwrap();
    assert_eq!(reports.len(), 3);

    let outside = &reports[0];
    assert_eq!(outside.tick, 0);
    assert!(!outside.probe_inside_visible_contour);
    assert!(!outside.probe_inside_bounds);
    assert!(!outside.bounds_contact);
    assert!(outside.contact.is_none());

    let notch = &reports[1];
    assert_eq!(notch.tick, 1);
    assert!(
        !notch.probe_inside_visible_contour,
        "notch is outside the visible L"
    );
    assert!(
        notch.probe_inside_bounds,
        "notch centre is inside the 6x6 bounds"
    );
    assert!(
        notch.bounds_contact,
        "a box-only destination fires in the notch"
    );
    assert!(notch.filters_collide);
    assert!(
        notch.contact.is_none(),
        "baked pieces must not cover the notch"
    );

    let piece = &reports[2];
    assert_eq!(piece.tick, 2);
    assert!(piece.probe_inside_visible_contour);
    assert!(piece.bounds_contact);
    let contact = piece.contact.as_ref().expect("piece tick contacts");
    assert_eq!(contact.kind, ContactKind::Blocking);
    assert_eq!(contact.a, world.id);
    assert_eq!(contact.b, probe.id);
    // The contacting piece is one of the visible contour's baked
    // decomposition pieces and contains the probe centre.
    let overlay = world.overlay(None).unwrap();
    assert_eq!(overlay.contour.len(), 1);
    assert_eq!(overlay.contour[0].len(), 6, "visible contour is the L ring");
    let hit_piece = &overlay.pieces[contact.polygon_a];
    assert!(hit_piece.contains_point(piece.probe_center));
    assert!(is_convex(&hit_piece.points));
}

#[test]
fn tape_contacts_match_find_contacts_per_tick_and_filters_gate() {
    // AC2 (exact side): the tape runner and find_contacts over the
    // same per-tick colliders agree on ids, kind and tick; a denied
    // filter produces no contact even on the piece.
    let world = l_world_collider();
    let probe = tape_probe(CollisionFilter::permissive(LAYER_PLAYER).unwrap());
    let reports = run_baked_contact_tape(&world, &probe, &tape_centres()).unwrap();
    for report in &reports {
        let at = probe.at(report.probe_center).unwrap();
        let expected = find_contacts(&[world.clone(), at]);
        assert_eq!(
            report.contact.as_ref(),
            expected.first(),
            "tick {} ids/kind/pieces must match find_contacts",
            report.tick
        );
        assert!(report.filters_collide);
    }

    let denied = tape_probe(CollisionFilter::new(LAYER_PLAYER, LAYER_ENEMY).unwrap());
    let denied_reports = run_baked_contact_tape(&world, &denied, &tape_centres()).unwrap();
    assert!(denied_reports.iter().all(|r| !r.filters_collide));
    assert!(denied_reports.iter().all(|r| r.contact.is_none()));
    assert!(
        denied_reports[2].probe_inside_visible_contour,
        "piece overlap exists geometrically but the filter denies it"
    );
}

#[test]
fn bounds_only_destination_is_blocked_but_baked_polygons_discriminates() {
    // AC3: BoundsOnly never claims compatibility (reason names the
    // notch tick); BakedPolygons is demonstrated compatible by the
    // same tape without substituting the contour by its box.
    let world = l_world_collider();
    let probe = tape_probe(CollisionFilter::permissive(LAYER_PLAYER).unwrap());
    let reports = run_baked_contact_tape(&world, &probe, &tape_centres()).unwrap();

    match assess_contact_destination(ContactDestination::BoundsOnly, &world, &probe, &reports) {
        CompatibilityVerdict::Blocked {
            destination,
            tick,
            reason,
        } => {
            assert_eq!(destination, ContactDestination::BoundsOnly);
            assert_eq!(
                tick,
                Some(1),
                "first divergence is the notch tick: {reason}"
            );
            assert!(reason.contains("BoundsOnly"), "{reason}");
            assert!(reason.contains("tick 1"), "{reason}");
        }
        other => panic!("BoundsOnly must be blocked, got {other:?}"),
    }

    match assess_contact_destination(ContactDestination::BakedPolygons, &world, &probe, &reports) {
        CompatibilityVerdict::Compatible {
            destination,
            contact_ticks,
            discriminating_ticks,
        } => {
            assert_eq!(destination, ContactDestination::BakedPolygons);
            assert_eq!(contact_ticks, vec![2]);
            assert_eq!(discriminating_ticks, vec![1]);
        }
        other => panic!("BakedPolygons must be compatible, got {other:?}"),
    }

    // Even without a divergent tick, BoundsOnly is blocked: geometry
    // is not consumed, so nothing is demonstrated.
    let piece_only = run_baked_contact_tape(&world, &probe, &[v(1.5, 1.0)]).unwrap();
    match assess_contact_destination(ContactDestination::BoundsOnly, &world, &probe, &piece_only) {
        CompatibilityVerdict::Blocked { tick, reason, .. } => {
            assert_eq!(tick, None, "{reason}");
            assert!(reason.contains("never read"), "{reason}");
        }
        other => panic!("BoundsOnly on piece-only tape must be blocked, got {other:?}"),
    }
    // And BakedPolygons without a notch tick demonstrates nothing.
    match assess_contact_destination(
        ContactDestination::BakedPolygons,
        &world,
        &probe,
        &piece_only,
    ) {
        CompatibilityVerdict::Blocked { reason, .. } => {
            assert!(reason.contains("notch"), "{reason}");
        }
        other => panic!("piece-only tape must not certify BakedPolygons, got {other:?}"),
    }
}

#[test]
fn tape_refuses_tampered_bake_and_invalid_probe() {
    // AC3 guard rails: geometry whose hash no longer matches cannot
    // be certified by a tape, and a degenerate probe fails typed.
    let mut world = l_world_collider();
    world.baked_polygons[0].points.push(v(3.0, 1.0));
    let probe = tape_probe(CollisionFilter::permissive(LAYER_PLAYER).unwrap());
    match run_baked_contact_tape(&world, &probe, &tape_centres()) {
        Err(PhysicsError::InvalidState(_)) => {}
        other => panic!("tampered bake must fail InvalidState, got {other:?}"),
    }
    assert!(matches!(
        BakedContactProbe::new(
            StableId::new("bad"),
            None,
            ColliderRole::Solid,
            PhysicsMaterial::default(),
            CollisionFilter::permissive(LAYER_PLAYER).unwrap(),
            v(0.0, 1.0),
        ),
        Err(PhysicsError::InvalidShape(_))
    ));
}

// ── TASK-800: simplify one contour + recalculate geometry ──

/// L-shaped contour (area 12: 4x2 foot + 2x2 post) with redundant
/// collinear points on every edge: simplification at tolerance 0.1
/// must drop them all, keeping exactly the 6 corners.
fn redundant_l_state(decompose: bool) -> PhysicsStudioState {
    let pts = vec![
        v(0.0, 0.0),
        v(1.0, 0.0),
        v(2.0, 0.0),
        v(3.0, 0.0),
        v(4.0, 0.0),
        v(4.0, 1.0),
        v(4.0, 2.0),
        v(3.0, 2.0),
        v(2.0, 2.0),
        v(2.0, 3.0),
        v(2.0, 4.0),
        v(1.0, 4.0),
        v(0.0, 4.0),
        v(0.0, 2.0),
    ];
    let sil = Silhouette {
        contours: vec![pts],
        fill_rule: FillRule::NonZero,
    };
    let collider = AuthoredCollider::bake(
        StableId::new("hero-collider"),
        None,
        ColliderRole::Solid,
        PhysicsMaterial::default(),
        CollisionFilter::permissive(LAYER_PLAYER).unwrap(),
        ColliderSource::Silhouette(sil),
        BakeOptions {
            simplify_tolerance: None,
            decompose_convex: decompose,
        },
    )
    .unwrap();
    let mut state = PhysicsStudioState::default();
    state.add_collider(collider).unwrap();
    state
}

#[test]
fn simplify_and_rebake_simplifies_contour_and_recalculates_atomically() {
    let mut state = redundant_l_state(true);
    let id = StableId::new("hero-collider");
    let before_hash = state.get_collider(&id).unwrap().bake_hash.clone();

    let footprint = state.simplify_and_rebake(&id, 0.1).unwrap();

    // Source contour actually simplified: 14 redundant points -> 6 corners.
    let after = state.get_collider(&id).unwrap();
    let contours = after.source_contours();
    assert_eq!(contours.len(), 1);
    assert_eq!(
        contours[0].len(),
        6,
        "collinear points dropped: {:?}",
        contours[0]
    );
    assert!(
        !after.is_stale(),
        "rebaked snapshot matches simplified source"
    );
    // Bake-time simplification cleared: baked == simplified source.
    assert_eq!(after.bake_options.simplify_tolerance, None);
    // Footprint describes the committed snapshot exactly.
    assert_eq!(footprint.collider, id);
    assert_eq!(footprint.bake_hash, after.bake_hash);
    // Redundant collinear points never changed the baked geometry:
    // the hash survives while the authored contour shrinks.
    assert_eq!(footprint.bake_hash, before_hash);
    let mut areas = footprint.piece_areas.clone();
    areas.sort_by(|a, b| a.total_cmp(b));
    // Hertel-Mehlhorn's deterministic partition of this L.
    assert_eq!(areas, vec![6.0, 6.0], "convex pieces of the L: {areas:?}");
    assert!(approx(footprint.total_area, 12.0, 1e-4));
    assert!(approx(after.area(), 12.0, 1e-4));
    assert_eq!(
        footprint.vertex_count,
        after
            .baked_polygons
            .iter()
            .map(|p| p.points.len())
            .sum::<usize>()
    );
    for piece in &after.baked_polygons {
        assert!(is_convex(&piece.points), "every baked piece is convex");
    }
    // One more read of the same state returns the same footprint hash:
    // the operation is deterministic on the same revision.
    let mut replay = redundant_l_state(true);
    let replay_fp = replay.simplify_and_rebake(&id, 0.1).unwrap();
    assert_eq!(replay_fp, footprint);
    assert_eq!(replay, state);
}

#[test]
fn simplify_and_rebake_refusals_write_nothing() {
    let id = StableId::new("hero-collider");

    // Negative tolerance: typed refusal, state byte-identical.
    let mut state = redundant_l_state(true);
    let before = state.clone();
    assert!(matches!(
        state.simplify_and_rebake(&id, -1.0),
        Err(PhysicsError::InvalidTolerance(_))
    ));
    assert_eq!(state, before, "invalid tolerance mutates nothing");

    // Collapsing tolerance: simplification fails loudly, state intact.
    assert!(state.simplify_and_rebake(&id, 100.0).is_err());
    assert_eq!(state, before, "collapsing simplification mutates nothing");

    // Unknown collider.
    assert!(matches!(
        state.simplify_and_rebake(&StableId::new("ghost"), 0.1),
        Err(PhysicsError::UnknownCollider(_))
    ));
    assert_eq!(state, before);

    // Parametric sources have no contour to simplify.
    let capsule = AuthoredCollider::bake(
        StableId::new("capsule-1"),
        None,
        ColliderRole::Solid,
        PhysicsMaterial::default(),
        CollisionFilter::permissive(LAYER_PLAYER).unwrap(),
        ColliderSource::Capsule {
            a: v(0.0, 0.0),
            b: v(2.0, 0.0),
            radius: 0.5,
            segments_per_cap: 4,
        },
        BakeOptions::default(),
    )
    .unwrap();
    let mut pstate = PhysicsStudioState::default();
    pstate.add_collider(capsule).unwrap();
    let pbefore = pstate.clone();
    assert!(matches!(
        pstate.simplify_and_rebake(&StableId::new("capsule-1"), 0.1),
        Err(PhysicsError::InvalidShape(_))
    ));
    assert_eq!(pstate, pbefore, "parametric refusal mutates nothing");
}
