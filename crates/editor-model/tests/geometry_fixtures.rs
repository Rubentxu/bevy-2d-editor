//! TASK-209 (composable-studio C03) acceptance fixtures: common
//! procedural geometry.
//!
//! Covers AC1 (degenerate shapes, winding, transforms; same geometry
//! as sprite mesh and collider; native execution — the Bevy materialization
//! witness is `editor-bevy --test geometry_mesh`) and the shared-contract
//! half of AC2 (pure serde types consumable by every surface; surface ops
//! themselves are NOT_RUN until a Studio consumer wires them — see the
//! `geometry` module docs).
//!
//! Run: `bld rust cargo test -p editor-model --test geometry_fixtures`

use editor_model::composition::{LocalPoint, Placement};
use editor_model::document::Vec2;
use editor_model::geometry::{
    Affine2D, CornerRadii, FillRule, GeometryError, Path2D, PathCommand, Silhouette, StrokeCap,
    StrokeJoin, StrokeOptions, Winding, normalize_winding, signed_area, stroke_polyline,
    winding_of,
};

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

fn approx(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

fn assert_mesh_valid(mesh: &editor_model::geometry::MeshGeometry) {
    assert_eq!(mesh.indices.len() % 3, 0, "indices must form triangles");
    for &idx in &mesh.indices {
        assert!(
            (idx as usize) < mesh.vertices.len(),
            "index {idx} out of bounds for {} vertices",
            mesh.vertices.len()
        );
    }
}

// ── Degenerate shapes: explicit errors, never silent garbage ─────────────

#[test]
fn empty_path_is_explicit_empty_error() {
    let path = Path2D::new();
    let subs = path
        .flatten(0.1)
        .expect("flatten of empty path is empty, not garbage");
    assert!(subs.is_empty());
    let sil = Silhouette::from_path(&path, 0.1).unwrap();
    assert_eq!(sil.validate(), Err(GeometryError::Empty));
    assert_eq!(sil.triangulate(), Err(GeometryError::Empty));
    assert_eq!(sil.to_collider_polygon(), Err(GeometryError::Empty));
}

#[test]
fn point_and_line_contours_are_degenerate() {
    let point = Path2D::from_points(&[v(1.0, 1.0)], true);
    let sil = Silhouette::from_path(&point, 0.1).unwrap();
    assert!(matches!(
        sil.triangulate(),
        Err(GeometryError::Degenerate(_))
    ));

    let line = Path2D::from_points(&[v(0.0, 0.0), v(4.0, 0.0)], true);
    let sil = Silhouette::from_path(&line, 0.1).unwrap();
    assert!(matches!(
        sil.triangulate(),
        Err(GeometryError::Degenerate(_))
    ));
}

#[test]
fn collinear_contour_is_degenerate_zero_area() {
    let path = Path2D::from_points(&[v(0.0, 0.0), v(1.0, 0.0), v(2.0, 0.0)], true);
    let sil = Silhouette::from_path(&path, 0.1).unwrap();
    assert!(matches!(
        sil.triangulate(),
        Err(GeometryError::Degenerate(_))
    ));
    assert_eq!(
        winding_of(&[v(0.0, 0.0), v(1.0, 0.0), v(2.0, 0.0)]),
        Winding::Degenerate
    );
}

#[test]
fn self_intersecting_bowtie_is_rejected_not_filled() {
    // Unequal lobes so signed area is non-zero and simplicity (not
    // degeneracy) is the rejecting rule.
    let path = Path2D::from_points(&[v(0.0, 0.0), v(3.0, 3.0), v(3.0, 0.0), v(0.0, 1.0)], true);
    let sil = Silhouette::from_path(&path, 0.1).unwrap();
    assert!(sil.is_self_intersecting());
    assert_eq!(sil.validate(), Err(GeometryError::SelfIntersecting));
    assert_eq!(sil.triangulate(), Err(GeometryError::SelfIntersecting));
    assert_eq!(
        sil.to_collider_polygon(),
        Err(GeometryError::SelfIntersecting)
    );
}

#[test]
fn non_finite_coordinates_are_rejected() {
    let bad = Path2D::rect(v(0.0, 0.0), v(f32::NAN, 3.0));
    assert_eq!(bad.flatten(0.1), Err(GeometryError::NonFinite));
    let sil = Silhouette {
        contours: vec![vec![
            v(0.0, 0.0),
            v(4.0, 0.0),
            v(4.0, f32::INFINITY),
            v(0.0, 3.0),
        ]],
        fill_rule: FillRule::NonZero,
    };
    assert_eq!(sil.validate(), Err(GeometryError::NonFinite));
}

#[test]
fn invalid_tolerance_and_degenerate_primitives_are_errors() {
    let rect = Path2D::rect(v(0.0, 0.0), v(4.0, 3.0));
    assert!(matches!(
        rect.flatten(0.0),
        Err(GeometryError::InvalidTolerance(_))
    ));
    assert!(matches!(
        rect.flatten(f32::NAN),
        Err(GeometryError::InvalidTolerance(_))
    ));
    assert!(matches!(
        Path2D::regular_polygon(v(0.0, 0.0), 5.0, 2, 0.0),
        Err(GeometryError::Degenerate(_))
    ));
    assert!(matches!(
        Path2D::star(v(0.0, 0.0), 5.0, 2.0, 1, 0.0),
        Err(GeometryError::Degenerate(_))
    ));
}

// ── Primitives: known areas, bounds, containment ─────────────────────────

#[test]
fn rect_primitive_area_bounds_perimeter_containment() {
    let sil = Silhouette::from_path(&Path2D::rect(v(0.0, 0.0), v(4.0, 3.0)), 0.1).unwrap();
    assert!(approx(sil.area(), 12.0, 1e-4), "area {}", sil.area());
    assert!(approx(sil.perimeter(), 14.0, 1e-4));
    let b = sil.bounds().unwrap();
    assert!(approx(b.min.x, 0.0, 1e-6) && approx(b.min.y, 0.0, 1e-6));
    assert!(approx(b.max.x, 4.0, 1e-6) && approx(b.max.y, 3.0, 1e-6));
    assert!(sil.contains_point(v(2.0, 1.5)));
    assert!(!sil.contains_point(v(5.0, 1.5)));
    assert!(!sil.contains_point(v(2.0, -0.5)));
}

#[test]
fn circle_and_regular_polygon_known_areas() {
    let circle = Silhouette::from_path(&Path2D::circle(v(0.0, 0.0), 10.0), 0.01).unwrap();
    let expected = std::f32::consts::PI * 100.0;
    assert!(
        approx(circle.area(), expected, expected * 0.015),
        "circle area {} vs pi*r^2 {expected}",
        circle.area()
    );
    let b = circle.bounds().unwrap();
    assert!(approx(b.max.x, 10.0, 0.02) && approx(b.min.y, -10.0, 0.02));

    // Regular pentagon, circumradius 2: A = (5/2) R^2 sin(72°).
    let pent = Path2D::regular_polygon(v(0.0, 0.0), 2.0, 5, 0.0).unwrap();
    let sil = Silhouette::from_path(&pent, 0.1).unwrap();
    let expected = 2.5 * 4.0 * (72f32.to_radians()).sin();
    assert!(
        approx(sil.area(), expected, 1e-3),
        "{} vs {expected}",
        sil.area()
    );
    let mesh = sil.triangulate().unwrap();
    assert_mesh_valid(&mesh);
    assert!(approx(mesh.area(), sil.area(), 1e-3));
}

#[test]
fn concave_star_triangulates_to_its_shoelace_area() {
    let star = Path2D::star(v(0.0, 0.0), 10.0, 4.0, 5, 0.3).unwrap();
    let sil = Silhouette::from_path(&star, 0.1).unwrap();
    sil.validate().unwrap();
    let mesh = sil.triangulate().unwrap();
    assert_mesh_valid(&mesh);
    assert!(
        approx(mesh.area(), sil.area(), 1e-3),
        "{} vs {}",
        mesh.area(),
        sil.area()
    );
    // A spike interior point is inside the star; a notch point between
    // spikes (past the inner radius along a valley direction) is not.
    assert!(sil.contains_point(v(9.0 * 0.3f32.cos(), 9.0 * 0.3f32.sin())));
}

#[test]
fn ellipse_bounds_are_exact_at_extremes() {
    let sil = Silhouette::from_path(&Path2D::ellipse(v(1.0, 2.0), v(5.0, 3.0)), 0.01).unwrap();
    let b = sil.bounds().unwrap();
    assert!(approx(b.min.x, -4.0, 0.02) && approx(b.max.x, 6.0, 0.02));
    assert!(approx(b.min.y, -1.0, 0.02) && approx(b.max.y, 5.0, 0.02));
    let expected = std::f32::consts::PI * 15.0;
    assert!(approx(sil.area(), expected, expected * 0.015));
}

#[test]
fn cubic_flattening_hits_known_curve_points() {
    // Cubic (0,0) C(0,10)(10,10) (10,0): B(0.5) = (5, 7.5) exactly.
    let mut path = Path2D::new();
    path.move_to(v(0.0, 0.0));
    path.cubic_to(v(0.0, 10.0), v(10.0, 10.0), v(10.0, 0.0));
    let subs = path.flatten(0.05).unwrap();
    let pts = &subs[0].points;
    assert_eq!(pts[0], v(0.0, 0.0));
    assert_eq!(*pts.last().unwrap(), v(10.0, 0.0));
    let best = pts
        .iter()
        .map(|p| ((p.x - 5.0).powi(2) + (p.y - 7.5).powi(2)).sqrt())
        .fold(f32::INFINITY, f32::min);
    assert!(
        best < 0.2,
        "nearest flattened point to B(0.5) is {best} away"
    );
}

#[test]
fn catmull_rom_passes_through_control_points() {
    let ctrl = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0), v(20.0, 10.0)];
    let path = Path2D::from_catmull_rom(&ctrl, false);
    let subs = path.flatten(0.05).unwrap();
    let pts = &subs[0].points;
    for c in &ctrl {
        let best = pts
            .iter()
            .map(|p| ((p.x - c.x).powi(2) + (p.y - c.y).powi(2)).sqrt())
            .fold(f32::INFINITY, f32::min);
        assert!(best < 1e-3, "control point {c:?} missed by {best}");
    }
    // Closed spline through a square: bows outward slightly, still
    // simple, triangulable, contains the center.
    let square = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0), v(0.0, 10.0)];
    let closed = Path2D::from_catmull_rom(&square, true);
    let sil = Silhouette::from_path(&closed, 0.05).unwrap();
    sil.validate().unwrap();
    assert!(sil.contains_point(v(5.0, 5.0)));
    // Each edge bows outward by 1.25 (midpoint offset), adding
    // ≈8–9 area units per side over the 100-unit square.
    assert!(
        sil.area() > 120.0 && sil.area() < 150.0,
        "area {}",
        sil.area()
    );
    let mesh = sil.triangulate().unwrap();
    assert!(approx(mesh.area(), sil.area(), 1e-2));
}

// ── Winding: CW/CCW normalize to the same valid output ───────────────────

#[test]
fn cw_and_ccw_inputs_normalize_identically() {
    let ccw = [v(0.0, 0.0), v(4.0, 0.0), v(4.0, 3.0), v(0.0, 3.0)];
    let mut cw = ccw;
    cw.reverse();
    assert_eq!(winding_of(&ccw), Winding::Ccw);
    assert_eq!(winding_of(&cw), Winding::Cw);
    assert!(signed_area(&normalize_winding(&cw, Winding::Ccw)) > 0.0);

    for pts in [&ccw, &cw] {
        let sil = Silhouette::single(pts.to_vec(), FillRule::NonZero);
        let norm = sil.normalized();
        assert!(
            signed_area(&norm.contours[0]) > 0.0,
            "normalized outer must be CCW"
        );
        assert!(approx(norm.area(), 12.0, 1e-4));
        let mesh = sil.triangulate().unwrap();
        assert_mesh_valid(&mesh);
        assert!(approx(mesh.area(), 12.0, 1e-4), "mesh area {}", mesh.area());
        let collider = sil.to_collider_polygon().unwrap();
        assert!(collider.signed_area() > 0.0, "collider must be CCW");
        assert!(approx(collider.area(), 12.0, 1e-4));
    }
    // Same contour set regardless of input winding.
    let mut a = ccw.to_vec();
    let mut b = cw.to_vec();
    let key = |p: &Vec2| (p.x.to_bits(), p.y.to_bits());
    a.sort_by_key(key);
    b.sort_by_key(key);
    assert_eq!(a, b);
}

// ── Transforms: known values + C01 Placement tie ─────────────────────────

#[test]
fn affine_translate_scale_rotate_known_values() {
    let rect = Path2D::rect(v(0.0, 0.0), v(4.0, 3.0));
    let sil = Silhouette::from_path(&rect, 0.1).unwrap();

    let moved = Affine2D::translation(v(5.0, -2.0)).apply_to_silhouette(&sil);
    let b = moved.bounds().unwrap();
    assert!(approx(b.min.x, 5.0, 1e-6) && approx(b.min.y, -2.0, 1e-6));
    assert!(approx(b.max.x, 9.0, 1e-6) && approx(b.max.y, 1.0, 1e-6));
    assert!(approx(moved.area(), 12.0, 1e-4));

    let scaled = Affine2D::scale(v(2.0, 3.0)).apply_to_silhouette(&sil);
    let b = scaled.bounds().unwrap();
    assert!(approx(b.max.x, 8.0, 1e-6) && approx(b.max.y, 9.0, 1e-6));
    assert!(approx(scaled.area(), 72.0, 1e-3));

    // 90° CCW about the origin: (x, y) -> (-y, x).
    let half_pi = std::f32::consts::FRAC_PI_2;
    let rotated = Affine2D::rotation_rad(half_pi).apply_to_silhouette(&sil);
    let b = rotated.bounds().unwrap();
    assert!(approx(b.min.x, -3.0, 1e-4) && approx(b.max.x, 0.0, 1e-4));
    assert!(approx(b.min.y, 0.0, 1e-4) && approx(b.max.y, 4.0, 1e-4));

    // 180° about the rect's own center keeps its bounds.
    let spun =
        Affine2D::rotation_about(v(2.0, 1.5), std::f32::consts::PI).apply_to_silhouette(&sil);
    let b = spun.bounds().unwrap();
    assert!(approx(b.min.x, 0.0, 1e-4) && approx(b.max.x, 4.0, 1e-4));
    assert!(approx(b.min.y, 0.0, 1e-4) && approx(b.max.y, 3.0, 1e-4));
}

#[test]
fn affine_inverse_roundtrip_and_singular_rejection() {
    let m = Affine2D::translation(v(3.0, 4.0))
        .compose(&Affine2D::rotation_rad(0.7))
        .compose(&Affine2D::scale(v(2.0, 0.5)));
    let p = v(1.25, -2.5);
    let back = m.inverse().unwrap().apply(m.apply(p));
    assert!(approx(back.x, p.x, 1e-4) && approx(back.y, p.y, 1e-4));
    assert!(m.inverse().unwrap().determinant() > 0.0);
    assert_eq!(
        Affine2D::scale(v(0.0, 1.0)).inverse(),
        Err(GeometryError::Degenerate(
            "non-invertible affine transform (determinant 0)".to_string()
        ))
    );
}

#[test]
fn mirroring_flips_winding_then_collider_normalizes() {
    let sil = Silhouette::from_path(&Path2D::rect(v(0.0, 0.0), v(4.0, 3.0)), 0.1).unwrap();
    let mirrored = Affine2D::scale(v(-1.0, 1.0)).apply_to_silhouette(&sil);
    assert!(Affine2D::scale(v(-1.0, 1.0)).determinant() < 0.0);
    assert!(signed_area(&mirrored.contours[0]) < 0.0);
    let collider = mirrored.to_collider_polygon().unwrap();
    assert!(collider.signed_area() > 0.0);
    assert!(approx(collider.area(), 12.0, 1e-4));
    let mesh = mirrored.triangulate().unwrap();
    assert!(approx(mesh.area(), 12.0, 1e-4));
}

#[test]
fn placement_transform_matches_c01_point_mapping() {
    // C01 contract: Local -> World through Placement::to_world.
    let placement = Placement {
        translation: v(10.0, 20.0),
        rotation_rad: std::f32::consts::FRAC_PI_2,
        scale: v(2.0, 2.0),
    };
    let local = LocalPoint::new(1.0, 0.0);
    let world = placement.to_world(local);
    // R(90°) * (2*1, 0) + (10, 20) = (10, 22).
    assert!(approx(world.x, 10.0, 1e-4) && approx(world.y, 22.0, 1e-4));

    // The geometry affine is the same mapping on plain Vec2 points.
    let affine = Affine2D::from_placement(&placement);
    let mapped: Vec2 = affine.apply(local.into());
    assert!(approx(mapped.x, world.x, 1e-5) && approx(mapped.y, world.y, 1e-5));

    // Whole-silhouette placement: bounds center lands where C01 puts
    // the corresponding LocalPoint.
    let sil = Silhouette::from_path(&Path2D::rect(v(-2.0, -1.5), v(4.0, 3.0)), 0.1).unwrap();
    let placed = sil.transformed_by_placement(&placement);
    let center_world = placement.to_world(LocalPoint::new(0.0, 0.0));
    let bc = placed.bounds().unwrap().center();
    assert!(approx(bc.x, center_world.x, 1e-4) && approx(bc.y, center_world.y, 1e-4));
    assert!(
        approx(placed.area(), 12.0 * 4.0, 1e-3),
        "scale 2x2 area {}",
        placed.area()
    );

    // C01 point conversions round-trip through Vec2.
    let lp: LocalPoint = v(3.0, 4.0).into();
    assert_eq!(lp, LocalPoint::new(3.0, 4.0));
    assert_eq!(Vec2::from(lp), v(3.0, 4.0));
}

// ── Same geometry → coherent mesh and collider ───────────────────────────

#[test]
fn rounded_rect_mesh_and_collider_share_one_outline() {
    let path = Path2D::rounded_rect(v(0.0, 0.0), v(10.0, 6.0), CornerRadii::uniform(2.0));
    let sil = Silhouette::from_path(&path, 0.01).unwrap();
    let mesh = sil.triangulate().unwrap();
    let collider = sil.to_collider_polygon().unwrap();

    assert_mesh_valid(&mesh);
    // Mesh vertices are exactly the collider outline, same order:
    // one cleaned+normalized contour feeds both derivations.
    assert_eq!(mesh.vertices, collider.points);
    assert_eq!(mesh.vertices, sil.normalized().contours[0]);
    // Simple polygon: n-2 triangles.
    assert_eq!(mesh.indices.len(), (mesh.vertices.len() - 2) * 3);
    assert!(approx(mesh.area(), sil.area(), sil.area() * 1e-4));
    assert!(approx(collider.area(), sil.area(), 1e-4));
    assert!(collider.signed_area() > 0.0);
    let b = collider.bounds().unwrap();
    assert!(approx(b.min.x, 0.0, 0.01) && approx(b.max.x, 10.0, 0.01));
    assert!(approx(b.min.y, 0.0, 0.01) && approx(b.max.y, 6.0, 0.01));
    // Square corners would be (0,0)-ish; rounded corner cuts them off.
    assert!(!collider.contains_point(v(0.05, 0.05)));
    assert!(collider.contains_point(v(5.0, 3.0)));
}

#[test]
fn ellipse_mesh_and_collider_share_one_outline() {
    let path = Path2D::ellipse(v(0.0, 0.0), v(6.0, 4.0));
    let sil = Silhouette::from_path(&path, 0.01).unwrap();
    let mesh = sil.triangulate().unwrap();
    let collider = sil.to_collider_polygon().unwrap();
    assert_eq!(mesh.vertices, collider.points);
    assert!(approx(mesh.area(), collider.area(), 1e-3));
}

#[test]
fn holed_silhouette_triangulates_but_collider_refuses_holes() {
    // Donut: outer rect 10x10 with a 4x4 hole.
    let mut path = Path2D::new();
    path.move_to(v(0.0, 0.0))
        .line_to(v(10.0, 0.0))
        .line_to(v(10.0, 10.0))
        .line_to(v(0.0, 10.0))
        .close_path()
        .move_to(v(3.0, 3.0))
        .line_to(v(7.0, 3.0))
        .line_to(v(7.0, 7.0))
        .line_to(v(3.0, 7.0))
        .close_path();
    let sil = Silhouette::from_path(&path, 0.1).unwrap();
    assert!(approx(sil.area(), 84.0, 1e-3), "donut area {}", sil.area());
    assert!(sil.contains_point(v(1.0, 1.0)));
    assert!(
        !sil.contains_point(v(5.0, 5.0)),
        "hole center must be outside"
    );
    let mesh = sil.triangulate().unwrap();
    assert_mesh_valid(&mesh);
    assert!(
        approx(mesh.area(), 84.0, 1e-3),
        "mesh donut area {}",
        mesh.area()
    );
    assert!(matches!(
        sil.to_collider_polygon(),
        Err(GeometryError::UnsupportedTopology(_))
    ));
    assert!(matches!(
        sil.to_collider_polygons(),
        Err(GeometryError::UnsupportedTopology(_))
    ));
}

#[test]
fn donut_circles_bridge_and_triangulate() {
    let mut path = Path2D::circle(v(0.0, 0.0), 10.0);
    path.commands
        .extend(Path2D::circle(v(0.0, 0.0), 4.0).commands);
    let sil = Silhouette::from_path(&path, 0.01).unwrap();
    let mesh = sil.triangulate().unwrap();
    assert_mesh_valid(&mesh);
    let expected = std::f32::consts::PI * (100.0 - 16.0);
    assert!(
        approx(mesh.area(), expected, expected * 0.02),
        "donut mesh area {} vs {expected}",
        mesh.area()
    );
    assert!(approx(mesh.area(), sil.area(), sil.area() * 0.01));
}

// ── Stroke → silhouette ──────────────────────────────────────────────────

#[test]
fn straight_stroke_butt_square_round_caps() {
    let pts = [v(0.0, 0.0), v(10.0, 0.0)];
    let butt = stroke_polyline(&pts, false, &StrokeOptions::new(2.0)).unwrap();
    assert!(approx(butt.area(), 20.0, 1e-4), "butt area {}", butt.area());
    let b = butt.bounds().unwrap();
    assert!(approx(b.min.x, 0.0, 1e-6) && approx(b.max.x, 10.0, 1e-6));
    assert!(approx(b.min.y, -1.0, 1e-6) && approx(b.max.y, 1.0, 1e-6));

    let square = stroke_polyline(
        &pts,
        false,
        &StrokeOptions {
            cap: StrokeCap::Square,
            ..StrokeOptions::new(2.0)
        },
    )
    .unwrap();
    assert!(
        approx(square.area(), 24.0, 1e-4),
        "square area {}",
        square.area()
    );
    let b = square.bounds().unwrap();
    assert!(approx(b.min.x, -1.0, 1e-6) && approx(b.max.x, 11.0, 1e-6));

    let round = stroke_polyline(
        &pts,
        false,
        &StrokeOptions {
            cap: StrokeCap::Round,
            ..StrokeOptions::new(2.0)
        },
    )
    .unwrap();
    let expected = 20.0 + std::f32::consts::PI;
    assert!(
        approx(round.area(), expected, 0.2),
        "round area {} vs {expected}",
        round.area()
    );
    let b = round.bounds().unwrap();
    assert!(approx(b.min.x, -1.0, 1e-4) && approx(b.max.x, 11.0, 1e-4));
    // Round cap tip is on the silhouette; just past it is outside.
    assert!(round.contains_point(v(-0.99, 0.0)));
    assert!(!round.contains_point(v(-1.05, 0.0)));
}

#[test]
fn l_stroke_miter_bevel_and_inner_trim() {
    let pts = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0)];
    let miter = stroke_polyline(&pts, false, &StrokeOptions::new(2.0)).unwrap();
    assert!(miter.contains_point(v(5.0, 0.0)));
    assert!(miter.contains_point(v(10.0, 5.0)));
    assert!(miter.contains_point(v(10.9, -0.9)), "miter spike region");
    assert!(
        !miter.contains_point(v(8.9, 1.1)),
        "inner notch stays empty"
    );
    assert!(!miter.contains_point(v(11.5, 0.0)));

    let bevel = stroke_polyline(
        &pts,
        false,
        &StrokeOptions {
            join: StrokeJoin::Bevel,
            ..StrokeOptions::new(2.0)
        },
    )
    .unwrap();
    // Bevel cuts exactly the miter triangle (legs 1x1 → area 0.5).
    assert!(
        approx(miter.area() - bevel.area(), 0.5, 1e-3),
        "miter {} bevel {}",
        miter.area(),
        bevel.area()
    );
    assert!(!bevel.contains_point(v(10.9, -0.9)));

    let round = stroke_polyline(
        &pts,
        false,
        &StrokeOptions {
            join: StrokeJoin::Round,
            ..StrokeOptions::new(2.0)
        },
    )
    .unwrap();
    assert!(round.area() < miter.area() && round.area() > bevel.area());
}

#[test]
fn closed_square_stroke_is_a_ring() {
    let pts = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0), v(0.0, 10.0)];
    let ring = stroke_polyline(&pts, true, &StrokeOptions::new(2.0)).unwrap();
    // Outer 12x12 minus inner 8x8.
    assert!(approx(ring.area(), 80.0, 1e-3), "ring area {}", ring.area());
    assert!(ring.contains_point(v(0.0, 5.0)));
    assert!(!ring.contains_point(v(5.0, 5.0)), "ring hole must be empty");
    let mesh = ring.triangulate().unwrap();
    assert!(approx(mesh.area(), 80.0, 1e-3));
}

#[test]
fn curved_path_stroke_from_path2d() {
    let mut path = Path2D::new();
    path.move_to(v(0.0, 0.0));
    path.quad_to(v(5.0, 10.0), v(10.0, 0.0));
    let sil = path
        .stroke_silhouette(0.05, &StrokeOptions::new(1.0))
        .unwrap();
    assert!(sil.area() > 0.0);
    // Curve midpoint B(0.5) = (5,5) is the stroke centerline.
    assert!(sil.contains_point(v(5.0, 5.0)));
    assert!(!sil.contains_point(v(5.0, 8.0)));
    let mesh = sil.triangulate().unwrap();
    assert_mesh_valid(&mesh);
}

#[test]
fn stroke_rejects_invalid_parameters_and_degenerate_input() {
    let pts = [v(0.0, 0.0), v(10.0, 0.0)];
    assert!(matches!(
        stroke_polyline(&pts, false, &StrokeOptions::new(0.0)),
        Err(GeometryError::InvalidStroke(_))
    ));
    assert!(matches!(
        stroke_polyline(&pts, false, &StrokeOptions::new(f32::NAN)),
        Err(GeometryError::InvalidStroke(_))
    ));
    assert!(matches!(
        stroke_polyline(&[v(1.0, 1.0)], false, &StrokeOptions::new(1.0)),
        Err(GeometryError::Degenerate(_))
    ));
    assert!(matches!(
        stroke_polyline(&[v(1.0, 1.0), v(1.0, 1.0)], false, &StrokeOptions::new(1.0)),
        Err(GeometryError::Degenerate(_))
    ));
}

// ── Serde roundtrip (every surface can carry these verbatim) ─────────────

#[test]
fn path_and_silhouette_serde_roundtrip() {
    let mut path = Path2D::new();
    path.move_to(v(0.0, 0.0))
        .line_to(v(4.0, 0.0))
        .quad_to(v(5.0, 1.0), v(4.0, 3.0))
        .cubic_to(v(3.0, 4.0), v(1.0, 4.0), v(0.0, 3.0))
        .close_path();
    let json = serde_json::to_string(&path).unwrap();
    let back: Path2D = serde_json::from_str(&json).unwrap();
    assert_eq!(path, back);

    let sil = Silhouette::from_path(&path, 0.1).unwrap();
    let json = serde_json::to_string(&sil).unwrap();
    let back: Silhouette = serde_json::from_str(&json).unwrap();
    assert_eq!(sil, back);

    // Raw command spelling is stable (snake_case tags) — adapters and
    // fixtures written against JSON keep working.
    let rect_json = serde_json::to_string(&Path2D::rect(v(0.0, 0.0), v(1.0, 1.0))).unwrap();
    assert!(rect_json.contains("\"move_to\""), "{rect_json}");
    assert!(rect_json.contains("\"close\""), "{rect_json}");
    let _ = PathCommand::Close; // variant exercised via fixtures above
}
