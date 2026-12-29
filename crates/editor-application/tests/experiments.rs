//! TASK-250 (PG04): isolated experiments and parametrized variants.
//!
//! Always-run coverage of AC1:
//! - three reproducible variants from the shipped deterministic
//!   platformer generator (same spec twice => same fingerprints
//!   and candidate hashes; omitted-vs-explicit schema defaults
//!   fingerprint equal; different seeds diverge), with the base
//!   document byte-identical after every run;
//! - publishing the selected variant goes only through the
//!   TASK-248 ChangeSet book (propose -> preview -> atomic apply
//!   on a clone; the original base stays intact), and a moved
//!   base conflicts typed instead of publishing;
//! - cancelling drops the candidates and rejects the pending
//!   proposal, mutating nothing; a pre-cancelled token stores
//!   nothing;
//! - budgets and schema bounds reject before/without storage;
//! - a non-publishable candidate (neither ops list nor entities
//!   fragment) can be generated and inspected but never proposed;
//! - the untrusted sandbox class without an effective provider
//!   fails closed (`sandbox_unavailable`) through the experiment
//!   lane too — nothing executes on the host, nothing is stored.
//!
//! Declared NOT_RUN: real OpenSandbox variant generation
//! (`#[ignore]`, needs the local server from
//! `docs/code-mode-opensandbox.md`) and GUI/MCP surfaces (no
//! bridge handler; publication rides the existing change-set
//! CLI/SDK surfaces — see the module docs in `experiments.rs`).
//!
//! The in-process lifecycle uses the test-only applier stub from
//! the changeset test pattern (create/delete/rename subset);
//! the publish path itself is the production `ChangeSetService`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use editor_application::ExperimentService;
use editor_application::InMemoryProjectStore;
use editor_application::experiments::{
    DEFAULT_MAX_ACCUMULATED_RUN_MS, ExperimentBudget, ExperimentError, ExperimentSpec,
    GeneratorStepSpec, SessionBudget, VariantSpec,
};
use editor_application::extension::ExtensionRegistry;
use editor_application::extension::generator::{
    CancellationToken, GeneratorClass, GeneratorError, GeneratorInput, GeneratorRegistry,
    NativeGenerator, PermissionGrants, install_generator, install_generator_from_dir,
    sandbox::SandboxConfig,
};
use editor_application::extension::kit::install_kit;
use editor_model::SceneDocument;
use editor_model::command::Command;
use editor_model::document::Entity;
use editor_model::ids::{LocalId, StableId};
use serde_json::{Value, json};

/// Test-only applier for the create/delete/rename subset (same
/// pattern as tests/changeset_service.rs).
struct StubApply;

impl editor_model::operation_log::ApplyCommandFn for StubApply {
    fn apply(
        &self,
        doc: &mut SceneDocument,
        cmd: &Command,
    ) -> Result<Command, editor_model::command::CommandError> {
        use editor_model::command::CommandError;
        match cmd {
            Command::CreateEntity {
                id,
                name,
                components,
            } => {
                doc.entities.push(Entity {
                    id: id.clone(),
                    local_id: LocalId::new(id.as_str()),
                    name: name.clone(),
                    parent: None,
                    components: components.clone(),
                    extension_data: Default::default(),
                });
                Ok(Command::DeleteEntity { id: id.clone() })
            }
            Command::DeleteEntity { id } => {
                let pos = doc
                    .entities
                    .iter()
                    .position(|e| &e.id == id)
                    .ok_or_else(|| CommandError::EntityNotFound(id.clone()))?;
                let removed = doc.entities.remove(pos);
                Ok(Command::CreateEntity {
                    id: id.clone(),
                    name: removed.name,
                    components: removed.components,
                })
            }
            Command::RenameEntity {
                entity_id,
                new_name,
                ..
            } => {
                let entity = doc
                    .entities
                    .iter_mut()
                    .find(|e| &e.id == entity_id)
                    .ok_or_else(|| CommandError::EntityNotFound(entity_id.clone()))?;
                let old = std::mem::replace(&mut entity.name, new_name.clone());
                Ok(Command::RenameEntity {
                    entity_id: entity_id.clone(),
                    old_name: None,
                    new_name: old,
                })
            }
            _ => Ok(Command::Noop {}),
        }
    }
}

fn repo_kit_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("kits/platformer")
}

fn repo_generator_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("kits/generators")
        .join(name)
}

/// Fresh in-memory project with the platformer kit and the
/// shipped native platformer generator installed.
fn setup_native_platformer() -> GeneratorRegistry {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    install_kit(
        &store,
        &mut extensions,
        &std::fs::read(repo_kit_dir().join("kit.json")).unwrap(),
    )
    .unwrap();
    let mut registry = GeneratorRegistry::with_builtins();
    install_generator_from_dir(
        &store,
        &mut extensions,
        &mut registry,
        &repo_generator_dir("platformer-native"),
        PermissionGrants::default(),
    )
    .unwrap();
    registry
}

fn doc_with_hero() -> SceneDocument {
    let mut doc = SceneDocument::default();
    doc.scene_id = "main".to_string();
    doc.name = "main".to_string();
    doc.entities.push(Entity {
        id: StableId::new("hero"),
        local_id: LocalId::new("hero"),
        name: "Hero".to_string(),
        parent: None,
        components: vec![],
        extension_data: Default::default(),
    });
    doc
}

fn doc_bytes(doc: &SceneDocument) -> Vec<u8> {
    serde_json::to_vec(doc).unwrap()
}

fn step(generator_id: &str, seed: u64, parameters: Value) -> GeneratorStepSpec {
    GeneratorStepSpec {
        generator_id: generator_id.to_string(),
        seed,
        parameters,
        step_id: String::new(),
        inputs: Vec::new(),
    }
}

/// Three variants of the shipped deterministic generator:
/// seeds 42/43/44, default parameters.
fn three_variant_spec(experiment_id: &str) -> ExperimentSpec {
    ExperimentSpec {
        experiment_id: experiment_id.to_string(),
        budget: ExperimentBudget::default(),
        variants: vec![
            VariantSpec {
                variant_id: "v42".to_string(),
                steps: vec![step("gen.platformer.fragment", 42, json!({}))],
            },
            VariantSpec {
                variant_id: "v43".to_string(),
                steps: vec![step("gen.platformer.fragment", 43, json!({}))],
            },
            VariantSpec {
                variant_id: "v44".to_string(),
                steps: vec![step("gen.platformer.fragment", 44, json!({}))],
            },
        ],
    }
}

fn fresh_token() -> CancellationToken {
    CancellationToken::with_timeout(Duration::from_secs(60))
}

#[test]
fn three_variants_reproducible_and_base_intact() {
    let registry = setup_native_platformer();
    let doc = doc_with_hero();
    let base_bytes = doc_bytes(&doc);
    let service = ExperimentService::new();

    let first = service
        .run_experiment(
            &registry,
            &doc,
            &three_variant_spec("exp-a"),
            &fresh_token(),
        )
        .expect("first run generates three variants");
    assert_eq!(first.variants.len(), 3);
    assert!(!first.base_revision.is_empty());
    assert_eq!(first.published_change_id, None);
    assert_eq!(doc_bytes(&doc), base_bytes, "base untouched by generation");

    // Different seeds diverge (seed-sensitive generator).
    let hashes: Vec<&str> = first
        .variants
        .iter()
        .map(|v| v.steps[0].candidate_sha256_hex.as_str())
        .collect();
    assert_ne!(hashes[0], hashes[1]);
    assert_ne!(hashes[1], hashes[2]);
    for variant in &first.variants {
        assert_eq!(variant.fingerprint_sha256_hex.len(), 64);
        assert_eq!(variant.steps.len(), 1);
        assert_eq!(variant.steps[0].generator_id, "gen.platformer.fragment");
        assert!(variant.steps[0].size_bytes > 0);
    }

    // Same spec again (new experiment id): identical fingerprints
    // and candidate hashes — reproducibility verified.
    let second = service
        .run_experiment(
            &registry,
            &doc,
            &three_variant_spec("exp-b"),
            &fresh_token(),
        )
        .expect("second run generates the same variants");
    for (a, b) in first.variants.iter().zip(second.variants.iter()) {
        assert_eq!(a.variant_id, b.variant_id);
        assert_eq!(
            a.fingerprint_sha256_hex, b.fingerprint_sha256_hex,
            "same seed+parameters must fingerprint identically"
        );
        assert_eq!(
            a.steps[0].candidate_sha256_hex, b.steps[0].candidate_sha256_hex,
            "same seed+parameters must produce the same artifact hash"
        );
    }
    assert_eq!(doc_bytes(&doc), base_bytes, "base untouched after re-run");

    // Omitting a parameter vs spelling its schema default: the
    // effective parameters are identical, so the fingerprint
    // must match too.
    let explicit = ExperimentSpec {
        experiment_id: "exp-c".to_string(),
        budget: ExperimentBudget::default(),
        variants: vec![VariantSpec {
            variant_id: "v42".to_string(),
            steps: vec![step(
                "gen.platformer.fragment",
                42,
                json!({
                    "platform_count": 2,
                    "pickup_count": 1,
                    "level_width": 800,
                    "enemy_speed": 60,
                }),
            )],
        }],
    };
    let third = service
        .run_experiment(&registry, &doc, &explicit, &fresh_token())
        .expect("explicit-defaults run");
    assert_eq!(
        third.variants[0].fingerprint_sha256_hex, first.variants[0].fingerprint_sha256_hex,
        "defaults applied vs spelled out must coincide"
    );
    assert_eq!(doc_bytes(&doc), base_bytes);

    // The book lists all three experiments in id order.
    let listed: Vec<String> = service
        .list()
        .iter()
        .map(|s| s.experiment_id.clone())
        .collect();
    assert_eq!(listed, vec!["exp-a", "exp-b", "exp-c"]);
}

#[test]
fn publish_selected_variant_only_via_changeset() {
    let registry = setup_native_platformer();
    let doc = doc_with_hero();
    let base_bytes = doc_bytes(&doc);
    let service = ExperimentService::new();
    service
        .run_experiment(
            &registry,
            &doc,
            &three_variant_spec("exp-pub"),
            &fresh_token(),
        )
        .unwrap();

    let summary = service
        .publish_variant(
            &doc,
            None,
            "exp-pub",
            "v42",
            "Agent",
            "agent:experiments",
            100,
        )
        .expect("publishes the selected variant into the ChangeSet book");
    assert_eq!(summary.id, "exp:exp-pub:v42");
    // Default fragment: ground + 2 platforms + enemy + 1 pickup.
    assert_eq!(summary.op_count, 5);
    assert_eq!(doc_bytes(&doc), base_bytes, "proposing mutates nothing");

    // The experiment records the pending publication; a second
    // publish while it is pending is typed.
    let inspected = service.inspect("exp-pub").expect("held");
    assert_eq!(
        inspected.published_change_id.as_deref(),
        Some("exp:exp-pub:v42")
    );
    let again = service
        .publish_variant(
            &doc,
            None,
            "exp-pub",
            "v43",
            "Agent",
            "agent:experiments",
            101,
        )
        .unwrap_err();
    assert_eq!(again.code().as_str(), "variant_already_published");

    // Preview rides the ChangeSet book on a clone: inspectable
    // diff, original base untouched.
    let preview = service
        .change_sets()
        .preview(&doc, None, "exp:exp-pub:v42", &StubApply)
        .expect("previews");
    assert_eq!(preview.diff.added_entities.len(), 5);
    assert_eq!(doc_bytes(&doc), base_bytes, "discardable preview");

    // Apply goes through the same book to a working copy; the
    // observed base instance remains byte-identical.
    let mut working = doc.clone();
    let applied = service
        .change_sets()
        .apply(&mut working, None, "exp:exp-pub:v42", &StubApply)
        .expect("atomic apply");
    assert_eq!(applied.ops.len(), 5);
    assert_eq!(working.entities.len(), 6, "hero + 5 fragment entities");
    assert!(working.entities.iter().any(|e| e.id.as_str() == "ground"));
    assert_eq!(
        doc_bytes(&doc),
        base_bytes,
        "apply hit the copy, not the base"
    );
}

#[test]
fn moved_base_conflicts_typed_on_publish() {
    let registry = setup_native_platformer();
    let mut doc = doc_with_hero();
    let service = ExperimentService::new();
    service
        .run_experiment(
            &registry,
            &doc,
            &three_variant_spec("exp-stale"),
            &fresh_token(),
        )
        .unwrap();

    // Another writer moves the base after the experiment ran.
    doc.entities[0].name = "MovedByOther".to_string();
    let moved_bytes = doc_bytes(&doc);

    let err = service
        .publish_variant(
            &doc,
            None,
            "exp-stale",
            "v42",
            "Agent",
            "agent:experiments",
            100,
        )
        .unwrap_err();
    assert_eq!(err.code().as_str(), "revision_conflict", "got {err:?}");
    assert_eq!(
        doc_bytes(&doc),
        moved_bytes,
        "conflicted publish writes nothing"
    );
    assert!(
        service.change_sets().inspect("exp:exp-stale:v42").is_none(),
        "nothing was proposed"
    );
}

#[test]
fn cancel_cleans_candidates_and_pending_proposal() {
    let registry = setup_native_platformer();
    let doc = doc_with_hero();
    let base_bytes = doc_bytes(&doc);
    let service = ExperimentService::new();
    service
        .run_experiment(
            &registry,
            &doc,
            &three_variant_spec("exp-cancel"),
            &fresh_token(),
        )
        .unwrap();
    service
        .publish_variant(
            &doc,
            None,
            "exp-cancel",
            "v42",
            "Agent",
            "agent:experiments",
            100,
        )
        .unwrap();
    assert!(
        service
            .change_sets()
            .inspect("exp:exp-cancel:v42")
            .is_some()
    );

    let outcome = service.cancel("exp-cancel").expect("cancel cleans up");
    assert_eq!(outcome.experiment_id, "exp-cancel");
    assert_eq!(outcome.dropped_variants, 3);
    assert_eq!(
        outcome.rejected_change_id.as_deref(),
        Some("exp:exp-cancel:v42")
    );

    assert!(
        service.inspect("exp-cancel").is_none(),
        "candidates dropped"
    );
    assert!(
        service
            .change_sets()
            .inspect("exp:exp-cancel:v42")
            .is_none(),
        "pending proposal rejected with the experiment"
    );
    assert_eq!(
        doc_bytes(&doc),
        base_bytes,
        "base intact byte-for-byte after cancel"
    );

    // Cancelling twice is typed, never a silent success.
    let err = service.cancel("exp-cancel").unwrap_err();
    assert_eq!(err.code().as_str(), "unknown_experiment");
}

#[test]
fn pre_cancelled_token_stores_nothing() {
    let registry = setup_native_platformer();
    let doc = doc_with_hero();
    let base_bytes = doc_bytes(&doc);
    let service = ExperimentService::new();
    let token = fresh_token();
    token.cancel();

    let err = service
        .run_experiment(&registry, &doc, &three_variant_spec("exp-x"), &token)
        .unwrap_err();
    assert_eq!(err.code().as_str(), "cancelled", "got {err:?}");
    assert!(service.list().is_empty(), "cancelled run stores nothing");
    assert_eq!(doc_bytes(&doc), base_bytes);
}

#[test]
fn budget_and_schema_bounds_store_nothing() {
    let registry = setup_native_platformer();
    let doc = doc_with_hero();
    let base_bytes = doc_bytes(&doc);
    let service = ExperimentService::new();

    // Experiment byte budget: the fragment far exceeds 10 bytes.
    let mut spec = three_variant_spec("exp-budget");
    spec.budget.max_total_output_bytes = 10;
    let err = service
        .run_experiment(&registry, &doc, &spec, &fresh_token())
        .unwrap_err();
    assert_eq!(err.code().as_str(), "budget_exceeded", "got {err:?}");
    assert!(service.inspect("exp-budget").is_none());

    // Schema bound: platform_count maximum is 8 in the manifest.
    let mut spec = three_variant_spec("exp-schema");
    spec.variants[0].steps[0].parameters = json!({ "platform_count": 99 });
    let err = service
        .run_experiment(&registry, &doc, &spec, &fresh_token())
        .unwrap_err();
    assert_eq!(err.code().as_str(), "invalid_parameter", "got {err:?}");
    assert!(service.inspect("exp-schema").is_none());

    // Duplicate variant ids are a spec error before anything runs.
    let mut spec = three_variant_spec("exp-dup");
    spec.variants[1].variant_id = "v42".to_string();
    let err = service
        .run_experiment(&registry, &doc, &spec, &fresh_token())
        .unwrap_err();
    assert_eq!(err.code().as_str(), "invalid_spec", "got {err:?}");

    // Duplicate experiment id is typed.
    service
        .run_experiment(
            &registry,
            &doc,
            &three_variant_spec("exp-once"),
            &fresh_token(),
        )
        .unwrap();
    let err = service
        .run_experiment(
            &registry,
            &doc,
            &three_variant_spec("exp-once"),
            &fresh_token(),
        )
        .unwrap_err();
    assert_eq!(err.code().as_str(), "duplicate_experiment", "got {err:?}");

    assert_eq!(
        doc_bytes(&doc),
        base_bytes,
        "base intact through every refusal"
    );
}

/// Test implementor whose candidate is opaque bytes — neither an
/// ops list nor an entities fragment.
struct OpaqueGenerator;

impl NativeGenerator for OpaqueGenerator {
    fn generate(
        &self,
        _input: &GeneratorInput,
        _token: &CancellationToken,
    ) -> Result<Vec<u8>, GeneratorError> {
        Ok(vec![7u8; 16])
    }
}

#[test]
fn non_publishable_candidate_is_inspectable_but_never_proposed() {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    let mut registry = GeneratorRegistry::empty();
    registry.register_native("opaque_test", Arc::new(OpaqueGenerator));
    let manifest = json!({
        "format_version": 1,
        "id": "gen.test.opaque",
        "version": "1.0.0",
        "algorithm_version": 1,
        "required_domain_version": "0.1",
        "class": GeneratorClass::Native,
        "entry": "opaque_test",
        "dependencies": [],
        "parameters_schema": {
            "type": "object",
            "additionalProperties": false,
            "properties": {},
            "required": []
        },
        "seed_sensitive": true,
        "budget": { "timeout_ms": 2000, "max_output_bytes": 65536 },
        "permissions": { "network": false, "write_assets": false }
    })
    .to_string()
    .into_bytes();
    install_generator(
        &store,
        &mut extensions,
        &mut registry,
        &manifest,
        None,
        PermissionGrants::default(),
    )
    .unwrap();

    let doc = doc_with_hero();
    let base_bytes = doc_bytes(&doc);
    let service = ExperimentService::new();
    let spec = ExperimentSpec {
        experiment_id: "exp-opaque".to_string(),
        budget: ExperimentBudget::default(),
        variants: vec![VariantSpec {
            variant_id: "only".to_string(),
            steps: vec![step("gen.test.opaque", 7, json!({}))],
        }],
    };
    service
        .run_experiment(&registry, &doc, &spec, &fresh_token())
        .expect("opaque candidate generates fine");

    let err = service
        .publish_variant(
            &doc,
            None,
            "exp-opaque",
            "only",
            "Agent",
            "agent:experiments",
            100,
        )
        .unwrap_err();
    assert_eq!(
        err.code().as_str(),
        "candidate_not_publishable",
        "got {err:?}"
    );
    assert!(service.change_sets().list().is_empty(), "nothing proposed");
    assert!(service.inspect("exp-opaque").is_some(), "still inspectable");
    assert_eq!(doc_bytes(&doc), base_bytes);
}

#[test]
fn sandbox_without_provider_fails_closed_and_stores_nothing() {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    install_kit(
        &store,
        &mut extensions,
        &std::fs::read(repo_kit_dir().join("kit.json")).unwrap(),
    )
    .unwrap();
    let mut registry = GeneratorRegistry::empty();
    // No effective provider: nonexistent harness binary and a
    // closed loopback URL. The sandbox lane must refuse typed
    // (sandbox_unavailable) — the script must never run on the
    // host as a fallback.
    registry.set_sandbox_config(SandboxConfig {
        code_mode_binary: Some(PathBuf::from("/nonexistent/editor-code-mode")),
        provider_url: Some("http://127.0.0.1:9".to_string()),
        provider_key: None,
    });
    install_generator_from_dir(
        &store,
        &mut extensions,
        &mut registry,
        &repo_generator_dir("platformer-sandbox"),
        PermissionGrants::default(),
    )
    .unwrap();

    let doc = doc_with_hero();
    let base_bytes = doc_bytes(&doc);
    let service = ExperimentService::new();
    let spec = ExperimentSpec {
        experiment_id: "exp-sandbox".to_string(),
        budget: ExperimentBudget::default(),
        variants: vec![VariantSpec {
            variant_id: "s42".to_string(),
            steps: vec![step("gen.platformer.fragment-sandbox", 42, json!({}))],
        }],
    };
    let err = service
        .run_experiment(&registry, &doc, &spec, &fresh_token())
        .unwrap_err();
    assert_eq!(err.code().as_str(), "sandbox_unavailable", "got {err:?}");
    assert!(
        matches!(
            err,
            ExperimentError::Generator(GeneratorError::SandboxUnavailable(_))
        ),
        "got {err:?}"
    );
    assert!(
        service.inspect("exp-sandbox").is_none(),
        "failed run stores nothing"
    );
    assert_eq!(doc_bytes(&doc), base_bytes, "base intact byte-for-byte");
}

// ---------------------------------------------------------------------------
// TASK-266: session budgets, retention/expiry, concurrency and
// cancellation propagated into the active generation.
// ---------------------------------------------------------------------------

/// Counting test implementor: records every invocation so a
/// test can prove a refused run executed nothing.
struct CountingGenerator {
    calls: Arc<AtomicUsize>,
    payload: Vec<u8>,
}

impl NativeGenerator for CountingGenerator {
    fn generate(
        &self,
        _input: &GeneratorInput,
        _token: &CancellationToken,
    ) -> Result<Vec<u8>, GeneratorError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.payload.clone())
    }
}

/// Shared counters of the slow cooperative generator.
#[derive(Clone, Default)]
struct SlowControl {
    calls: Arc<AtomicUsize>,
    started: Arc<AtomicBool>,
    ticks: Arc<AtomicUsize>,
}

/// Slow cooperative test implementor: `total_ticks` units of
/// `tick_delay` each, checking the token before every unit —
/// the shape shipped generators use, slowed down so a test can
/// cancel mid-generation and measure the work saved.
struct SlowGenerator {
    control: SlowControl,
    total_ticks: usize,
    tick_delay: Duration,
}

impl NativeGenerator for SlowGenerator {
    fn generate(
        &self,
        _input: &GeneratorInput,
        token: &CancellationToken,
    ) -> Result<Vec<u8>, GeneratorError> {
        self.control.calls.fetch_add(1, Ordering::SeqCst);
        self.control.started.store(true, Ordering::SeqCst);
        for _ in 0..self.total_ticks {
            token.check("gen.test.slow")?;
            self.control.ticks.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(self.tick_delay);
        }
        Ok(b"{\"ops\":[]}".to_vec())
    }
}

fn install_test_manifest(
    store: &InMemoryProjectStore,
    extensions: &mut ExtensionRegistry,
    registry: &mut GeneratorRegistry,
    id: &str,
    entry: &str,
    timeout_ms: u64,
    max_output_bytes: usize,
) {
    let manifest = json!({
        "format_version": 1,
        "id": id,
        "version": "1.0.0",
        "algorithm_version": 1,
        "required_domain_version": "0.1",
        "class": GeneratorClass::Native,
        "entry": entry,
        "dependencies": [],
        "parameters_schema": {
            "type": "object",
            "additionalProperties": false,
            "properties": {},
            "required": []
        },
        "seed_sensitive": true,
        "budget": { "timeout_ms": timeout_ms, "max_output_bytes": max_output_bytes },
        "permissions": { "network": false, "write_assets": false }
    })
    .to_string()
    .into_bytes();
    install_generator(
        store,
        extensions,
        registry,
        &manifest,
        None,
        PermissionGrants::default(),
    )
    .unwrap();
}

/// Registry holding only the counting generator.
fn counting_setup(
    payload: Vec<u8>,
    timeout_ms: u64,
    max_output_bytes: usize,
) -> (GeneratorRegistry, Arc<AtomicUsize>) {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    let mut registry = GeneratorRegistry::empty();
    let calls = Arc::new(AtomicUsize::new(0));
    registry.register_native(
        "counting_test",
        Arc::new(CountingGenerator {
            calls: Arc::clone(&calls),
            payload,
        }),
    );
    install_test_manifest(
        &store,
        &mut extensions,
        &mut registry,
        "gen.test.counting",
        "counting_test",
        timeout_ms,
        max_output_bytes,
    );
    (registry, calls)
}

/// Registry holding the slow generator plus the counting one.
fn slow_and_counting_setup(
    total_ticks: usize,
    tick_delay: Duration,
) -> (GeneratorRegistry, SlowControl, Arc<AtomicUsize>) {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    let mut registry = GeneratorRegistry::empty();
    let control = SlowControl::default();
    registry.register_native(
        "slow_test",
        Arc::new(SlowGenerator {
            control: control.clone(),
            total_ticks,
            tick_delay,
        }),
    );
    let calls = Arc::new(AtomicUsize::new(0));
    registry.register_native(
        "counting_test",
        Arc::new(CountingGenerator {
            calls: Arc::clone(&calls),
            payload: vec![7u8; 16],
        }),
    );
    install_test_manifest(
        &store,
        &mut extensions,
        &mut registry,
        "gen.test.slow",
        "slow_test",
        10_000,
        65_536,
    );
    install_test_manifest(
        &store,
        &mut extensions,
        &mut registry,
        "gen.test.counting",
        "counting_test",
        2_000,
        65_536,
    );
    (registry, control, calls)
}

/// Registry holding only the slow generator.
fn slow_setup(
    total_ticks: usize,
    tick_delay: Duration,
    timeout_ms: u64,
) -> (GeneratorRegistry, SlowControl) {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    let mut registry = GeneratorRegistry::empty();
    let control = SlowControl::default();
    registry.register_native(
        "slow_test",
        Arc::new(SlowGenerator {
            control: control.clone(),
            total_ticks,
            tick_delay,
        }),
    );
    install_test_manifest(
        &store,
        &mut extensions,
        &mut registry,
        "gen.test.slow",
        "slow_test",
        timeout_ms,
        65_536,
    );
    (registry, control)
}

fn wait_started(flag: &AtomicBool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while !flag.load(Ordering::SeqCst) {
        assert!(
            std::time::Instant::now() < deadline,
            "slow generator never started"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Poll until the slow generator's tick counter reaches
/// `at_least`: generation is demonstrably mid-flight at a
/// known work count, whatever the scheduler does (TASK-294).
fn wait_ticks_at_least(counter: &AtomicUsize, at_least: usize) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while counter.load(Ordering::SeqCst) < at_least {
        assert!(
            std::time::Instant::now() < deadline,
            "slow generator never reached tick {at_least}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Poll until the tick counter has not moved for `stable_for`
/// (several tick periods) and return the settled count: a
/// generator still running ticks every tick period, so a
/// quiet span of that length means it has unwound (TASK-294).
fn wait_ticks_stable(counter: &AtomicUsize, stable_for: Duration) -> usize {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let mut last = counter.load(Ordering::SeqCst);
    let mut since = std::time::Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(5));
        let now = std::time::Instant::now();
        assert!(now < deadline, "slow generator tick counter never settled");
        let current = counter.load(Ordering::SeqCst);
        if current != last {
            last = current;
            since = now;
        } else if now.duration_since(since) >= stable_for {
            return last;
        }
    }
}

fn one_variant_spec(experiment_id: &str, generator_id: &str, seed: u64) -> ExperimentSpec {
    ExperimentSpec {
        experiment_id: experiment_id.to_string(),
        budget: ExperimentBudget::default(),
        variants: vec![VariantSpec {
            variant_id: "only".to_string(),
            steps: vec![step(generator_id, seed, json!({}))],
        }],
    }
}

#[test]
fn session_variant_budget_rejects_without_executing() {
    let (registry, calls) = counting_setup(vec![7u8; 16], 2_000, 65_536);
    let doc = doc_with_hero();

    // Invalid session budgets are typed at construction.
    let invalid = SessionBudget {
        max_retained_variants: 0,
        ..Default::default()
    };
    assert_eq!(
        invalid.validate().unwrap_err().code().as_str(),
        "invalid_spec"
    );
    assert_eq!(
        ExperimentService::with_session_budget(invalid)
            .unwrap_err()
            .code()
            .as_str(),
        "invalid_spec"
    );

    let service = ExperimentService::with_session_budget(SessionBudget {
        max_retained_variants: 2,
        ..Default::default()
    })
    .expect("valid budget");
    let spec = |experiment_id: &str, seeds: &[u64]| ExperimentSpec {
        experiment_id: experiment_id.to_string(),
        budget: ExperimentBudget::default(),
        variants: seeds
            .iter()
            .map(|seed| VariantSpec {
                variant_id: format!("v{seed}"),
                steps: vec![step("gen.test.counting", *seed, json!({}))],
            })
            .collect(),
    };

    service
        .run_experiment(&registry, &doc, &spec("exp-1", &[1, 2]), &fresh_token())
        .expect("first run fits the session budget");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let usage = service.session_usage();
    assert_eq!(usage.retained_experiments, 1);
    assert_eq!(usage.retained_variants, 2);
    assert_eq!(usage.retained_bytes, 32, "2 variants x 16-byte candidates");

    let err = service
        .run_experiment(&registry, &doc, &spec("exp-2", &[3]), &fresh_token())
        .unwrap_err();
    assert_eq!(
        err.code().as_str(),
        "session_budget_exceeded",
        "got {err:?}"
    );
    assert_eq!(err.error_object()["dimension"], "variants");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "a session-refused run must execute nothing"
    );
    assert!(service.inspect("exp-2").is_none(), "nothing stored");
}

#[test]
fn session_byte_budget_rejects_without_executing() {
    // Manifest reserves 100 worst-case bytes per step; the
    // counting payload actually retains 16.
    let (registry, calls) = counting_setup(vec![7u8; 16], 2_000, 100);
    let doc = doc_with_hero();

    // A 90-byte session cap refuses admission (100 reserved >
    // 90 available) before anything executes.
    let tight = ExperimentService::with_session_budget(SessionBudget {
        max_retained_bytes: 90,
        ..Default::default()
    })
    .expect("valid budget");
    let err = tight
        .run_experiment(
            &registry,
            &doc,
            &one_variant_spec("exp-tight", "gen.test.counting", 1),
            &fresh_token(),
        )
        .unwrap_err();
    assert_eq!(
        err.code().as_str(),
        "session_budget_exceeded",
        "got {err:?}"
    );
    assert_eq!(err.error_object()["dimension"], "bytes");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "a byte-refused run must execute nothing"
    );

    // A 120-byte cap admits two runs (0+100, then 16+100 <=
    // 120) retaining 32 actual bytes; the third reserves 100
    // more (32+100 > 120) and is refused without executing.
    let service = ExperimentService::with_session_budget(SessionBudget {
        max_retained_bytes: 120,
        ..Default::default()
    })
    .expect("valid budget");
    service
        .run_experiment(
            &registry,
            &doc,
            &one_variant_spec("exp-a", "gen.test.counting", 1),
            &fresh_token(),
        )
        .unwrap();
    service
        .run_experiment(
            &registry,
            &doc,
            &one_variant_spec("exp-b", "gen.test.counting", 2),
            &fresh_token(),
        )
        .unwrap();
    assert_eq!(service.session_usage().retained_bytes, 32);
    let err = service
        .run_experiment(
            &registry,
            &doc,
            &one_variant_spec("exp-c", "gen.test.counting", 3),
            &fresh_token(),
        )
        .unwrap_err();
    assert_eq!(
        err.code().as_str(),
        "session_budget_exceeded",
        "got {err:?}"
    );
    assert_eq!(err.error_object()["dimension"], "bytes");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "third run executed nothing"
    );
}

#[test]
fn expired_candidates_free_session_budget() {
    let registry = setup_native_platformer();
    let doc = doc_with_hero();
    let service = ExperimentService::with_session_budget(SessionBudget {
        max_retained_variants: 1,
        retention_ms: 200,
        ..Default::default()
    })
    .expect("valid budget");
    let spec = |experiment_id: &str| ExperimentSpec {
        experiment_id: experiment_id.to_string(),
        budget: ExperimentBudget::default(),
        variants: vec![VariantSpec {
            variant_id: "only".to_string(),
            steps: vec![step("gen.platformer.fragment", 42, json!({}))],
        }],
    };

    service
        .run_experiment(&registry, &doc, &spec("exp-old"), &fresh_token())
        .unwrap();
    assert_eq!(service.session_usage().retained_variants, 1);

    // The single retained slot is taken: a new experiment is
    // refused typed before executing.
    let err = service
        .run_experiment(&registry, &doc, &spec("exp-new"), &fresh_token())
        .unwrap_err();
    assert_eq!(
        err.code().as_str(),
        "session_budget_exceeded",
        "got {err:?}"
    );

    // Publishing protects the run from expiry while its
    // ChangeSet is still pending in the book.
    service
        .publish_variant(
            &doc,
            None,
            "exp-old",
            "only",
            "Agent",
            "agent:experiments",
            100,
        )
        .unwrap();
    std::thread::sleep(Duration::from_millis(260));
    let outcome = service.prune_expired();
    assert_eq!(
        outcome.expired_experiments, 0,
        "a pending publication must survive expiry"
    );
    assert_eq!(service.session_usage().retained_variants, 1);

    // Applying through the book resolves the publication; the
    // run is now past its TTL and expirable, and expiry drops
    // its bytes so the counter falls and a new variant fits.
    let mut working = doc.clone();
    service
        .change_sets()
        .apply(&mut working, None, "exp:exp-old:only", &StubApply)
        .expect("apply resolves the publication");
    let outcome = service.prune_expired();
    assert_eq!(outcome.expired_experiments, 1);
    assert_eq!(outcome.freed_variants, 1);
    assert!(outcome.freed_bytes > 0, "expiry must free retained bytes");
    let usage = service.session_usage();
    assert_eq!(usage.retained_variants, 0);
    assert_eq!(usage.retained_bytes, 0);
    assert!(service.inspect("exp-old").is_none(), "expired run is gone");

    service
        .run_experiment(&registry, &doc, &spec("exp-new"), &fresh_token())
        .expect("the freed slot admits the new run");
}

#[test]
fn accumulated_run_time_budget_rejects_new_runs() {
    // TASK-311: the inherited default is finite — a session
    // that never states the cap does not start unlimited,
    // whether the budget comes from `Default` or from a
    // serialized form missing the field; an explicit `0`
    // (built or spelled out) still means unlimited.
    assert_eq!(
        SessionBudget::default().max_accumulated_run_ms,
        DEFAULT_MAX_ACCUMULATED_RUN_MS
    );
    assert!(
        DEFAULT_MAX_ACCUMULATED_RUN_MS > 0,
        "the inherited accumulated-time cap must be finite"
    );
    let mut archived = json!({
        "max_retained_experiments": 32,
        "max_retained_variants": 128,
        "max_retained_bytes": 33_554_432,
        "max_concurrent_runs": 2,
        "retention_ms": 3_600_000
    });
    let inherited: SessionBudget = serde_json::from_value(archived.clone())
        .expect("budget without the time cap inherits the finite default");
    assert_eq!(
        inherited.max_accumulated_run_ms, DEFAULT_MAX_ACCUMULATED_RUN_MS,
        "a missing field must not silently re-disable the cap"
    );
    archived["max_accumulated_run_ms"] = json!(0);
    let explicit_zero: SessionBudget =
        serde_json::from_value(archived).expect("explicit 0 deserializes as the unlimited opt-out");
    assert_eq!(
        explicit_zero.max_accumulated_run_ms, 0,
        "explicitly requested 0 stays unlimited"
    );

    // A slow run of 10 ticks x 10 ms measures ~100 ms of
    // accumulated wall-clock, filling the 50 ms cap; the next
    // run is refused typed before executing anything (the
    // counting generator is never invoked).
    let (registry, _control, counting_calls) =
        slow_and_counting_setup(10, Duration::from_millis(10));
    let doc = doc_with_hero();
    let service = ExperimentService::with_session_budget(SessionBudget {
        max_accumulated_run_ms: 50,
        ..Default::default()
    })
    .expect("valid budget");

    service
        .run_experiment(
            &registry,
            &doc,
            &one_variant_spec("exp-slow", "gen.test.slow", 1),
            &fresh_token(),
        )
        .expect("slow run completes under its manifest budget");
    let usage = service.session_usage();
    assert!(
        usage.accumulated_run_ms >= 50,
        "measured run time must accumulate, got {} ms",
        usage.accumulated_run_ms
    );

    let err = service
        .run_experiment(
            &registry,
            &doc,
            &one_variant_spec("exp-next", "gen.test.counting", 1),
            &fresh_token(),
        )
        .unwrap_err();
    assert_eq!(
        err.code().as_str(),
        "session_budget_exceeded",
        "got {err:?}"
    );
    assert_eq!(err.error_object()["dimension"], "accumulated_run_ms");
    assert_eq!(
        counting_calls.load(Ordering::SeqCst),
        0,
        "a time-refused run must execute nothing"
    );
}

#[test]
fn concurrent_run_limit_rejects_typed_without_executing() {
    let (registry, control, counting_calls) =
        slow_and_counting_setup(100, Duration::from_millis(20));
    let doc = doc_with_hero();
    let service = ExperimentService::with_session_budget(SessionBudget {
        max_concurrent_runs: 1,
        ..Default::default()
    })
    .expect("valid budget");
    let token_a = Arc::new(CancellationToken::with_timeout(Duration::from_secs(60)));
    let spec_a = one_variant_spec("exp-a", "gen.test.slow", 1);
    let spec_b = one_variant_spec("exp-b", "gen.test.counting", 1);

    let (result_a, err_b) = std::thread::scope(|scope| {
        let handle = scope.spawn(|| service.run_experiment(&registry, &doc, &spec_a, &token_a));
        wait_started(&control.started);
        // The single slot is held by the slow run: the second
        // run is refused typed, without executing any step.
        let err_b = service
            .run_experiment(&registry, &doc, &spec_b, &fresh_token())
            .unwrap_err();
        token_a.cancel();
        let result_a = handle.join().expect("run thread panicked");
        (result_a, err_b)
    });

    assert_eq!(
        err_b.code().as_str(),
        "too_many_concurrent_runs",
        "got {err_b:?}"
    );
    assert_eq!(
        counting_calls.load(Ordering::SeqCst),
        0,
        "concurrency-refused run executed nothing"
    );
    assert_eq!(result_a.unwrap_err().code().as_str(), "cancelled");
    assert_eq!(
        service.session_usage().active_runs,
        0,
        "the slot frees on cancellation"
    );

    service
        .run_experiment(&registry, &doc, &spec_b, &fresh_token())
        .expect("the freed slot admits the run");
    assert_eq!(counting_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn slow_generation_completes_when_not_cancelled() {
    // Control for the cancellation test below: the same slow
    // cooperative generator runs to completion and stores its
    // candidate when nobody cancels.
    let (registry, control) = slow_setup(10, Duration::from_millis(10), 5_000);
    let doc = doc_with_hero();
    let service = ExperimentService::new();
    let summary = service
        .run_experiment(
            &registry,
            &doc,
            &one_variant_spec("exp-slow-ok", "gen.test.slow", 1),
            &fresh_token(),
        )
        .expect("uncancelled slow run completes");
    assert_eq!(summary.variants.len(), 1);
    assert_eq!(control.ticks.load(Ordering::SeqCst), 10);
    assert!(service.inspect("exp-slow-ok").is_some());
}

#[test]
fn cancel_during_active_generation_stops_work_and_stores_nothing() {
    // Declared measurement method (TASK-294, audit H5):
    // PRIMARY, deterministic — WORK UNITS in the generator's
    // tick counter. Cancellation is requested as soon as the
    // counter shows generation demonstrably mid-flight (tick
    // >= 3 of 50, reached by polling the counter, not by a
    // fixed sleep), and the blocking asserts are that the
    // counter stops far short of 50 (ticks < 25) and never
    // advances again after the cancelled run returned (two
    // stability observations; the generator thread is
    // abandoned by `run_native` and unwinds cooperatively at
    // its next token check, so the settle poll absorbs its
    // last in-flight tick). DIAGNOSTIC ONLY — wall-clock from
    // run start to thread join (an uncancelled run needs
    // ~1000 ms: 50 ticks x 20 ms, manifest budget 5000 ms) is
    // measured and printed but NOT asserted: under the
    // CPU-capped `bld` slice a scheduling stall alone can
    // exceed 500 ms, turning any elapsed bound into a flake
    // with no underlying defect.
    let (registry, control) = slow_setup(50, Duration::from_millis(20), 5_000);
    let doc = doc_with_hero();
    let base_bytes = doc_bytes(&doc);
    let service = ExperimentService::new();
    let token = Arc::new(CancellationToken::with_timeout(Duration::from_secs(60)));
    let spec = one_variant_spec("exp-cancel-live", "gen.test.slow", 1);

    let started_at = std::time::Instant::now();
    let result = std::thread::scope(|scope| {
        let handle = scope.spawn(|| service.run_experiment(&registry, &doc, &spec, &token));
        wait_started(&control.started);
        wait_ticks_at_least(&control.ticks, 3);
        token.cancel();
        handle.join().expect("run thread panicked")
    });
    let elapsed = started_at.elapsed();

    let err = result.unwrap_err();
    assert_eq!(err.code().as_str(), "cancelled", "got {err:?}");

    let ticks = wait_ticks_stable(&control.ticks, Duration::from_millis(120));
    eprintln!(
        "TASK-294 cancel measurement (diagnostic, not asserted): elapsed={elapsed:?} ticks={ticks}/50 (uncancelled: ~1000 ms / 50 ticks)"
    );
    assert!(
        ticks < 25,
        "the generator must stop far short of its 50 ticks, stopped at {ticks}"
    );
    assert_eq!(
        wait_ticks_stable(&control.ticks, Duration::from_millis(120)),
        ticks,
        "no generation work may continue after the cancelled run returned"
    );

    assert!(
        service.inspect("exp-cancel-live").is_none(),
        "nothing stored"
    );
    let usage = service.session_usage();
    assert_eq!(usage.retained_variants, 0);
    assert_eq!(
        usage.retained_bytes, 0,
        "the cancelled variant retains nothing"
    );
    assert_eq!(usage.active_runs, 0);

    // No half-generated candidate is publishable.
    let err = service
        .publish_variant(
            &doc,
            None,
            "exp-cancel-live",
            "only",
            "Agent",
            "agent:experiments",
            100,
        )
        .unwrap_err();
    assert_eq!(err.code().as_str(), "unknown_experiment", "got {err:?}");
    assert_eq!(doc_bytes(&doc), base_bytes, "base intact byte-for-byte");
}
