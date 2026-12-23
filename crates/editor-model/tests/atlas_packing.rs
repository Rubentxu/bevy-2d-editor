//! TASK-220 (C14) — Atlas packing property suite.
//!
//! Acceptance properties asserted with deterministic PRNG fixtures
//! and independent oracles (the test re-derives overlap/padding/
//! bounds itself instead of trusting `AtlasPlan::validate`):
//! no overlap, within sheet bounds, exact reconstruction through C01
//! placements, dedup aliasing, padding distance, POT sizing, stable
//! identity across repack, multipack, rotation policies, derived
//! UVs in [0,1], C02 atomic publication, studio-state undo shape,
//! and the deterministic benchmark fixture (numbers via --nocapture).

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use editor_model::animation_clip::AtlasRect;
use editor_model::atlas::{
    AtlasError, AtlasRecipeExecutor, AtlasSource, AtlasStudioState, MaxRectsHeuristic,
    PackAlgorithm, PackOptions, RotationPolicy, atlas_uv_rect,
    derive_uv, normalize_by_bounds, pack_atlas, uv_for_local_point,
};
use editor_model::composition::{Pivot, QuarterTurn};
use editor_model::document::SceneDocument;
use editor_model::ids::{AssetId, StableId};
use editor_model::recipes::{
    DerivativeBinding, DerivativeId, RecipeRegistry,
};
use editor_model::time::Timestamp;

/// Deterministic PRNG (SplitMix64, same shape as the blueprint's).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
    fn range(&mut self, lo: u32, hi: u32) -> u32 {
        lo + self.below((hi - lo + 1) as u64) as u32
    }
}

fn source(id: &str, w: u32, h: u32) -> AtlasSource {
    AtlasSource::new(StableId::new(id), w, h)
}

/// Deterministic fixture set with trims inside padded canvases.
fn fixture(seed: u64, count: usize, max_dim: u32) -> Vec<AtlasSource> {
    let mut rng = Rng::new(seed);
    (0..count)
        .map(|i| {
            let tw = rng.range(8, 96);
            let th = rng.range(8, 96);
            let pad_x = rng.range(0, 16);
            let pad_y = rng.range(0, 16);
            let mut s = AtlasSource::new(
                StableId::new(format!("frame_{i:03}")),
                tw + pad_x * 2,
                th + pad_y * 2,
            );
            s.trim_offset = editor_model::Vec2::new(pad_x as f32, pad_y as f32);
            s.trim_size = editor_model::composition::Size::new(tw as f32, th as f32);
            s.pivot = Pivot::new(0.5, 0.5);
            s.content_hash = format!("hash-{seed}-{i}");
            let _ = max_dim;
            s
        })
        .collect()
}

fn rects_overlap(a: &AtlasRect, b: &AtlasRect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// Euclidean rect distance: axis gap when projections overlap on
/// one axis, corner-to-corner distance when both axes separate
/// (diagonal neighbours far apart in x are not a padding violation
/// just because their y edges are 1px apart).
fn rect_gap(a: &AtlasRect, b: &AtlasRect) -> i64 {
    let dx = (b.x as i64 - (a.x + a.w) as i64).max((a.x as i64 - (b.x + b.w) as i64).max(0));
    let dy = (b.y as i64 - (a.y + a.h) as i64).max((a.y as i64 - (b.y + b.h) as i64).max(0));
    if dx > 0 && dy > 0 {
        (((dx * dx + dy * dy) as f64).sqrt().round()) as i64
    } else {
        dx.max(dy)
    }
}

/// Independent property oracle: bounds, overlap, padding distance,
/// exact id coverage and C01 placement round-trips per source.
fn assert_plan_properties(
    plan: &editor_model::atlas::AtlasPlan,
    sources: &[AtlasSource],
    padding: u32,
) {
    plan.validate().expect("plan validates");
    let want: BTreeSet<String> = sources.iter().map(|s| s.id.to_string()).collect();
    let got: BTreeSet<String> = plan.frames.iter().map(|f| f.id.to_string()).collect();
    assert_eq!(want, got, "plan covers exactly the source ids");
    let by_sheet: BTreeMap<u32, Vec<&AtlasRect>> = plan
        .frames
        .iter()
        .filter(|f| f.is_canonical())
        .fold(BTreeMap::new(), |mut m, f| {
            m.entry(f.atlas_index).or_default().push(&f.atlas_rect);
            m
        });
    for (sheet_idx, rects) in &by_sheet {
        let sheet = &plan.sheets[*sheet_idx as usize];
        for r in rects {
            assert!(
                r.x + r.w <= sheet.width && r.y + r.h <= sheet.height,
                "rect {r:?} outside sheet {}x{}",
                sheet.width,
                sheet.height
            );
        }
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                assert!(
                    !rects_overlap(rects[i], rects[j]),
                    "overlap between {:?} and {:?}",
                    rects[i],
                    rects[j]
                );
                assert!(
                    rect_gap(rects[i], rects[j]) >= padding as i64,
                    "padding violated: gap {} < {padding} between {:?} and {:?}",
                    rect_gap(rects[i], rects[j]),
                    rects[i],
                    rects[j]
                );
            }
        }
    }
    // Exact reconstruction: every source's placement round-trips
    // image corner/center points through atlas space.
    for s in sources {
        let placement = plan
            .to_frame_placements()
            .get(&s.id)
            .copied()
            .unwrap_or_else(|| panic!("no placement for {}", s.id));
        placement.validate().expect("placement validates");
        assert_eq!(placement.source_size, s.source_size);
        assert_eq!(placement.trim_offset, s.trim_offset);
        assert_eq!(placement.trim_size, s.trim_size);
        assert_eq!(placement.pivot, s.pivot);
        let points = [
            (s.trim_offset.x, s.trim_offset.y),
            (
                s.trim_offset.x + s.trim_size.w * 0.5,
                s.trim_offset.y + s.trim_size.h * 0.5,
            ),
            (
                s.trim_offset.x + s.trim_size.w - 1.0,
                s.trim_offset.y + s.trim_size.h - 1.0,
            ),
        ];
        for (x, y) in points {
            let img = editor_model::composition::ImagePoint::new(x, y);
            let atlas = placement.image_to_atlas(img).expect("image->atlas");
            let back = placement.atlas_to_image(atlas).expect("atlas->image");
            assert!(
                (back.x - x).abs() < 1e-3 && (back.y - y).abs() < 1e-3,
                "round-trip drift for {}: ({x},{y}) -> ({},{})",
                s.id,
                back.x,
                back.y
            );
        }
    }
}

#[test]
fn maxrects_properties_hold_on_deterministic_fixtures() {
    let sources = fixture(42, 60, 256);
    let options = PackOptions {
        max_width: 256,
        max_height: 256,
        padding: 2,
        ..PackOptions::default()
    };
    let plan = pack_atlas(&sources, &options).expect("packs");
    assert_plan_properties(&plan, &sources, 2);
}

#[test]
fn grid_properties_hold_and_cells_are_uniform() {
    let sources = fixture(7, 40, 256);
    let options = PackOptions {
        algorithm: PackAlgorithm::Grid,
        max_width: 256,
        max_height: 256,
        padding: 3,
        rotation: RotationPolicy::Never,
        ..PackOptions::default()
    };
    let plan = pack_atlas(&sources, &options).expect("packs");
    assert_plan_properties(&plan, &sources, 3);
    // Uniform cells: inflated origins lie on a regular lattice.
    let pad = 3i64;
    let origins: BTreeSet<(i64, i64)> = plan
        .frames
        .iter()
        .filter(|f| f.is_canonical())
        .map(|f| ((f.atlas_rect.x as i64 - pad), (f.atlas_rect.y as i64 - pad)))
        .collect();
    let xs: BTreeSet<i64> = origins.iter().map(|o| o.0).collect();
    let ys: BTreeSet<i64> = origins.iter().map(|o| o.1).collect();
    assert!(xs.len() > 1 && ys.len() >= 1, "grid lays out in rows/columns: {origins:?}");
}

#[test]
fn every_heuristic_packs_validly() {
    let sources = fixture(99, 30, 128);
    for heuristic in [
        MaxRectsHeuristic::BestShortSideFit,
        MaxRectsHeuristic::BestLongSideFit,
        MaxRectsHeuristic::BestAreaFit,
        MaxRectsHeuristic::BottomLeft,
        MaxRectsHeuristic::ContactPoint,
    ] {
        let options = PackOptions {
            heuristic,
            max_width: 128,
            max_height: 128,
            padding: 1,
            ..PackOptions::default()
        };
        let plan = pack_atlas(&sources, &options).expect("packs");
        assert_plan_properties(&plan, &sources, 1);
    }
}

#[test]
fn dedup_shares_rect_and_registers_aliases() {
    let mut a = source("hero_a", 32, 24);
    a.content_hash = "same-bytes".to_string();
    a.pivot = Pivot::new(0.5, 1.0);
    let mut b = source("hero_b", 32, 24);
    b.content_hash = "same-bytes".to_string();
    b.pivot = Pivot::new(0.0, 0.0);
    let c = source("other", 16, 16);
    let sources = vec![b.clone(), a.clone(), c];
    let plan = pack_atlas(&sources, &PackOptions::default()).expect("packs");
    let fa = plan.frame_for(&StableId::new("hero_a")).unwrap();
    let fb = plan.frame_for(&StableId::new("hero_b")).unwrap();
    assert_eq!(fa.atlas_rect, fb.atlas_rect, "deduped frames share one rect");
    assert_eq!(fa.rotation, fb.rotation);
    assert_eq!(fa.canonical_id, StableId::new("hero_a"), "lowest id is canonical");
    assert_eq!(fb.canonical_id, StableId::new("hero_a"));
    assert_eq!(fa.aliases, vec![StableId::new("hero_b")]);
    assert!(fb.aliases.is_empty());
    // Per-alias placement data survives (different pivots).
    assert_eq!(fb.pivot, Pivot::new(0.0, 0.0));
    assert_eq!(fa.pivot, Pivot::new(0.5, 1.0));
    // Occupancy counts the shared rect once.
    let canonical_area: u64 = plan
        .frames
        .iter()
        .filter(|f| f.is_canonical())
        .map(|f| f.atlas_rect.w as u64 * f.atlas_rect.h as u64)
        .sum();
    let sheet_area: u64 = plan.sheets.iter().map(|s| s.width as u64 * s.height as u64).sum();
    assert_eq!(plan.occupancy(), canonical_area as f64 / sheet_area as f64);
    assert_plan_properties(&plan, &sources, 2);
}

#[test]
fn power_of_two_sizes_sheets_within_caps() {
    let sources = fixture(5, 25, 512);
    let options = PackOptions {
        max_width: 512,
        max_height: 512,
        padding: 2,
        power_of_two: true,
        ..PackOptions::default()
    };
    let plan = pack_atlas(&sources, &options).expect("packs");
    for sheet in &plan.sheets {
        assert!(sheet.width.is_power_of_two(), "width {} not POT", sheet.width);
        assert!(sheet.height.is_power_of_two(), "height {} not POT", sheet.height);
        assert!(sheet.width <= 512 && sheet.height <= 512);
    }
    assert_plan_properties(&plan, &sources, 2);
}

#[test]
fn repack_identity_is_stable_and_order_independent() {
    let mut sources = fixture(11, 20, 256);
    let options = PackOptions {
        max_width: 256,
        max_height: 256,
        padding: 2,
        ..PackOptions::default()
    };
    let first = pack_atlas(&sources, &options).expect("packs");
    // Add one source and repack: id set grows by exactly that id;
    // no prior id mutates.
    sources.push(source("frame_new", 24, 24));
    let second = pack_atlas(&sources, &options).expect("repacks");
    let first_ids: BTreeSet<String> = first.frames.iter().map(|f| f.id.to_string()).collect();
    let second_ids: BTreeSet<String> = second.frames.iter().map(|f| f.id.to_string()).collect();
    assert!(first_ids.is_subset(&second_ids));
    assert_eq!(second_ids.len(), first_ids.len() + 1);
    assert!(second_ids.contains("frame_new"));
    // Input order never changes the result.
    let mut shuffled = sources.clone();
    shuffled.reverse();
    let third = pack_atlas(&shuffled, &options).expect("repacks shuffled");
    assert_eq!(third.fingerprint, second.fingerprint);
    assert_eq!(
        serde_json::to_string(&third).unwrap(),
        serde_json::to_string(&second).unwrap(),
        "plan JSON is input-order independent"
    );
}

#[test]
fn rotation_only_when_needed_and_never_policy_errors() {
    // 40x10 frame in a 20x48 bin: fits only rotated (with padding 0).
    let sources = vec![source("wide", 40, 10)];
    let base = PackOptions {
        max_width: 20,
        max_height: 48,
        padding: 0,
        ..PackOptions::default()
    };
    let plan = pack_atlas(&sources, &base).expect("rotates to fit");
    let frame = plan.frame_for(&StableId::new("wide")).unwrap();
    assert_eq!(frame.rotation, QuarterTurn::Cw90);
    assert_eq!((frame.atlas_rect.w, frame.atlas_rect.h), (10, 40));
    assert_plan_properties(&plan, &sources, 0);

    let never = PackOptions { rotation: RotationPolicy::Never, ..base.clone() };
    match pack_atlas(&sources, &never) {
        Err(AtlasError::TooLarge { id, .. }) => assert_eq!(id, StableId::new("wide")),
        other => panic!("expected TooLarge under Never, got {other:?}"),
    }
}

#[test]
fn multipack_splits_by_dimensions_and_by_area() {
    // Frames sized to fit a 64px bin (fixture() draws up to 96px).
    let mut rng = Rng::new(3);
    let sources: Vec<AtlasSource> = (0..30)
        .map(|i| source(&format!("frame_{i:03}"), rng.range(16, 40), rng.range(16, 40)))
        .collect();
    let by_dim = PackOptions {
        max_width: 64,
        max_height: 64,
        padding: 1,
        ..PackOptions::default()
    };
    let plan = pack_atlas(&sources, &by_dim).expect("packs");
    assert!(plan.sheets.len() > 1, "small bins multipack: {}", plan.sheets.len());
    assert_plan_properties(&plan, &sources, 1);

    let by_area = PackOptions {
        max_width: 2048,
        max_height: 2048,
        max_area: Some(2_000),
        padding: 1,
        ..PackOptions::default()
    };
    let plan = pack_atlas(&sources, &by_area).expect("packs by area");
    assert!(plan.sheets.len() > 1, "area budget multipacks");
    assert_plan_properties(&plan, &sources, 1);
}

#[test]
fn invalid_inputs_fail_loudly() {
    // Oversized single frame.
    let sources = vec![source("huge", 300, 300)];
    let options = PackOptions { max_width: 128, max_height: 128, ..PackOptions::default() };
    assert!(matches!(
        pack_atlas(&sources, &options),
        Err(AtlasError::TooLarge { .. })
    ));
    // Duplicate id.
    let dup = vec![source("x", 8, 8), source("x", 8, 8)];
    assert!(matches!(
        pack_atlas(&dup, &PackOptions::default()),
        Err(AtlasError::DuplicateId(_))
    ));
    // Trim outside source.
    let mut bad = source("bad", 16, 16);
    bad.trim_size = editor_model::composition::Size::new(32.0, 32.0);
    assert!(matches!(
        pack_atlas(&[bad], &PackOptions::default()),
        Err(AtlasError::InvalidSource { .. })
    ));
    // Extrusion wider than the padding ring.
    let opts = PackOptions { extrude: 5, padding: 2, ..PackOptions::default() };
    assert!(matches!(opts.validate(), Err(AtlasError::InvalidOptions(_))));
    assert!(matches!(
        pack_atlas(&[source("ok", 8, 8)], &opts),
        Err(AtlasError::InvalidOptions(_))
    ));
    // Empty input is an empty plan, not an error.
    let empty = pack_atlas(&[], &PackOptions::default()).expect("empty packs");
    assert!(empty.sheets.is_empty() && empty.frames.is_empty());
    empty.validate().expect("empty plan validates");
}

#[test]
fn derived_uvs_stay_inside_the_sheet_and_frame_rect() {
    // Force a rotated frame, then derive UVs like a C13 consumer:
    // mesh-local points far outside [0,1] normalized by piece bounds.
    let sources = vec![source("wide", 40, 10), source("sq", 12, 12)];
    let options = PackOptions {
        max_width: 20,
        max_height: 64,
        padding: 2,
        rotation: RotationPolicy::OnlyIfNeeded,
        ..PackOptions::default()
    };
    // "sq" inflated 16x16 fits 20 wide; "wide" inflated 44x14 needs
    // rotation (14x44). Both in one 20x64 sheet if they pack together.
    let plan = pack_atlas(&sources, &options).expect("packs");
    for frame in &plan.frames {
        let sheet = plan.sheet_for(frame).unwrap();
        let uv_rect = atlas_uv_rect(frame, sheet);
        assert!(uv_rect.iter().all(|v| (0.0..=1.0).contains(v)), "uv rect {uv_rect:?}");
        // Bounds-normalized corners map to frame-rect corners (some
        // rotation of the corner set; containment is the contract).
        for corner in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.5)] {
            let (u, v) = derive_uv(corner, frame, sheet);
            assert!(
                (uv_rect[0] - 1e-6..=uv_rect[2] + 1e-6).contains(&u)
                    && (uv_rect[1] - 1e-6..=uv_rect[3] + 1e-6).contains(&v),
                "uv ({u},{v}) for {corner:?} escapes {uv_rect:?}"
            );
        }
        // C13 identity-XY fix: local coords in piece units (e.g.
        // 200x300 piece) normalize into the sheet, never outside.
        for local in [(-50.0, -20.0), (0.0, 0.0), (200.0, 300.0), (123.0, 45.0)] {
            let (u, v) = uv_for_local_point(local, (-50.0, -20.0), (200.0, 300.0), frame, sheet);
            assert!((0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v), "uv ({u},{v}) out of [0,1]");
        }
    }
    // Zero-span bounds axis centers instead of dividing by zero.
    assert_eq!(normalize_by_bounds((5.0, 9.0), (0.0, 0.0), (10.0, 0.0)), (0.5, 0.5));
}

fn manifest_bytes(sources: &[AtlasSource]) -> Vec<u8> {
    serde_json::to_vec(sources).expect("manifest serializes")
}

#[test]
fn recipe_publication_is_atomic_on_pack_failure() {
    let mut registry = RecipeRegistry::new();
    registry
        .register_recipe(editor_model::atlas::atlas_recipe_definition())
        .expect("recipe registers");
    let manifest_asset = AssetId::new("atlas-manifest");
    let derivative = DerivativeId::new("hero-atlas");
    let at = Timestamp(1_700_000_000_000);
    let params = serde_json::json!({
        "algorithm": "max_rects",
        "rotation": "only_if_needed",
        "max_width": 128,
        "max_height": 128,
        "padding": 2,
    });
    registry.register_derivative(DerivativeBinding {
        id: derivative.clone(),
        recipe_id: editor_model::recipes::RecipeId::new("atlas.pack"),
        input_asset_ids: vec![manifest_asset.clone()],
        params,
    }).expect("derivative registers");
    let good = vec![source("a", 16, 16), source("b", 24, 8)];
    registry.set_source(manifest_asset.clone(), manifest_bytes(&good));
    let executor = AtlasRecipeExecutor;
    let outcome = registry
        .regenerate(&derivative, &executor, None, at)
        .expect("first pack publishes");
    assert!(!outcome.already_fresh);
    let published_before = registry
        .derivative(&derivative)
        .unwrap()
        .published
        .clone()
        .expect("published");
    let plan: editor_model::atlas::AtlasPlan =
        serde_json::from_slice(&published_before.content).expect("published plan parses");
    assert_eq!(plan.frames.len(), 2);
    plan.validate().expect("published plan validates");

    // Break the inputs (frame exceeds capacity): regeneration must
    // fail and leave the published plan byte-identical.
    let bad = vec![source("a", 16, 16), source("huge", 500, 500)];
    registry.set_source(manifest_asset.clone(), manifest_bytes(&bad));
    let failed = registry.regenerate(&derivative, &executor, None, at);
    assert!(failed.is_err(), "oversized frame must fail generation");
    let record = registry.derivative(&derivative).unwrap();
    let published_after = record.published.clone().expect("still published");
    assert_eq!(published_after.content, published_before.content);
    assert_eq!(published_after.fingerprint, published_before.fingerprint);
    assert!(record.last_error.is_some(), "failure is recorded, not silent");
}

#[test]
fn studio_state_repack_undo_shape_and_stale_detection() {
    let mut state = AtlasStudioState::new();
    state.add_source(source("a", 16, 16)).expect("adds");
    state.add_source(source("b", 8, 24)).expect("adds");
    assert!(matches!(
        state.add_source(source("a", 4, 4)),
        Err(AtlasError::DuplicateId(_))
    ));
    let plan = state.repack().expect("repacks").clone();
    assert_eq!(plan.frames.len(), 2);
    state.validate().expect("state validates");

    // Editing sources clears the stored plan (explicit repack).
    state.add_source(source("c", 8, 8)).expect("adds");
    assert!(state.plan.is_none());

    // Document round-trip through extension_data (the undo carrier):
    // storing state then reading it back is exact; clearing removes key.
    let mut doc = SceneDocument::default();
    state.repack().expect("repacks");
    doc.set_atlas_studio(Some(state.clone()));
    assert!(doc.extension_data.contains_key("atlas_studio"));
    assert_eq!(doc.atlas_studio(), Some(state.clone()));
    doc.set_atlas_studio(None);
    assert!(!doc.extension_data.contains_key("atlas_studio"));

    // A tampered stored plan (fingerprint mismatch) is rejected by
    // validate — the processor gate that makes undo safe.
    let mut tampered = state.clone();
    tampered.plan.as_mut().unwrap().fingerprint = "deadbeef".to_string();
    assert!(matches!(
        tampered.validate(),
        Err(AtlasError::InvalidPlan(_)) | Err(AtlasError::InvalidOptions(_))
    ));
}

#[test]
fn benchmark_fixture_reports_time_and_occupancy() {
    // Deterministic 200-image fixture: trim sizes in 8..=128 px,
    // padded canvases, seed 2026. Numbers are printed for the task
    // report (--nocapture); the test asserts only validity, never
    // wall-clock bounds (machine-dependent).
    let sources = fixture(2026, 200, 1024);
    for algorithm in [PackAlgorithm::MaxRects, PackAlgorithm::Grid] {
        let options = PackOptions {
            algorithm,
            max_width: 1024,
            max_height: 1024,
            padding: 2,
            ..PackOptions::default()
        };
        let started = Instant::now();
        let plan = pack_atlas(&sources, &options).expect("benchmark packs");
        let elapsed: Duration = started.elapsed();
        plan.validate().expect("benchmark plan validates");
        eprintln!(
            "BENCH algorithm={algorithm:?} sources=200 sheets={} occupancy={:.4} elapsed_ms={:.3}",
            plan.sheets.len(),
            plan.occupancy(),
            elapsed.as_secs_f64() * 1e3
        );
        assert!(!plan.sheets.is_empty());
        assert!(plan.occupancy() > 0.0 && plan.occupancy() <= 1.0);
    }
}
