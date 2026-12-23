//! TASK-208 (composable-studio C02) acceptance tests: typed recipes and
//! incremental derivatives.
//!
//! Real consumer exercised end to end: a `texture.thumbnail` recipe whose
//! executor derives a thumbnail artifact from texture bytes (header with
//! kind/algorithm version/input size plus the input bytes themselves, so
//! the artifact visibly changes when the texture or the algorithm does).
//! The executor counts every invocation per derivative, which is what
//! proves selective regeneration: derivatives outside the affected set
//! are never executed again.
//!
//! Run: `bld rust cargo test -p editor-model --test recipes_derivatives`

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use editor_model::ids::AssetId;
use editor_model::principal::Principal;
use editor_model::recipes::{
    DerivativeBinding, DerivativeId, Provenance, RecipeContext, RecipeDefinition, RecipeError,
    RecipeExecutor, RecipeId, RecipeRegistry,
};
use editor_model::time::Timestamp;

/// The one real recipe in this test: texture bytes -> thumbnail artifact.
struct ThumbnailExecutor {
    calls: RefCell<BTreeMap<DerivativeId, u32>>,
    fail_for: RefCell<BTreeSet<DerivativeId>>,
}

impl ThumbnailExecutor {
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

impl RecipeExecutor for ThumbnailExecutor {
    fn generate(&self, ctx: &RecipeContext) -> Result<Vec<u8>, String> {
        *self
            .calls
            .borrow_mut()
            .entry(ctx.derivative_id.clone())
            .or_default() += 1;
        if self.fail_for.borrow().contains(&ctx.derivative_id) {
            return Err("simulated generation failure (corrupt input)".to_string());
        }
        let total_len: usize = ctx.inputs.iter().map(|(_, bytes)| bytes.len()).sum();
        let mut out = format!(
            "thumb|{}|v{}|in={}:",
            ctx.kind, ctx.algorithm_version, total_len
        )
        .into_bytes();
        for (_, bytes) in &ctx.inputs {
            out.extend_from_slice(bytes);
        }
        Ok(out)
    }
}

fn thumb_a() -> DerivativeId {
    DerivativeId::new("hero-thumb")
}

fn thumb_b() -> DerivativeId {
    DerivativeId::new("enemy-thumb")
}

fn recipe_id() -> RecipeId {
    RecipeId::new("texture.thumbnail")
}

fn tex_a() -> AssetId {
    AssetId::new("hero.png")
}

fn tex_b() -> AssetId {
    AssetId::new("enemy.png")
}

/// Registry with two textures, one thumbnail recipe bound to each.
fn setup() -> (RecipeRegistry, ThumbnailExecutor) {
    let mut reg = RecipeRegistry::new();
    reg.register_recipe(RecipeDefinition::new(recipe_id(), "texture.thumbnail", 1))
        .unwrap();
    reg.set_source(tex_a(), b"hero-pixels-v1".to_vec());
    reg.set_source(tex_b(), b"enemy-pixels-v1".to_vec());
    reg.register_derivative(DerivativeBinding {
        id: thumb_a(),
        recipe_id: recipe_id(),
        input_asset_ids: vec![tex_a()],
        params: serde_json::Value::Null,
    })
    .unwrap();
    reg.register_derivative(DerivativeBinding {
        id: thumb_b(),
        recipe_id: recipe_id(),
        input_asset_ids: vec![tex_b()],
        params: serde_json::Value::Null,
    })
    .unwrap();
    (reg, ThumbnailExecutor::new())
}

fn publish_both(reg: &mut RecipeRegistry, exec: &ThumbnailExecutor) {
    let report = reg.regenerate_stale(exec, Timestamp(100));
    assert!(
        report.failures.is_empty(),
        "setup publish failed: {:?}",
        report.failures
    );
    let published: BTreeSet<_> = report.published.iter().cloned().collect();
    assert_eq!(published, BTreeSet::from([thumb_a(), thumb_b()]));
}

/// AC(a): changing one texture regenerates ONLY its derivatives.
#[test]
fn changing_one_texture_regenerates_only_its_derivatives() {
    let (mut reg, exec) = setup();
    publish_both(&mut reg, &exec);
    assert_eq!(exec.calls(&thumb_a()), 1);
    assert_eq!(exec.calls(&thumb_b()), 1);
    let b_published_before = reg
        .derivative(&thumb_b())
        .unwrap()
        .published
        .clone()
        .unwrap();

    // Hero texture changes; enemy texture untouched.
    reg.set_source(tex_a(), b"hero-pixels-v2-longer".to_vec());
    assert!(reg.is_stale(&thumb_a()));
    assert!(!reg.is_stale(&thumb_b()));
    assert_eq!(reg.affected_by(&[tex_a()]), vec![thumb_a()]);

    let report = reg.regenerate_affected(&[tex_a()], &exec, Timestamp(200));
    assert_eq!(report.published, vec![thumb_a()]);
    assert!(
        report.failures.is_empty(),
        "unexpected failures: {:?}",
        report.failures
    );
    assert_eq!(exec.calls(&thumb_a()), 2, "affected derivative must re-run");
    assert_eq!(
        exec.calls(&thumb_b()),
        1,
        "unaffected derivative must NOT re-run"
    );

    let a_content = reg.effective(&thumb_a()).unwrap().content.to_vec();
    assert!(
        a_content
            .windows(b"hero-pixels-v2-longer".len())
            .any(|w| w == b"hero-pixels-v2-longer"),
        "regenerated thumbnail must derive from new bytes: {:?}",
        String::from_utf8_lossy(&a_content)
    );
    assert_eq!(
        reg.derivative(&thumb_b())
            .unwrap()
            .published
            .clone()
            .unwrap(),
        b_published_before,
        "untouched derivative keeps its published artifact byte-for-byte"
    );
}

/// AC(b): raising the algorithm version invalidates the cache even
/// though no input changed.
#[test]
fn algorithm_version_bump_invalidates_cache_without_input_change() {
    let (mut reg, exec) = setup();
    publish_both(&mut reg, &exec);
    let fp_before_a = reg.current_fingerprint(&thumb_a()).unwrap();
    let fp_before_b = reg.current_fingerprint(&thumb_b()).unwrap();

    reg.bump_recipe_algorithm_version(&recipe_id(), 2).unwrap();

    // Inputs byte-identical, yet fingerprints moved and both are stale.
    assert_ne!(reg.current_fingerprint(&thumb_a()).unwrap(), fp_before_a);
    assert_ne!(reg.current_fingerprint(&thumb_b()).unwrap(), fp_before_b);
    assert!(reg.is_stale(&thumb_a()));
    assert!(reg.is_stale(&thumb_b()));

    let report = reg.regenerate_stale(&exec, Timestamp(300));
    assert!(report.failures.is_empty());
    assert_eq!(report.published.len(), 2);
    assert_eq!(exec.calls(&thumb_a()), 2);
    assert_eq!(exec.calls(&thumb_b()), 2);

    for id in [thumb_a(), thumb_b()] {
        let published = reg.derivative(&id).unwrap().published.clone().unwrap();
        assert_eq!(published.algorithm_version, 2);
        assert!(
            published
                .content
                .starts_with(b"thumb|texture.thumbnail|v2|"),
            "artifact must be rebuilt by algorithm v2: {:?}",
            String::from_utf8_lossy(&published.content)
        );
        assert!(!reg.is_stale(&id));
    }
}

/// AC(c): a failing recipe preserves the previously published revision.
#[test]
fn failed_generation_preserves_published_revision() {
    let (mut reg, exec) = setup();
    publish_both(&mut reg, &exec);
    let published_before = reg
        .derivative(&thumb_a())
        .unwrap()
        .published
        .clone()
        .unwrap();
    let revision_before = reg.revision();

    reg.set_source(tex_a(), b"hero-pixels-v2".to_vec());
    exec.fail_for.borrow_mut().insert(thumb_a());

    let err = reg
        .regenerate(&thumb_a(), &exec, None, Timestamp(400))
        .expect_err("failing executor must error");
    assert!(
        matches!(err, RecipeError::GenerationFailed { .. }),
        "got {err:?}"
    );
    assert_eq!(
        exec.calls(&thumb_a()),
        2,
        "the failed attempt still ran once"
    );

    let record = reg.derivative(&thumb_a()).unwrap();
    assert_eq!(
        record.published.clone().unwrap(),
        published_before,
        "published artifact, fingerprint and revision must be intact"
    );
    assert_eq!(
        reg.revision(),
        revision_before,
        "failure must not move the revision"
    );
    assert!(
        record
            .last_error
            .as_deref()
            .unwrap()
            .contains("simulated generation failure"),
        "failure is recorded, not swallowed: {:?}",
        record.last_error
    );
    // Consumers still see the last good artifact.
    assert_eq!(
        reg.effective(&thumb_a()).unwrap().content,
        published_before.content.as_slice()
    );

    // Recovery: once the executor succeeds, the new candidate publishes.
    exec.fail_for.borrow_mut().clear();
    reg.regenerate(&thumb_a(), &exec, None, Timestamp(500))
        .unwrap();
    assert_ne!(
        reg.derivative(&thumb_a())
            .unwrap()
            .published
            .clone()
            .unwrap()
            .content,
        published_before.content
    );
    assert_eq!(reg.derivative(&thumb_a()).unwrap().last_error, None);
}

/// AC(d): a human override survives regeneration with visible provenance.
#[test]
fn human_override_survives_regeneration_with_provenance() {
    let (mut reg, exec) = setup();
    publish_both(&mut reg, &exec);

    reg.apply_human_override(
        &thumb_a(),
        b"hand-painted-thumbnail".to_vec(),
        Principal::User,
        Timestamp(1234),
        "fix the seam on the hero sprite",
    )
    .unwrap();

    let expected_provenance = Provenance::Human {
        author: Principal::User,
        at: Timestamp(1234),
        reason: "fix the seam on the hero sprite".to_string(),
    };
    assert_eq!(
        reg.provenance(&thumb_a()),
        Some(expected_provenance.clone())
    );
    assert_eq!(
        reg.effective(&thumb_a()).unwrap().content,
        b"hand-painted-thumbnail"
    );

    // Source changes and the derivative regenerates underneath...
    reg.set_source(tex_a(), b"hero-pixels-v2".to_vec());
    let report = reg.regenerate_affected(&[tex_a()], &exec, Timestamp(600));
    assert_eq!(report.published, vec![thumb_a()]);

    // ...but the effective content is still the human edit, with the
    // same provenance. The generated artifact refreshed underneath.
    assert_eq!(
        reg.effective(&thumb_a()).unwrap().content,
        b"hand-painted-thumbnail"
    );
    assert_eq!(reg.provenance(&thumb_a()), Some(expected_provenance));
    let generated = reg
        .derivative(&thumb_a())
        .unwrap()
        .published
        .clone()
        .unwrap();
    assert!(
        generated
            .content
            .windows(b"hero-pixels-v2".len())
            .any(|w| w == b"hero-pixels-v2"),
        "generated artifact underneath must reflect v2: {:?}",
        String::from_utf8_lossy(&generated.content)
    );
    assert!(reg.derivative(&thumb_a()).unwrap().human_override.is_some());

    // Clearing the override (returns it with provenance) re-exposes the
    // current generated artifact.
    let removed = reg.clear_human_override(&thumb_a()).unwrap();
    assert_eq!(removed.author, Principal::User);
    assert_eq!(removed.at, Timestamp(1234));
    assert_eq!(removed.reason, "fix the seam on the hero sprite");
    assert_eq!(
        reg.effective(&thumb_a()).unwrap().content,
        generated.content.as_slice()
    );
    assert!(matches!(
        reg.provenance(&thumb_a()),
        Some(Provenance::Generated { .. })
    ));
}

/// Cache hit: regenerating a fresh derivative never re-executes its recipe.
#[test]
fn fresh_derivative_is_not_reexecuted() {
    let (mut reg, exec) = setup();
    publish_both(&mut reg, &exec);

    let outcome = reg
        .regenerate(&thumb_a(), &exec, None, Timestamp(700))
        .unwrap();
    assert!(outcome.already_fresh);
    assert_eq!(
        exec.calls(&thumb_a()),
        1,
        "fresh cache hit must not re-run the recipe"
    );
}

/// Optimistic concurrency (C01 pattern): a stale expected_revision is
/// rejected before the executor runs and mutates nothing.
#[test]
fn stale_expected_revision_rejects_without_executing() {
    let (mut reg, exec) = setup();
    publish_both(&mut reg, &exec);
    let published_before = reg
        .derivative(&thumb_a())
        .unwrap()
        .published
        .clone()
        .unwrap();

    reg.set_source(tex_a(), b"hero-pixels-v2".to_vec());
    let err = reg
        .regenerate(&thumb_a(), &exec, Some(999_999), Timestamp(800))
        .expect_err("stale revision must be rejected");
    assert!(
        matches!(err, RecipeError::RevisionConflict { .. }),
        "got {err:?}"
    );
    assert_eq!(
        exec.calls(&thumb_a()),
        1,
        "executor must not run on revision conflict"
    );
    assert_eq!(
        reg.derivative(&thumb_a())
            .unwrap()
            .published
            .clone()
            .unwrap(),
        published_before
    );
}
