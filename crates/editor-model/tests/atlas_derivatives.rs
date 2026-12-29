//! TASK-240 (R07) acceptance tests: incremental derivatives with
//! geometry/appearance facets over the C02 registry, anchored in
//! `crate::atlas`.
//!
//! The chain under test is registered by
//! `register_atlas_derivative_chain`: `atlas.plan` binds the full
//! source manifest (geometry + content hashes), while `hero.rig` and
//! `hero.clip` bind only the geometry projection. A counting
//! dispatch executor proves exactly which recipes re-run per edit.
//!
//! Run: `bld rust cargo test -p editor-model --test atlas_derivatives`

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use editor_model::atlas::{
    ATLAS_PLAN_DERIVATIVE_ID, AtlasRecipeExecutor, AtlasSource, CLIP_DERIVATIVE_ID,
    CLIP_GEOMETRY_RECIPE_ID, ClipGeometryExecutor, PackOptions, RIG_DERIVATIVE_ID,
    RIG_GEOMETRY_RECIPE_ID, RigGeometryExecutor, atlas_plan_override_compatible,
    geometry_fingerprint, register_atlas_derivative_chain, update_atlas_sources,
};
use editor_model::composition::{Pivot, Size};
use editor_model::document::Vec2;
use editor_model::ids::StableId;
use editor_model::principal::Principal;
use editor_model::recipes::{
    DerivativeId, OverrideCompatibility, RecipeContext, RecipeExecutor, RecipeRegistry,
};
use editor_model::time::Timestamp;

/// Dispatch executor over the three real facet executors, counting
/// every invocation per derivative and failing on demand.
struct ChainExecutor {
    calls: RefCell<BTreeMap<DerivativeId, u32>>,
    fail_for: RefCell<BTreeSet<DerivativeId>>,
}

impl ChainExecutor {
    fn new() -> Self {
        Self {
            calls: RefCell::new(BTreeMap::new()),
            fail_for: RefCell::new(BTreeSet::new()),
        }
    }

    fn calls(&self, id: &DerivativeId) -> u32 {
        self.calls.borrow().get(id).copied().unwrap_or(0)
    }
}

impl RecipeExecutor for ChainExecutor {
    fn generate(&self, ctx: &RecipeContext) -> Result<Vec<u8>, String> {
        *self
            .calls
            .borrow_mut()
            .entry(ctx.derivative_id.clone())
            .or_default() += 1;
        if self.fail_for.borrow().contains(&ctx.derivative_id) {
            return Err("simulated generation failure".to_string());
        }
        match ctx.kind.as_str() {
            "atlas.pack" => AtlasRecipeExecutor.generate(ctx),
            RIG_GEOMETRY_RECIPE_ID => RigGeometryExecutor.generate(ctx),
            CLIP_GEOMETRY_RECIPE_ID => ClipGeometryExecutor.generate(ctx),
            other => Err(format!("unknown recipe kind {other}")),
        }
    }
}

fn plan_id() -> DerivativeId {
    DerivativeId::new(ATLAS_PLAN_DERIVATIVE_ID)
}

fn rig_id() -> DerivativeId {
    DerivativeId::new(RIG_DERIVATIVE_ID)
}

fn clip_id() -> DerivativeId {
    DerivativeId::new(CLIP_DERIVATIVE_ID)
}

/// Two hero frames with distinct content hashes (appearance) and
/// geometry (sizes, trim, pivots).
fn hero_sources() -> Vec<AtlasSource> {
    vec![
        AtlasSource {
            id: StableId::new("hero_body"),
            source_size: Size::new(64.0, 32.0),
            trim_offset: Vec2::new(0.0, 0.0),
            trim_size: Size::new(64.0, 32.0),
            pivot: Pivot::new(0.5, 1.0),
            content_hash: "body-pixels-v1".to_string(),
            provenance: None,
        },
        AtlasSource {
            id: StableId::new("hero_arm"),
            source_size: Size::new(32.0, 32.0),
            trim_offset: Vec2::new(4.0, 2.0),
            trim_size: Size::new(24.0, 28.0),
            pivot: Pivot::new(0.25, 0.75),
            content_hash: "arm-pixels-v1".to_string(),
            provenance: None,
        },
    ]
}

/// Appearance-only edit: new pixel hash, identical geometry.
fn appearance_edit(sources: &[AtlasSource]) -> Vec<AtlasSource> {
    let mut edited = sources.to_vec();
    edited[0].content_hash = "body-pixels-v2".to_string();
    edited
}

/// Geometric edit: narrower trim on the body frame.
fn geometry_edit(sources: &[AtlasSource]) -> Vec<AtlasSource> {
    let mut edited = sources.to_vec();
    edited[0].trim_size = Size::new(48.0, 32.0);
    edited
}

fn setup(options: &PackOptions) -> (RecipeRegistry, ChainExecutor) {
    let mut reg = RecipeRegistry::new();
    register_atlas_derivative_chain(&mut reg, &hero_sources(), options).unwrap();
    (reg, ChainExecutor::new())
}

fn publish_all(reg: &mut RecipeRegistry, exec: &ChainExecutor) {
    let report = reg.regenerate_stale(exec, Timestamp(100));
    assert!(
        report.failures.is_empty(),
        "setup publish failed: {:?}",
        report.failures
    );
    let published: BTreeSet<_> = report.published.iter().cloned().collect();
    assert_eq!(published, BTreeSet::from([plan_id(), rig_id(), clip_id()]));
}

fn published(reg: &RecipeRegistry, id: &DerivativeId) -> editor_model::recipes::PublishedDerivative {
    reg.derivative(id)
        .unwrap()
        .published
        .clone()
        .expect("published")
}

/// AC1a: an appearance-only change regenerates only the atlas plan;
/// rig and clip recipes are never executed again.
#[test]
fn appearance_only_change_regenerates_only_atlas_plan() {
    let (mut reg, exec) = setup(&PackOptions::default());
    publish_all(&mut reg, &exec);
    let rig_before = published(&reg, &rig_id());
    let clip_before = published(&reg, &clip_id());

    let edited = appearance_edit(&hero_sources());
    let facets = update_atlas_sources(&mut reg, &edited).unwrap();
    assert!(facets.full_changed);
    assert!(!facets.geometry_changed, "appearance edit must not touch geometry");
    assert_eq!(facets.affected, vec![plan_id()]);
    assert!(reg.is_stale(&plan_id()));
    assert!(!reg.is_stale(&rig_id()), "rig must stay fresh on appearance change");
    assert!(!reg.is_stale(&clip_id()), "clip must stay fresh on appearance change");

    let report = reg.regenerate_stale(&exec, Timestamp(200));
    assert!(report.failures.is_empty(), "unexpected failures: {:?}", report.failures);
    assert_eq!(report.published, vec![plan_id()]);
    assert_eq!(exec.calls(&plan_id()), 2, "plan repacked once more");
    assert_eq!(exec.calls(&rig_id()), 1, "rig recipe must NOT re-run");
    assert_eq!(exec.calls(&clip_id()), 1, "clip recipe must NOT re-run");
    assert_eq!(published(&reg, &rig_id()), rig_before);
    assert_eq!(published(&reg, &clip_id()), clip_before);
}

/// AC1b: a geometric change invalidates exactly plan + rig + clip.
#[test]
fn geometric_change_invalidates_exactly_plan_rig_clip() {
    let (mut reg, exec) = setup(&PackOptions::default());
    publish_all(&mut reg, &exec);
    let rig_before = published(&reg, &rig_id());
    let geo_fp_before = geometry_fingerprint(&hero_sources());

    let edited = geometry_edit(&hero_sources());
    let facets = update_atlas_sources(&mut reg, &edited).unwrap();
    assert!(facets.full_changed);
    assert!(facets.geometry_changed);
    let affected: BTreeSet<_> = facets.affected.iter().cloned().collect();
    assert_eq!(affected, BTreeSet::from([plan_id(), rig_id(), clip_id()]));
    assert_ne!(geometry_fingerprint(&edited), geo_fp_before);

    for id in [plan_id(), rig_id(), clip_id()] {
        reg.regenerate(&id, &exec, None, Timestamp(300)).unwrap();
    }
    assert_eq!(exec.calls(&plan_id()), 2);
    assert_eq!(exec.calls(&rig_id()), 2, "geometry change must re-run rig");
    assert_eq!(exec.calls(&clip_id()), 2, "geometry change must re-run clip");
    assert_ne!(
        published(&reg, &rig_id()).content,
        rig_before.content,
        "rig artifact derives from the new trim geometry"
    );
    for id in [plan_id(), rig_id(), clip_id()] {
        assert!(!reg.is_stale(&id));
    }
}

/// AC1c: version bump invalidates only its own recipe's derivatives
/// (params/version scoping through the existing C02 fingerprint).
#[test]
fn rig_version_bump_invalidates_only_rig() {
    let (mut reg, exec) = setup(&PackOptions::default());
    publish_all(&mut reg, &exec);

    reg.bump_recipe_algorithm_version(
        &editor_model::recipes::RecipeId::new(RIG_GEOMETRY_RECIPE_ID),
        2,
    )
    .unwrap();
    assert!(reg.is_stale(&rig_id()));
    assert!(!reg.is_stale(&plan_id()));
    assert!(!reg.is_stale(&clip_id()));

    let report = reg.regenerate_stale(&exec, Timestamp(400));
    assert_eq!(report.published, vec![rig_id()]);
    assert_eq!(exec.calls(&rig_id()), 2);
    assert_eq!(exec.calls(&plan_id()), 1);
    assert_eq!(exec.calls(&clip_id()), 1);
    let rig_content = String::from_utf8(published(&reg, &rig_id()).content).unwrap();
    assert!(
        rig_content.contains("\"algorithm_version\":2"),
        "rig rebuilt by algorithm v2: {rig_content}"
    );
}

/// AC2a: a failed rig generation preserves its published revision
/// byte-for-byte while siblings publish normally.
#[test]
fn failed_rig_generation_preserves_published_rig() {
    let (mut reg, exec) = setup(&PackOptions::default());
    publish_all(&mut reg, &exec);
    let rig_before = published(&reg, &rig_id());
    let revision_before = reg.revision();

    let edited = geometry_edit(&hero_sources());
    update_atlas_sources(&mut reg, &edited).unwrap();
    exec.fail_for.borrow_mut().insert(rig_id());

    for id in [plan_id(), clip_id()] {
        reg.regenerate(&id, &exec, None, Timestamp(500)).unwrap();
    }
    let err = reg
        .regenerate(&rig_id(), &exec, None, Timestamp(500))
        .expect_err("failing rig executor must error");
    assert!(
        matches!(err, editor_model::recipes::RecipeError::GenerationFailed { .. }),
        "got {err:?}"
    );

    let record = reg.derivative(&rig_id()).unwrap();
    assert_eq!(
        record.published.clone().unwrap(),
        rig_before,
        "published rig artifact, fingerprint and revision intact"
    );
    assert_eq!(
        reg.revision(),
        revision_before + 2,
        "only the two successful publications move the revision"
    );
    assert!(
        record
            .last_error
            .as_deref()
            .unwrap()
            .contains("simulated generation failure"),
        "failure recorded, not swallowed: {:?}",
        record.last_error
    );
    assert_eq!(
        reg.effective(&rig_id()).unwrap().content,
        rig_before.content.as_slice(),
        "consumers still see the last good rig"
    );
}

/// AC2b: a rig override survives appearance changes (compatible),
/// conflicts visibly on geometry changes, rebases cleanly, and is
/// never silently dropped.
#[test]
fn rig_override_compatible_on_appearance_conflict_on_geometry() {
    let (mut reg, exec) = setup(&PackOptions::default());
    publish_all(&mut reg, &exec);

    reg.apply_human_override(
        &rig_id(),
        b"hand-tuned-bind".to_vec(),
        Principal::User,
        Timestamp(1000),
        "hand-tuned after auto-bind drifted",
    )
    .unwrap();
    assert!(matches!(
        reg.override_compatibility(&rig_id()).unwrap(),
        OverrideCompatibility::Compatible { .. }
    ));

    // Appearance-only edit: override preserved, rig recipe not re-run.
    let edited = appearance_edit(&hero_sources());
    update_atlas_sources(&mut reg, &edited).unwrap();
    let report = reg.regenerate_stale(&exec, Timestamp(1100));
    assert_eq!(report.published, vec![plan_id()]);
    assert_eq!(exec.calls(&rig_id()), 1, "rig recipe must not re-run");
    assert!(matches!(
        reg.override_compatibility(&rig_id()).unwrap(),
        OverrideCompatibility::Compatible { .. }
    ));
    assert_eq!(reg.effective(&rig_id()).unwrap().content, b"hand-tuned-bind");
    assert!(reg.conflicting_override_ids().is_empty());

    // Geometric edit: generated rig refreshes underneath, override
    // stays effective but now conflicts with the new base.
    let edited = geometry_edit(&edited);
    update_atlas_sources(&mut reg, &edited).unwrap();
    reg.regenerate(&rig_id(), &exec, None, Timestamp(1200)).unwrap();
    match reg.override_compatibility(&rig_id()).unwrap() {
        OverrideCompatibility::Conflict {
            base_fingerprint,
            current_fingerprint,
        } => assert_ne!(base_fingerprint, current_fingerprint),
        other => panic!("expected Conflict after geometry change, got {other:?}"),
    }
    assert_eq!(reg.conflicting_override_ids(), vec![rig_id()]);
    assert_eq!(
        reg.effective(&rig_id()).unwrap().content,
        b"hand-tuned-bind",
        "conflicting override is surfaced, never silently dropped"
    );
    assert!(
        published(&reg, &rig_id()).content != b"hand-tuned-bind",
        "generated artifact refreshed underneath the override"
    );

    // Rebase: author re-accepts the hand edit over the new geometry.
    let new_base = reg.rebase_human_override(&rig_id(), Timestamp(1300)).unwrap();
    assert_eq!(new_base, reg.current_fingerprint(&rig_id()).unwrap());
    assert!(matches!(
        reg.override_compatibility(&rig_id()).unwrap(),
        OverrideCompatibility::Compatible { .. }
    ));
    assert!(reg.conflicting_override_ids().is_empty());
    assert_eq!(reg.effective(&rig_id()).unwrap().content, b"hand-tuned-bind");

    // Clear: provenance returned, generated artifact effective again.
    let removed = reg.clear_human_override(&rig_id()).unwrap();
    assert_eq!(removed.author, Principal::User);
    assert_eq!(removed.reason, "hand-tuned after auto-bind drifted");
    assert_eq!(removed.base_fingerprint, new_base);
    assert_eq!(
        reg.effective(&rig_id()).unwrap().content,
        published(&reg, &rig_id()).content.as_slice()
    );
    assert_eq!(
        reg.override_compatibility(&rig_id()).unwrap(),
        OverrideCompatibility::NoOverride
    );
}

/// AC2c: a hand-edited atlas plan stays geometrically compatible
/// under appearance-only edits (domain refinement over the generic
/// full-fingerprint verdict) and incompatible under geometry edits.
#[test]
fn atlas_plan_override_geometry_compatibility() {
    let (mut reg, exec) = setup(&PackOptions::default());
    publish_all(&mut reg, &exec);
    let sources = hero_sources();
    let base_geometry = geometry_fingerprint(&sources);

    reg.apply_human_override(
        &plan_id(),
        b"hand-packed-plan".to_vec(),
        Principal::User,
        Timestamp(2000),
        "manual sheet layout",
    )
    .unwrap();

    let appearance = appearance_edit(&sources);
    update_atlas_sources(&mut reg, &appearance).unwrap();
    assert!(
        atlas_plan_override_compatible(&reg, &base_geometry, &appearance),
        "same geometry: hand-packed rects remain valid under new pixels"
    );
    // The generic registry verdict is stricter (full fingerprint
    // moved with the pixels); both layers are exposed explicitly.
    assert!(matches!(
        reg.override_compatibility(&plan_id()).unwrap(),
        OverrideCompatibility::Conflict { .. }
    ));

    let geometric = geometry_edit(&sources);
    assert!(
        !atlas_plan_override_compatible(&reg, &base_geometry, &geometric),
        "moved geometry invalidates the hand-packed rects"
    );
}

/// AC2d: rebuilding the chain in a fresh registry from identical
/// sources reproduces byte-identical artifacts and fingerprints;
/// pack options scope to the plan derivative only.
#[test]
fn rebuild_is_reproducible_across_fresh_registry() {
    let options = PackOptions::default();
    let (mut reg_a, exec_a) = setup(&options);
    publish_all(&mut reg_a, &exec_a);
    let (mut reg_b, exec_b) = setup(&options);
    publish_all(&mut reg_b, &exec_b);

    for id in [plan_id(), rig_id(), clip_id()] {
        let a = published(&reg_a, &id);
        let b = published(&reg_b, &id);
        assert_eq!(a.content, b.content, "{id} bytes must rebuild identically");
        assert_eq!(a.fingerprint, b.fingerprint, "{id} fingerprint must rebuild identically");
    }

    // Different pack options: plan fingerprint/content move, the
    // geometry-scoped derivatives do not (params live on the plan
    // binding only).
    let mut other_options = PackOptions::default();
    other_options.padding = 4;
    let (mut reg_c, exec_c) = setup(&other_options);
    publish_all(&mut reg_c, &exec_c);
    assert_ne!(
        published(&reg_c, &plan_id()).fingerprint,
        published(&reg_a, &plan_id()).fingerprint,
        "pack options are part of the plan fingerprint"
    );
    assert_eq!(
        published(&reg_c, &rig_id()).fingerprint,
        published(&reg_a, &rig_id()).fingerprint,
        "rig fingerprint is scoped to geometry only"
    );
    assert_eq!(
        published(&reg_c, &clip_id()).content,
        published(&reg_a, &clip_id()).content
    );
}

/// No-op edit: identical sources change no facet and affect nothing.
#[test]
fn identical_sources_change_no_facets() {
    let (mut reg, exec) = setup(&PackOptions::default());
    publish_all(&mut reg, &exec);

    let facets = update_atlas_sources(&mut reg, &hero_sources()).unwrap();
    assert!(!facets.full_changed);
    assert!(!facets.geometry_changed);
    assert!(facets.affected.is_empty());
    assert!(reg.stale_derivative_ids().is_empty());
}
