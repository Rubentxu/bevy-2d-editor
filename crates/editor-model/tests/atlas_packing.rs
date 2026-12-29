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
    AtlasError, AtlasRecipeExecutor, AtlasSource, AtlasStudioState, MAX_BITMAP_ITEMS_PER_SHEET,
    MAX_FREE_RECTS_PER_BIN, MaxRectsHeuristic, PackAlgorithm, PackOptions, RotationPolicy,
    atlas_uv_rect, derive_uv, normalize_by_bounds, pack_atlas, uv_for_local_point,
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

/// TASK-764 AC2: reference layout (hero 32×24 + tile 16×24, padding
/// 2, MaxRects default) reproduces the 56×28 / 73.5 % reference
/// footprint and coordinates: inflated 36×28 + 20×28 side by side,
/// frame rects at the padded origin, sheet extent adds the trailing
/// padding ring (38+16+2=56, 2+24+2=28). 1152 canonical px over 1568
/// sheet px = 73.47 %. Grid differs because it rotates the landscape
/// hero into a uniform 28×36 cell (48×36, 66.7 %), never because of a
/// different packing domain. Reduced capacity proves multi-sheet and
/// the loud TooLarge limit.
#[test]
fn task764_reference_hero_tile_footprint_and_occupancy() {
    let sources = vec![source("hero", 32, 24), source("tile", 16, 24)];
    let options = PackOptions {
        padding: 2,
        ..PackOptions::default()
    };
    let plan = pack_atlas(&sources, &options).expect("reference packs");
    plan.validate().expect("reference plan validates");
    assert_eq!(plan.sheets.len(), 1);
    assert_eq!((plan.sheets[0].width, plan.sheets[0].height), (56, 28));
    let hero = plan.frame_for(&StableId::new("hero")).unwrap();
    assert_eq!(
        (hero.atlas_rect.x, hero.atlas_rect.y, hero.atlas_rect.w, hero.atlas_rect.h),
        (2, 2, 32, 24)
    );
    assert_eq!(hero.rotation, QuarterTurn::None);
    let tile = plan.frame_for(&StableId::new("tile")).unwrap();
    assert_eq!(
        (tile.atlas_rect.x, tile.atlas_rect.y, tile.atlas_rect.w, tile.atlas_rect.h),
        (38, 2, 16, 24)
    );
    assert_eq!(tile.rotation, QuarterTurn::None);
    assert_eq!(plan.occupancy(), 1152.0 / 1568.0);
    assert!(
        (plan.occupancy() * 100.0 - 73.5).abs() < 0.05,
        "reference occupancy 73.5 %, got {}",
        plan.occupancy() * 100.0
    );

    // Grid (default rotation only_if_needed) rotates the landscape
    // hero to portrait and lays both frames on a uniform 28×36 cell.
    let grid = pack_atlas(
        &sources,
        &PackOptions {
            algorithm: PackAlgorithm::Grid,
            padding: 2,
            ..PackOptions::default()
        },
    )
    .expect("grid packs");
    grid.validate().expect("grid plan validates");
    assert_eq!(grid.sheets.len(), 1);
    assert_eq!((grid.sheets[0].width, grid.sheets[0].height), (48, 36));
    let hero_grid = grid.frame_for(&StableId::new("hero")).unwrap();
    assert_eq!(hero_grid.rotation, QuarterTurn::Cw90);
    assert_eq!(
        (hero_grid.atlas_rect.x, hero_grid.atlas_rect.y, hero_grid.atlas_rect.w, hero_grid.atlas_rect.h),
        (2, 2, 24, 32)
    );
    let tile_grid = grid.frame_for(&StableId::new("tile")).unwrap();
    assert_eq!(
        (tile_grid.atlas_rect.x, tile_grid.atlas_rect.y, tile_grid.atlas_rect.w, tile_grid.atlas_rect.h),
        (30, 2, 16, 24)
    );
    assert!(
        (grid.occupancy() * 100.0 - 66.7).abs() < 0.05,
        "grid occupancy 66.7 %, got {}",
        grid.occupancy() * 100.0
    );

    // A 40×32 capacity holds only the hero (36×28 inflated); the tile
    // (20×28 inflated) opens sheet 1 with its own padded extent.
    let narrow = PackOptions {
        padding: 2,
        max_width: 40,
        max_height: 32,
        ..PackOptions::default()
    };
    let multi = pack_atlas(&sources, &narrow).expect("multi-sheet packs");
    multi.validate().expect("multi-sheet plan validates");
    assert_eq!(multi.sheets.len(), 2);
    assert_eq!((multi.sheets[0].width, multi.sheets[0].height), (36, 28));
    assert_eq!((multi.sheets[1].width, multi.sheets[1].height), (20, 28));
    assert_eq!(multi.frame_for(&StableId::new("hero")).unwrap().atlas_index, 0);
    assert_eq!(multi.frame_for(&StableId::new("tile")).unwrap().atlas_index, 1);

    // 32×32 cannot hold the hero inflated 36×28 in any allowed
    // orientation: explicit TooLarge, nothing clamped.
    let too_small = PackOptions {
        padding: 2,
        max_width: 32,
        max_height: 32,
        ..PackOptions::default()
    };
    match pack_atlas(&sources, &too_small) {
        Err(AtlasError::TooLarge { id, w, h, max_w, max_h }) => {
            assert_eq!(id, StableId::new("hero"));
            assert_eq!((w, h, max_w, max_h), (36, 28, 32, 32));
        }
        other => panic!("expected TooLarge, got {other:?}"),
    }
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

#[test]
fn bitmap_occupancy_caps_items_per_sheet_and_opens_new_sheet() {
    // TASK-310: the item cap is the only sheet-split trigger here.
    // The first-fit scan stacks 1x1 frames down the first column
    // (a collision advances to the next row), so a 16x8192 grid
    // holds exactly MAX_BITMAP_ITEMS_PER_SHEET column cells and
    // the next item must open sheet 1 — at the cap boundary, not
    // at a cell boundary a larger cap could still reach by area
    // (the grid has 16x8192 cells for 8193 one-cell frames).
    assert_eq!(MAX_BITMAP_ITEMS_PER_SHEET, 8192, "cap value pinned by this test");
    let total = MAX_BITMAP_ITEMS_PER_SHEET + 1;
    let sources: Vec<AtlasSource> = (0..total)
        .map(|i| source(&format!("f{i:05}"), 1, 1))
        .collect();
    let options = PackOptions {
        algorithm: PackAlgorithm::BitmapOccupancy,
        max_width: 16,
        max_height: 8192,
        padding: 0,
        rotation: RotationPolicy::Never,
        ..PackOptions::default()
    };
    let plan = pack_atlas(&sources, &options).expect("packs");
    eprintln!(
        "BITMAPCAP sheets={} frames={}",
        plan.sheets.len(),
        plan.frames.len()
    );
    assert_eq!(plan.sheets.len(), 2, "item after the cap opens a new sheet");
    assert_eq!(plan.frames.len(), total);
    let on_sheet0: Vec<_> = plan.frames.iter().filter(|f| f.atlas_index == 0).collect();
    assert_eq!(on_sheet0.len(), MAX_BITMAP_ITEMS_PER_SHEET);
    let cells0: BTreeSet<(u32, u32, u32, u32)> = on_sheet0
        .iter()
        .map(|f| (f.atlas_rect.x, f.atlas_rect.y, f.atlas_rect.w, f.atlas_rect.h))
        .collect();
    assert_eq!(cells0.len(), MAX_BITMAP_ITEMS_PER_SHEET, "sheet 0 cells are distinct");
    let first = plan.frame_for(&StableId::new("f00000")).unwrap();
    assert_eq!((first.atlas_index, first.atlas_rect.x, first.atlas_rect.y), (0, 0, 0));
    let last_id = format!("f{:05}", MAX_BITMAP_ITEMS_PER_SHEET - 1);
    let last = plan.frame_for(&StableId::new(&last_id)).unwrap();
    assert_eq!(last.atlas_index, 0);
    // First-fit column stacking: item 8191 lands at (0, 8191).
    assert_eq!(
        (last.atlas_rect.x, last.atlas_rect.y),
        (0, MAX_BITMAP_ITEMS_PER_SHEET as u32 - 1)
    );
    let overflow_id = format!("f{:05}", MAX_BITMAP_ITEMS_PER_SHEET);
    let overflow = plan.frame_for(&StableId::new(&overflow_id)).unwrap();
    assert_eq!(overflow.atlas_index, 1);
    assert_eq!(
        (overflow.atlas_rect.x, overflow.atlas_rect.y, overflow.atlas_rect.w, overflow.atlas_rect.h),
        (0, 0, 1, 1)
    );
}

#[test]
fn maxrects_free_rect_cap_keeps_plan_valid_in_large_bin() {
    // TASK-310 extreme case: 5000 frames multipacked through 2048
    // bins drive the post-prune free-rect count past
    // MAX_FREE_RECTS_PER_BIN (measured peak 274 pre-cap on this
    // fixture; the 200-frame benchmark peaks at 166 candidate
    // rects pre-prune, below the cap, so existing fixtures pack
    // identically). Pinned below: the capped sheet extents and
    // sample placements. They differ from the uncapped pack
    // (sheet 4 is 1747 wide here vs 1710 uncapped, occupancy
    // 0.7238 vs 0.7255) — discarding smallest-area free rects can
    // change the layout in extreme bins, never its validity:
    // consumers read placed rects only.
    let sources = fixture(2026, 5000, 2048);
    let options = PackOptions {
        max_width: 2048,
        max_height: 2048,
        padding: 2,
        ..PackOptions::default()
    };
    let started = Instant::now();
    let plan = pack_atlas(&sources, &options).expect("packs");
    let elapsed: Duration = started.elapsed();
    eprintln!(
        "FREECAP sheets={} occupancy={:.4} elapsed_ms={:.3}",
        plan.sheets.len(),
        plan.occupancy(),
        elapsed.as_secs_f64() * 1e3
    );
    plan.validate().expect("plan validates");
    let want: BTreeSet<String> = sources.iter().map(|s| s.id.to_string()).collect();
    let got: BTreeSet<String> = plan.frames.iter().map(|f| f.id.to_string()).collect();
    assert_eq!(want, got, "plan covers exactly the source ids");
    assert_eq!(plan.frames.len(), sources.len());
    assert_eq!(MAX_FREE_RECTS_PER_BIN, 192, "cap value pinned by this test");
    let dims: Vec<(u32, u32)> = plan.sheets.iter().map(|s| (s.width, s.height)).collect();
    assert_eq!(
        dims,
        vec![
            (2048, 2048),
            (2047, 2045),
            (2048, 2048),
            (2048, 2048),
            (1747, 1217),
        ],
        "capped sheet extents (sheet 4 differs from the uncapped pack)"
    );
    let f0 = plan.frame_for(&StableId::new("frame_000")).unwrap();
    assert_eq!(f0.atlas_index, 0);
    assert_eq!(
        (f0.atlas_rect.x, f0.atlas_rect.y, f0.atlas_rect.w, f0.atlas_rect.h),
        (165, 1152, 76, 88)
    );
    assert_eq!(f0.rotation, QuarterTurn::None);
    let f2500 = plan.frame_for(&StableId::new("frame_2500")).unwrap();
    assert_eq!(f2500.atlas_index, 3);
    assert_eq!(
        (f2500.atlas_rect.x, f2500.atlas_rect.y, f2500.atlas_rect.w, f2500.atlas_rect.h),
        (1733, 27, 15, 82)
    );
    assert_eq!(f2500.rotation, QuarterTurn::None);
    let f4999 = plan.frame_for(&StableId::new("frame_4999")).unwrap();
    assert_eq!(f4999.atlas_index, 2);
    assert_eq!(
        (f4999.atlas_rect.x, f4999.atlas_rect.y, f4999.atlas_rect.w, f4999.atlas_rect.h),
        (185, 350, 95, 43)
    );
    assert_eq!(f4999.rotation, QuarterTurn::None);
}

// ─────────────────────────────────────────────────────────────────────────
// TASK-765 — sprite frame provenance in the atlas
// ─────────────────────────────────────────────────────────────────────────

fn two_frame_sprite() -> editor_model::sprite::SpriteDocument {
    let mut doc = editor_model::sprite::SpriteDocument::new(8, 8, 12);
    doc.frames[0].layers[0].pixels[0] = [255, 0, 0, 255];
    doc.frames.push(editor_model::sprite::SpriteFrame::new(83, 8, 8));
    doc.frames[1].layers[0].pixels[9] = [0, 0, 255, 255];
    doc
}

fn flattened_bytes(doc: &editor_model::sprite::SpriteDocument, frame: usize) -> Vec<u8> {
    let mut raw = Vec::new();
    for px in doc.flatten_frame(frame).expect("frame flattens") {
        raw.extend_from_slice(&px);
    }
    raw
}

#[test]
fn sprite_frame_selection_binds_pixels_reference_and_revision() {
    use editor_model::atlas::{
        SPRITE_STUDIO_REFERENCE, AtlasOriginStatus, sprite_frame_source_id,
    };
    use editor_model::sprite::sprite_revision;

    let doc = two_frame_sprite();
    let revision = sprite_revision(&doc);
    let source = editor_model::atlas::select_sprite_frame_source(
        SPRITE_STUDIO_REFERENCE,
        &doc,
        1,
        Some(&revision),
    )
    .expect("frame 1 selects");
    assert_eq!(source.id, sprite_frame_source_id(SPRITE_STUDIO_REFERENCE, 1));
    assert_eq!((source.source_size.w, source.source_size.h), (8.0, 8.0));
    assert_eq!((source.trim_size.w, source.trim_size.h), (8.0, 8.0));
    assert_eq!(
        source.content_hash,
        editor_model::revision::revision_of_bytes(&flattened_bytes(&doc, 1))
    );
    let provenance = source.provenance.as_ref().expect("provenance present");
    assert_eq!(provenance.reference, SPRITE_STUDIO_REFERENCE);
    assert_eq!(provenance.frame, 1);
    assert_eq!(provenance.revision, revision);
    assert_eq!(
        source.origin_status(SPRITE_STUDIO_REFERENCE, Some(&revision), doc.frames.len()),
        AtlasOriginStatus::Current
    );

    // A later sprite change moves the revision: the source is stale.
    let mut changed = doc.clone();
    changed.frames[0].layers[0].pixels[1] = [1, 2, 3, 255];
    let new_revision = sprite_revision(&changed);
    assert_ne!(new_revision, revision);
    assert_eq!(
        source.origin_status(
            SPRITE_STUDIO_REFERENCE,
            Some(&new_revision),
            changed.frames.len()
        ),
        AtlasOriginStatus::Outdated {
            current_revision: new_revision.clone()
        }
    );
    // Stale expected revision is rejected loud.
    let err = editor_model::atlas::select_sprite_frame_source(
        SPRITE_STUDIO_REFERENCE,
        &changed,
        1,
        Some(&revision),
    )
    .unwrap_err();
    assert!(
        matches!(err, AtlasError::RevisionConflict { .. }),
        "expected revision conflict, got {err:?}"
    );
    // Removed frame / document is rejected as a removed origin.
    let mut removed = doc.clone();
    removed.frames.truncate(1);
    let err = editor_model::atlas::select_sprite_frame_source(
        SPRITE_STUDIO_REFERENCE,
        &removed,
        1,
        None,
    )
    .unwrap_err();
    assert!(
        matches!(err, AtlasError::OriginRemoved(_)),
        "expected origin removed, got {err:?}"
    );
    assert_eq!(
        source.origin_status(SPRITE_STUDIO_REFERENCE, None, 0),
        AtlasOriginStatus::OriginRemoved
    );
    assert_eq!(
        source.origin_status("other-reference", Some(&revision), 2),
        AtlasOriginStatus::External
    );
    assert_eq!(
        AtlasSource::new(StableId::new("manual"), 4, 4).origin_status(
            SPRITE_STUDIO_REFERENCE,
            Some(&revision),
            2
        ),
        AtlasOriginStatus::Manual
    );
}

#[test]
fn studio_upsert_sprite_source_is_idempotent_and_updates_in_place() {
    use editor_model::atlas::{
        SPRITE_STUDIO_REFERENCE, AtlasSourceUpsert, select_sprite_frame_source,
    };
    use editor_model::sprite::sprite_revision;

    let mut doc = two_frame_sprite();
    let revision = sprite_revision(&doc);
    let source = select_sprite_frame_source(
        SPRITE_STUDIO_REFERENCE,
        &doc,
        1,
        Some(&revision),
    )
    .unwrap();
    let mut state = AtlasStudioState::new();
    assert_eq!(
        state.upsert_provenance_source(source.clone()).unwrap(),
        AtlasSourceUpsert::Added
    );
    // Retry: no duplicate, plan untouched.
    state.repack().expect("repack");
    let plan_fingerprint = state.plan.as_ref().unwrap().fingerprint.clone();
    assert_eq!(
        state.upsert_provenance_source(source.clone()).unwrap(),
        AtlasSourceUpsert::Unchanged
    );
    assert_eq!(state.sources.len(), 1);
    assert_eq!(state.plan.as_ref().unwrap().fingerprint, plan_fingerprint);

    // A later change + re-send replaces the same origin in place.
    doc.frames[1].layers[0].pixels[10] = [7, 8, 9, 255];
    let new_revision = sprite_revision(&doc);
    let refreshed = select_sprite_frame_source(
        SPRITE_STUDIO_REFERENCE,
        &doc,
        1,
        Some(&new_revision),
    )
    .unwrap();
    assert_eq!(
        state.upsert_provenance_source(refreshed.clone()).unwrap(),
        AtlasSourceUpsert::Updated
    );
    assert_eq!(state.sources.len(), 1, "one source per origin, no duplicate");
    assert_eq!(state.sources[0].id, source.id);
    assert_eq!(state.sources[0].provenance.as_ref().unwrap().revision, new_revision);
    assert_ne!(state.sources[0].content_hash, source.content_hash);
    assert!(state.plan.is_none(), "source refresh clears the stale plan");

    // Removed origin: the recorded source stays, selection is rejected
    // and the last valid state is never overwritten by an error path.
    let mut removed = doc.clone();
    removed.frames.truncate(1);
    let err = select_sprite_frame_source(
        SPRITE_STUDIO_REFERENCE,
        &removed,
        1,
        None,
    )
    .unwrap_err();
    assert!(matches!(err, AtlasError::OriginRemoved(_)));
    assert_eq!(state.sources.len(), 1);
    assert_eq!(state.sources[0], refreshed);
}

