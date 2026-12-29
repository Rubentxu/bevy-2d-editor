//! TASK-265 (CC03): typed composition of generators.
//!
//! Always-run coverage of the acceptance criteria:
//! - AC1: a three-step chain rig → studio → motion where
//!   each step consumes the previous step's typed artifact
//!   reference produces the expected composite (the motion
//!   clip's tracks are bones of the rig the first step
//!   produced); same seed + parameters reproduce the same
//!   composite fingerprint, and changing the first step's
//!   size changes the final clip (the data really flows).
//!   The composite is also recomputed independently through
//!   `execute_candidate_with_inputs` and must hash-equal the
//!   experiment's steps.
//! - AC2: an incompatible edge fails typed
//!   (`incompatible_input`) before the consumer executes —
//!   pre-flight kind mismatch executes nothing at all
//!   (counting producer stays at 0), a wrong SHA-256 pin
//!   executes the producer but not the consumer (counting
//!   consumer stays at 0); a correct pin composes. Missing
//!   declared inputs and unknown/forward/self references
//!   fail typed too. The base document stays byte-identical
//!   in every case, and publishing a composed variant still
//!   goes only through the ChangeSet book (the final clip
//!   is not a publishable candidate shape, so publication
//!   fails typed and proposes nothing).
//! - A sandbox step handed typed inputs fails typed
//!   (`sandbox_composition_unsupported`) before any sandbox
//!   starts: typed composition is native-lane only.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use editor_application::ExperimentService;
use editor_application::InMemoryProjectStore;
use editor_application::experiments::{
    ExperimentBudget, ExperimentError, ExperimentSpec, GeneratorStepSpec, StepInputRef, VariantSpec,
};
use editor_application::extension::ExtensionRegistry;
use editor_application::extension::generator::{
    CancellationToken, GeneratorError, GeneratorInput, GeneratorRegistry, NativeGenerator,
    PermissionGrants, ResolvedInputArtifact, TypedArtifactRef, execute_candidate,
    execute_candidate_with_inputs, install_generator, install_generator_from_dir,
    rig_templates::RigTemplateGenerator,
};
use editor_application::extension::kit::install_kit;
use editor_model::SceneDocument;
use editor_model::bone_clip::BoneClip;
use editor_model::document::Entity;
use editor_model::ids::{LocalId, StableId};
use editor_model::rig_studio::RigStudioState;
use editor_model::rig_templates::{RigTemplateBundle, RigTemplateKind};
use serde_json::{Value, json};

fn repo_generator_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("kits/generators")
        .join(name)
}

fn fresh_token() -> CancellationToken {
    CancellationToken::with_timeout(Duration::from_secs(60))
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

fn step(
    generator_id: &str,
    step_id: &str,
    seed: u64,
    parameters: Value,
    inputs: Vec<StepInputRef>,
) -> GeneratorStepSpec {
    GeneratorStepSpec {
        generator_id: generator_id.to_string(),
        seed,
        parameters,
        step_id: step_id.to_string(),
        inputs,
    }
}

fn input_ref(step_id: &str, kind: &str) -> StepInputRef {
    StepInputRef {
        step_id: step_id.to_string(),
        kind: kind.to_string(),
        sha256_hex: None,
    }
}

/// Fresh registry with the shipped rig pipeline installed:
/// `gen.rig.biped` → `gen.rig.studio` → `gen.motion.clip`.
fn setup_rig_chain() -> GeneratorRegistry {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    let mut registry = GeneratorRegistry::with_builtins();
    for dir in ["rig-biped", "rig-studio", "motion-clip"] {
        install_generator_from_dir(
            &store,
            &mut extensions,
            &mut registry,
            &repo_generator_dir(dir),
            PermissionGrants::default(),
        )
        .unwrap_or_else(|e| panic!("install {dir}: {e}"));
    }
    registry
}

/// The three-step typed chain; `size` drives step 1 only.
fn chain_spec(experiment_id: &str, size: u64) -> ExperimentSpec {
    ExperimentSpec {
        experiment_id: experiment_id.to_string(),
        budget: ExperimentBudget::default(),
        variants: vec![VariantSpec {
            variant_id: "chain".to_string(),
            steps: vec![
                step(
                    "gen.rig.biped",
                    "rig",
                    7,
                    json!({ "size": size, "segments": 2 }),
                    vec![],
                ),
                step(
                    "gen.rig.studio",
                    "studio",
                    7,
                    json!({}),
                    vec![input_ref("rig", "rig-template-bundle")],
                ),
                step(
                    "gen.motion.clip",
                    "motion",
                    7,
                    json!({ "motion": "walk", "fps": 12 }),
                    vec![input_ref("studio", "rig-studio-state")],
                ),
            ],
        }],
    }
}

fn resolved(
    step_id: &str,
    kind: &str,
    candidate: &editor_application::extension::generator::GeneratedCandidate,
) -> ResolvedInputArtifact {
    ResolvedInputArtifact {
        artifact_ref: TypedArtifactRef {
            step_id: step_id.to_string(),
            generator_id: candidate.generator_id.clone(),
            version: candidate.version.clone(),
            kind: kind.to_string(),
            sha256_hex: candidate.sha256_hex.clone(),
            size_bytes: candidate.bytes.len(),
        },
        bytes: candidate.bytes.clone(),
    }
}

#[test]
fn three_step_typed_chain_composes_and_reproduces() {
    let registry = setup_rig_chain();
    let doc = doc_with_hero();
    let base_bytes = doc_bytes(&doc);
    let service = ExperimentService::new();

    let first = service
        .run_experiment(&registry, &doc, &chain_spec("typed-a", 180), &fresh_token())
        .expect("typed chain runs");
    assert_eq!(doc_bytes(&doc), base_bytes, "base untouched");
    let steps = &first.variants[0].steps;
    assert_eq!(steps.len(), 3);
    let ids: Vec<&str> = steps.iter().map(|s| s.step_id.as_str()).collect();
    assert_eq!(ids, ["rig", "studio", "motion"]);
    let kinds: Vec<&str> = steps.iter().map(|s| s.output_kind.as_str()).collect();
    assert_eq!(
        kinds,
        ["rig-template-bundle", "rig-studio-state", "bone-clip"]
    );
    assert!(steps[0].input_refs.is_empty());
    assert_eq!(steps[1].input_refs.len(), 1);
    assert_eq!(steps[1].input_refs[0].step_id, "rig");
    assert_eq!(steps[1].input_refs[0].kind, "rig-template-bundle");
    assert_eq!(
        steps[1].input_refs[0].sha256_hex, steps[0].candidate_sha256_hex,
        "step 2 resolved the exact candidate step 1 produced"
    );
    assert_eq!(steps[2].input_refs[0].step_id, "studio");
    assert_eq!(
        steps[2].input_refs[0].sha256_hex,
        steps[1].candidate_sha256_hex
    );

    // Independent recomputation through the core execution
    // API must hash-equal every experiment step.
    let rig = execute_candidate(
        &registry,
        "gen.rig.biped",
        Some(7),
        &json!({ "size": 180, "segments": 2 }),
    )
    .unwrap();
    assert_eq!(rig.sha256_hex, steps[0].candidate_sha256_hex);
    assert_eq!(rig.output_kind, "rig-template-bundle");
    let studio = execute_candidate_with_inputs(
        &registry,
        "gen.rig.studio",
        Some(7),
        &json!({}),
        vec![resolved("rig", "rig-template-bundle", &rig)],
    )
    .unwrap();
    assert_eq!(studio.sha256_hex, steps[1].candidate_sha256_hex);
    let motion = execute_candidate_with_inputs(
        &registry,
        "gen.motion.clip",
        Some(7),
        &json!({ "motion": "walk", "fps": 12 }),
        vec![resolved("studio", "rig-studio-state", &studio)],
    )
    .unwrap();
    assert_eq!(motion.sha256_hex, steps[2].candidate_sha256_hex);

    // The composite is the expected one: the studio state
    // carries step 1's skeleton verbatim, and the baked
    // walk clip animates bones of that skeleton.
    let bundle: RigTemplateBundle = serde_json::from_slice(&rig.bytes).unwrap();
    let state: RigStudioState = serde_json::from_slice(&studio.bytes).unwrap();
    let bundle_bones: Vec<&str> = bundle
        .skeleton
        .bones
        .iter()
        .map(|b| b.id.as_str())
        .collect();
    let state_bones: Vec<&str> = state.skeleton.bones.iter().map(|b| b.id.as_str()).collect();
    assert_eq!(
        bundle_bones, state_bones,
        "studio consumed the rig verbatim"
    );
    let clip: BoneClip = serde_json::from_slice(&motion.bytes).unwrap();
    assert_eq!(clip.name, "walk");
    assert!(clip.duration_ms > 0.0);
    assert!(!clip.tracks.is_empty(), "walk clip animates bones");
    for track in &clip.tracks {
        assert!(
            bundle_bones.contains(&track.bone.as_str()),
            "clip track '{}' must be a bone of the produced rig",
            track.bone
        );
    }

    // Same seed + parameters => identical composite.
    let second = service
        .run_experiment(&registry, &doc, &chain_spec("typed-b", 180), &fresh_token())
        .expect("re-run");
    assert_eq!(
        second.variants[0].fingerprint_sha256_hex,
        first.variants[0].fingerprint_sha256_hex
    );
    assert_eq!(
        second.variants[0].steps[2].candidate_sha256_hex,
        steps[2].candidate_sha256_hex
    );

    // Changing step 1's size flows through the chain: the
    // final clip differs (data dependence, not decoration).
    let third = service
        .run_experiment(&registry, &doc, &chain_spec("typed-c", 90), &fresh_token())
        .expect("smaller rig run");
    assert_ne!(
        third.variants[0].steps[0].candidate_sha256_hex,
        steps[0].candidate_sha256_hex
    );
    assert_ne!(
        third.variants[0].steps[2].candidate_sha256_hex, steps[2].candidate_sha256_hex,
        "motion must consume the studio/rig data"
    );
    assert_eq!(doc_bytes(&doc), base_bytes, "base untouched throughout");

    // Publishing the composed variant still goes only
    // through the ChangeSet book: the final clip candidate
    // is not an ops/entities shape, so this fails typed,
    // proposes nothing, and writes nothing.
    let err = service
        .publish_variant(&doc, None, "typed-a", "chain", "Agent", "agent:cc03", 100)
        .unwrap_err();
    assert_eq!(
        err.code().as_str(),
        "candidate_not_publishable",
        "got {err:?}"
    );
    assert!(service.change_sets().inspect("exp:typed-a:chain").is_none());
    assert_eq!(doc_bytes(&doc), base_bytes);
}

/// Counting producer: delegating to the real biped rig
/// generator proves *whether* a step executed.
struct CountingRig {
    executions: Arc<AtomicUsize>,
}

impl NativeGenerator for CountingRig {
    fn generate(
        &self,
        input: &GeneratorInput,
        token: &CancellationToken,
    ) -> Result<Vec<u8>, GeneratorError> {
        self.executions.fetch_add(1, Ordering::SeqCst);
        RigTemplateGenerator {
            kind: RigTemplateKind::Biped,
        }
        .generate(input, token)
    }
}

/// Counting consumer: counts, then passes the consumed
/// artifact's bytes through as its own candidate.
struct CountingConsumer {
    executions: Arc<AtomicUsize>,
}

impl NativeGenerator for CountingConsumer {
    fn generate(
        &self,
        input: &GeneratorInput,
        _token: &CancellationToken,
    ) -> Result<Vec<u8>, GeneratorError> {
        self.executions.fetch_add(1, Ordering::SeqCst);
        let artifact = input.inputs.first().ok_or_else(|| {
            GeneratorError::GeneratorFailed("counting consumer requires an input".to_string())
        })?;
        Ok(artifact.bytes.clone())
    }
}

fn counting_manifest(
    id: &str,
    entry: &str,
    input_kind: Option<&str>,
    parameters_schema: Value,
) -> Vec<u8> {
    let mut manifest = json!({
        "format_version": 1,
        "id": id,
        "version": "1.0.0",
        "algorithm_version": 1,
        "required_domain_version": "0.1",
        "class": "native",
        "entry": entry,
        "dependencies": [],
        "parameters_schema": parameters_schema,
        "seed_sensitive": true,
        "budget": { "timeout_ms": 10000, "max_output_bytes": 1048576 },
        "permissions": { "network": false, "write_assets": false },
        "output_kind": "rig-template-bundle",
    });
    if let Some(kind) = input_kind {
        manifest["input_kind"] = json!(kind);
    }
    manifest.to_string().into_bytes()
}

fn rig_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "size": { "type": "integer", "minimum": 1, "maximum": 100000, "default": 180 },
            "segments": { "type": "integer", "minimum": 1, "maximum": 4, "default": 2 }
        },
        "required": []
    })
}

fn empty_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {},
        "required": []
    })
}

/// Registry with a counting rig producer (`gen.test.counting-rig`)
/// and a counting bundle consumer (`gen.test.consumer`), plus
/// the shipped `gen.rig.studio` when `with_studio`.
fn setup_counting(with_studio: bool) -> (GeneratorRegistry, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    let mut registry = GeneratorRegistry::with_builtins();
    let producer_count = Arc::new(AtomicUsize::new(0));
    let consumer_count = Arc::new(AtomicUsize::new(0));
    registry.register_native(
        "test.counting_rig",
        Arc::new(CountingRig {
            executions: Arc::clone(&producer_count),
        }),
    );
    registry.register_native(
        "test.counting_consumer",
        Arc::new(CountingConsumer {
            executions: Arc::clone(&consumer_count),
        }),
    );
    install_generator(
        &store,
        &mut extensions,
        &mut registry,
        &counting_manifest(
            "gen.test.counting-rig",
            "test.counting_rig",
            None,
            rig_schema(),
        ),
        None,
        PermissionGrants::default(),
    )
    .unwrap();
    install_generator(
        &store,
        &mut extensions,
        &mut registry,
        &counting_manifest(
            "gen.test.consumer",
            "test.counting_consumer",
            Some("rig-template-bundle"),
            empty_schema(),
        ),
        None,
        PermissionGrants::default(),
    )
    .unwrap();
    if with_studio {
        install_generator_from_dir(
            &store,
            &mut extensions,
            &mut registry,
            &repo_generator_dir("rig-studio"),
            PermissionGrants::default(),
        )
        .unwrap();
    }
    (registry, producer_count, consumer_count)
}

#[test]
fn kind_mismatch_fails_preflight_without_executing_anything() {
    let (registry, producer_count, _) = setup_counting(true);
    let doc = doc_with_hero();
    let base_bytes = doc_bytes(&doc);
    let service = ExperimentService::new();
    let spec = ExperimentSpec {
        experiment_id: "typed-kind".to_string(),
        budget: ExperimentBudget::default(),
        variants: vec![VariantSpec {
            variant_id: "v".to_string(),
            steps: vec![
                step(
                    "gen.test.counting-rig",
                    "rig",
                    7,
                    json!({ "size": 180, "segments": 2 }),
                    vec![],
                ),
                // The studio consumes rig-template-bundle; the
                // edge claims bone-clip. Nothing may execute.
                step(
                    "gen.rig.studio",
                    "studio",
                    7,
                    json!({}),
                    vec![input_ref("rig", "bone-clip")],
                ),
            ],
        }],
    };
    let err = service
        .run_experiment(&registry, &doc, &spec, &fresh_token())
        .unwrap_err();
    assert_eq!(err.code().as_str(), "incompatible_input", "got {err:?}");
    match &err {
        ExperimentError::IncompatibleInput {
            step,
            expected_kind,
            actual_kind,
            ..
        } => {
            assert_eq!(step, "studio");
            assert_eq!(expected_kind, "rig-template-bundle");
            assert_eq!(actual_kind, "bone-clip");
        }
        other => panic!("expected IncompatibleInput, got {other:?}"),
    }
    assert_eq!(
        producer_count.load(Ordering::SeqCst),
        0,
        "pre-flight must reject before the producer executes"
    );
    assert!(service.list().is_empty(), "nothing stored");
    assert_eq!(doc_bytes(&doc), base_bytes, "base intact");
}

#[test]
fn wrong_pin_fails_before_consumer_executes() {
    let (registry, producer_count, consumer_count) = setup_counting(false);
    let doc = doc_with_hero();
    let base_bytes = doc_bytes(&doc);
    let service = ExperimentService::new();

    let spec_with_pin = |experiment_id: &str, pin: String| ExperimentSpec {
        experiment_id: experiment_id.to_string(),
        budget: ExperimentBudget::default(),
        variants: vec![VariantSpec {
            variant_id: "v".to_string(),
            steps: vec![
                step(
                    "gen.test.counting-rig",
                    "rig",
                    7,
                    json!({ "size": 180, "segments": 2 }),
                    vec![],
                ),
                step(
                    "gen.test.consumer",
                    "consume",
                    7,
                    json!({}),
                    vec![StepInputRef {
                        step_id: "rig".to_string(),
                        kind: "rig-template-bundle".to_string(),
                        sha256_hex: Some(pin),
                    }],
                ),
            ],
        }],
    };

    let err = service
        .run_experiment(
            &registry,
            &doc,
            &spec_with_pin("typed-pin-bad", "0".repeat(64)),
            &fresh_token(),
        )
        .unwrap_err();
    assert_eq!(err.code().as_str(), "incompatible_input", "got {err:?}");
    assert_eq!(
        producer_count.load(Ordering::SeqCst),
        1,
        "producer ran to produce the mismatching candidate"
    );
    assert_eq!(
        consumer_count.load(Ordering::SeqCst),
        0,
        "consumer must not execute on a pin mismatch"
    );
    assert!(service.list().is_empty(), "nothing stored");
    assert_eq!(doc_bytes(&doc), base_bytes, "base intact");

    // The correct pin composes: producer and consumer each
    // run once, and the consumer's passthrough candidate
    // hashes equal to the producer's.
    let rig = execute_candidate(
        &registry,
        "gen.test.counting-rig",
        Some(7),
        &json!({ "size": 180, "segments": 2 }),
    )
    .unwrap();
    producer_count.store(0, Ordering::SeqCst);
    let ok = service
        .run_experiment(
            &registry,
            &doc,
            &spec_with_pin("typed-pin-ok", rig.sha256_hex.clone()),
            &fresh_token(),
        )
        .expect("correct pin composes");
    assert_eq!(producer_count.load(Ordering::SeqCst), 1);
    assert_eq!(consumer_count.load(Ordering::SeqCst), 1);
    assert_eq!(
        ok.variants[0].steps[1].candidate_sha256_hex, rig.sha256_hex,
        "consumer candidate is the consumed artifact"
    );
    assert_eq!(doc_bytes(&doc), base_bytes, "base intact");
}

#[test]
fn missing_input_and_bad_references_fail_typed() {
    let registry = setup_rig_chain();
    let doc = doc_with_hero();
    let base_bytes = doc_bytes(&doc);
    let service = ExperimentService::new();
    let run = |spec: &ExperimentSpec| service.run_experiment(&registry, &doc, spec, &fresh_token());

    // Consumer declares input_kind but the step declares no input.
    let missing = ExperimentSpec {
        experiment_id: "typed-missing".to_string(),
        budget: ExperimentBudget::default(),
        variants: vec![VariantSpec {
            variant_id: "v".to_string(),
            steps: vec![step("gen.rig.studio", "studio", 7, json!({}), vec![])],
        }],
    };
    let err = run(&missing).unwrap_err();
    assert_eq!(err.code().as_str(), "incompatible_input", "got {err:?}");

    // Forward reference: step 1 consumes step 2.
    let forward = ExperimentSpec {
        experiment_id: "typed-forward".to_string(),
        budget: ExperimentBudget::default(),
        variants: vec![VariantSpec {
            variant_id: "v".to_string(),
            steps: vec![
                step(
                    "gen.rig.studio",
                    "studio",
                    7,
                    json!({}),
                    vec![input_ref("motion", "rig-studio-state")],
                ),
                step(
                    "gen.motion.clip",
                    "motion",
                    7,
                    json!({}),
                    vec![input_ref("studio", "rig-studio-state")],
                ),
            ],
        }],
    };
    let err = run(&forward).unwrap_err();
    assert_eq!(err.code().as_str(), "invalid_spec", "got {err:?}");

    // Unknown step reference.
    let unknown = ExperimentSpec {
        experiment_id: "typed-unknown".to_string(),
        budget: ExperimentBudget::default(),
        variants: vec![VariantSpec {
            variant_id: "v".to_string(),
            steps: vec![
                step("gen.rig.biped", "rig", 7, json!({}), vec![]),
                step(
                    "gen.rig.studio",
                    "studio",
                    7,
                    json!({}),
                    vec![input_ref("nope", "rig-template-bundle")],
                ),
            ],
        }],
    };
    let err = run(&unknown).unwrap_err();
    assert_eq!(err.code().as_str(), "invalid_spec", "got {err:?}");

    // Self reference.
    let self_ref = ExperimentSpec {
        experiment_id: "typed-self".to_string(),
        budget: ExperimentBudget::default(),
        variants: vec![VariantSpec {
            variant_id: "v".to_string(),
            steps: vec![step(
                "gen.rig.studio",
                "studio",
                7,
                json!({}),
                vec![input_ref("studio", "rig-template-bundle")],
            )],
        }],
    };
    let err = run(&self_ref).unwrap_err();
    assert_eq!(err.code().as_str(), "invalid_spec", "got {err:?}");

    assert!(service.list().is_empty(), "every failure stored nothing");
    assert_eq!(doc_bytes(&doc), base_bytes, "base intact throughout");
}

#[test]
fn sandbox_step_with_typed_input_fails_typed() {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    install_kit(
        &store,
        &mut extensions,
        &std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join("kits/platformer/kit.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let mut registry = GeneratorRegistry::with_builtins();
    let producer_count = Arc::new(AtomicUsize::new(0));
    registry.register_native(
        "test.counting_rig",
        Arc::new(CountingRig {
            executions: Arc::clone(&producer_count),
        }),
    );
    install_generator(
        &store,
        &mut extensions,
        &mut registry,
        &counting_manifest(
            "gen.test.counting-rig",
            "test.counting_rig",
            None,
            rig_schema(),
        ),
        None,
        PermissionGrants::default(),
    )
    .unwrap();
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
        experiment_id: "typed-sandbox".to_string(),
        budget: ExperimentBudget::default(),
        variants: vec![VariantSpec {
            variant_id: "v".to_string(),
            steps: vec![
                step(
                    "gen.test.counting-rig",
                    "rig",
                    7,
                    json!({ "size": 180, "segments": 2 }),
                    vec![],
                ),
                step(
                    "gen.platformer.fragment-sandbox",
                    "sandbox",
                    7,
                    json!({}),
                    vec![input_ref("rig", "rig-template-bundle")],
                ),
            ],
        }],
    };
    let err = service
        .run_experiment(&registry, &doc, &spec, &fresh_token())
        .unwrap_err();
    assert_eq!(
        err.code().as_str(),
        "sandbox_composition_unsupported",
        "got {err:?}"
    );
    assert_eq!(producer_count.load(Ordering::SeqCst), 1);
    assert!(service.list().is_empty(), "nothing stored");
    assert_eq!(doc_bytes(&doc), base_bytes, "base intact");
}
