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
use std::time::Duration;

use editor_application::ExperimentService;
use editor_application::InMemoryProjectStore;
use editor_application::experiments::{
    ExperimentBudget, ExperimentError, ExperimentSpec, GeneratorStepSpec, VariantSpec,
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
    assert_eq!(again.code(), "variant_already_published");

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
    assert_eq!(err.code(), "revision_conflict", "got {err:?}");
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
    assert_eq!(err.code(), "unknown_experiment");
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
    assert_eq!(err.code(), "cancelled", "got {err:?}");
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
    assert_eq!(err.code(), "budget_exceeded", "got {err:?}");
    assert!(service.inspect("exp-budget").is_none());

    // Schema bound: platform_count maximum is 8 in the manifest.
    let mut spec = three_variant_spec("exp-schema");
    spec.variants[0].steps[0].parameters = json!({ "platform_count": 99 });
    let err = service
        .run_experiment(&registry, &doc, &spec, &fresh_token())
        .unwrap_err();
    assert_eq!(err.code(), "invalid_parameter", "got {err:?}");
    assert!(service.inspect("exp-schema").is_none());

    // Duplicate variant ids are a spec error before anything runs.
    let mut spec = three_variant_spec("exp-dup");
    spec.variants[1].variant_id = "v42".to_string();
    let err = service
        .run_experiment(&registry, &doc, &spec, &fresh_token())
        .unwrap_err();
    assert_eq!(err.code(), "invalid_spec", "got {err:?}");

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
    assert_eq!(err.code(), "duplicate_experiment", "got {err:?}");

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
    assert_eq!(err.code(), "candidate_not_publishable", "got {err:?}");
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
    assert_eq!(err.code(), "sandbox_unavailable", "got {err:?}");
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
