//! TASK-808 focal tests: open the provenance of a reusable
//! piece from the result, contrasting the query with the agent
//! receipt and the materialized artifact.
//!
//! - AC1: from a generated rig instance (gallery preview ->
//!   recipe -> persisted document instance) the provenance
//!   query returns the prefab's sibling chain — gallery entry,
//!   blueprint recipe identity, generator/kit with version,
//!   template, seed, inputs and output fingerprint — and an
//!   open-source target, without mutating the document.
//! - AC2: a native generator publication's persisted receipt
//!   (TASK-239/240) and the materialized published bytes agree
//!   with the provenance query under identity+version rules;
//!   tampered receipt fields surface as named conflicts. No
//!   second registry is involved: the query reads the C02
//!   registry, the persisted receipt asset and the rig state.
//! - AC3: checked-and-absent dependencies are named by
//!   identity (kit, input asset, published artifact); a human
//!   override is attributed to its author, never to the
//!   generator; every query leaves its inputs byte-identical
//!   (no regeneration, no writes).
//!
//! Scene-instance legs (asset ref / version seen / overrides)
//! are covered by the `editor-model` provenance unit tests.
//!
//! Run: `bld rust cargo test -p editor-application --test character_provenance808`

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::extension::generator::sandbox::{parameters_sha256_hex, ArtifactReceipt};
use editor_application::extension::generator::{
    derivative_receipt_asset_id, execute_and_publish, execute_candidate,
    install_generator_from_dir, validate_derivative_receipt, GenerateAndPublishRequest,
    GeneratorInput, GeneratorRegistry, PermissionGrants,
};
use editor_application::extension::kit::install_kit;
use editor_application::extension::ExtensionRegistry;
use editor_application::gallery::GalleryPreviewRequest;
use editor_application::scene_service::SceneService;
use editor_application::InMemoryProjectStore;
use editor_application::RigService;
use editor_model::character_blueprint::CHARACTER_GENERATOR_ID;
use editor_model::ids::AssetId;
use editor_model::provenance::{
    provenance_from_derivative, provenance_from_rig_instance, EffectiveAttribution,
    KitInstallation, OpenSourceTarget, ProvenanceReceiptSummary,
};
use editor_model::recipes::{
    DerivativeBinding, DerivativeId, RecipeDefinition, RecipeId, RecipeRegistry,
};
use editor_model::rig_contract::RigOp;
use editor_model::time::Timestamp;
use editor_model::Principal;
use editor_model::SceneDocument;
use serde_json::{json, Value};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-provenance808-{tag}-{}-{n}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Generate the biped through the real gallery preview + rig
/// service path (the TASK-785 result) and persist it into a
/// document, exactly where a user/result inspection starts.
fn persisted_biped() -> (SceneDocument, String) {
    let dir = TempDir::new("rig");
    let service = SceneService::open_project(dir.path()).expect("open project");
    let root = repo_root();
    let preview = service
        .gallery_preview(
            &root,
            "gallery.character-biped",
            &GalleryPreviewRequest {
                params: Some(json!({ "size": 200, "segments": 2 })),
                seed: Some(42),
                ..GalleryPreviewRequest::default()
            },
        )
        .expect("preview biped");
    assert!(preview.ready, "blockers: {:?}", preview.blockers);
    let facts = preview.character_preview.expect("executed facts");
    let rig_service = RigService::new(Principal::Agent("provenance808".to_string()));
    let mut doc = SceneDocument {
        scene_id: "provenance808".to_string(),
        name: "Provenance 808".to_string(),
        ..SceneDocument::default()
    };
    let outcome = rig_service
        .apply_op(
            &doc,
            None,
            &RigOp::InstantiateCharacterRecipe {
                recipe: facts.recipe.clone(),
            },
        )
        .expect("rig op instantiates");
    editor_bevy::processor::apply(&mut doc, &outcome.envelope.command)
        .expect("envelope applies through the processor");
    (doc, facts.output_fingerprint)
}

/// AC1+AC2 (rig leg): the persisted result answers its full
/// provenance chain, agrees with the preview receipt
/// (fingerprint), and the query writes nothing.
#[test]
fn rig_provenance_matches_preview_receipt_and_mutates_nothing() {
    let (doc, preview_fingerprint) = persisted_biped();
    let state = doc.rig_studio().expect("rig persisted");
    let (_, inst) = state.selected_pair().expect("selected instance");
    let instance_id = inst.id.clone();
    let doc_before = serde_json::to_vec(&doc).unwrap();

    let kit = KitInstallation {
        installed_version: Some("1.0.0".to_string()),
    };
    let view = provenance_from_rig_instance(&state, &instance_id, Some(&kit))
        .expect("provenance for persisted instance");
    assert_eq!(view.subject_id, instance_id.as_str());
    assert_eq!(
        view.gallery_entry_id.as_deref(),
        Some("gallery.character-biped")
    );
    assert_eq!(view.generator_id.as_deref(), Some(CHARACTER_GENERATOR_ID));
    assert_eq!(view.kit_id.as_deref(), Some(CHARACTER_GENERATOR_ID));
    assert_eq!(view.kit_version.as_deref(), Some("1.0.0"));
    assert_eq!(view.template.as_deref(), Some("biped"));
    assert_eq!(view.seed, Some(42));
    assert_eq!(
        view.output_fingerprint.as_deref(),
        Some(preview_fingerprint.as_str()),
        "query must agree with the preview/instantiation receipt"
    );
    assert_eq!(view.effective_attribution, EffectiveAttribution::Generated);
    assert_eq!(
        view.open_source,
        OpenSourceTarget::GalleryEntry {
            identity: "gallery.character-biped".to_string()
        }
    );
    assert!(view.conflicts.is_empty(), "{:?}", view.conflicts);
    assert!(view.missing_dependencies.is_empty());
    assert_eq!(
        serde_json::to_vec(&doc).unwrap(),
        doc_before,
        "provenance query mutated the document"
    );
}

/// AC2+AC3 (rig leg): kit identity/version disagreements are
/// conflicts; a checked-absent kit is a missing dependency
/// named by identity; an unchecked query claims neither.
#[test]
fn rig_provenance_kit_conflicts_and_missing_by_identity() {
    let (doc, _) = persisted_biped();
    let state = doc.rig_studio().expect("rig persisted");
    let (_, inst) = state.selected_pair().expect("selected instance");
    let instance_id = inst.id.clone();

    let absent = KitInstallation {
        installed_version: None,
    };
    let view = provenance_from_rig_instance(&state, &instance_id, Some(&absent))
        .expect("provenance with absent kit");
    assert_eq!(view.missing_dependencies.len(), 1);
    assert_eq!(view.missing_dependencies[0].kind, "generator_kit");
    assert_eq!(
        view.missing_dependencies[0].identity,
        CHARACTER_GENERATOR_ID
    );

    let stale = KitInstallation {
        installed_version: Some("0.9.0".to_string()),
    };
    let view = provenance_from_rig_instance(&state, &instance_id, Some(&stale))
        .expect("provenance with stale kit");
    assert_eq!(view.conflicts.len(), 1);
    assert_eq!(view.conflicts[0].field, "kit_version");
    assert_eq!(view.conflicts[0].expected, "0.9.0");
    assert_eq!(view.conflicts[0].observed, "1.0.0");
    assert!(view.missing_dependencies.is_empty());

    let unchecked =
        provenance_from_rig_instance(&state, &instance_id, None).expect("provenance unchecked");
    assert!(unchecked.conflicts.is_empty());
    assert!(unchecked.missing_dependencies.is_empty());
    assert!(
        unchecked.notes.iter().any(|n| n.contains("not checked")),
        "{:?}",
        unchecked.notes
    );

    // Unknown instance: no view (callers name the identity).
    let ghost = editor_model::ids::StableId::new("character_ghost");
    assert!(provenance_from_rig_instance(&state, &ghost, None).is_none());
}

fn setup_native_platformer() -> GeneratorRegistry {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    install_kit(
        &store,
        &mut extensions,
        &std::fs::read(repo_root().join("kits/platformer/kit.json")).unwrap(),
    )
    .unwrap();
    let mut registry = GeneratorRegistry::with_builtins();
    let summary = install_generator_from_dir(
        &store,
        &mut extensions,
        &mut registry,
        &repo_root().join("kits/generators/platformer-native"),
        PermissionGrants::default(),
    )
    .unwrap();
    assert_eq!(summary.id, "gen.platformer.fragment");
    registry
}

fn receipt_summary_for(
    recipes: &RecipeRegistry,
    registry: &GeneratorRegistry,
    derivative: &DerivativeId,
    outcome_sha256: &str,
    outcome_algorithm: u32,
) -> ProvenanceReceiptSummary {
    // Mirror the TASK-240 persisted-receipt construction so the
    // summary below is the same receipt the validator checks.
    let candidate = execute_candidate(registry, "gen.platformer.fragment", Some(42), &json!({}))
        .expect("native candidate");
    let synthetic = recipes
        .source(&AssetId::new("generators/gen.platformer.fragment/input"))
        .expect("synthetic input asset")
        .to_vec();
    let parsed: Value = serde_json::from_slice(&synthetic).unwrap();
    let input = GeneratorInput {
        generator_id: "gen.platformer.fragment".to_string(),
        version: candidate.version.clone(),
        seed: 42,
        parameters: parsed["parameters"].clone(),
        inputs: Vec::new(),
    };
    let receipt = ArtifactReceipt {
        kind: "generator-candidate".to_string(),
        sha256_hex: outcome_sha256.to_string(),
        size_bytes: candidate.bytes.len() as u64,
        generator_id: "gen.platformer.fragment".to_string(),
        version: candidate.version.clone(),
        algorithm_version: outcome_algorithm,
        seed: 42,
        parameters_sha256_hex: parameters_sha256_hex(&input),
    };
    let _ = derivative;
    ProvenanceReceiptSummary {
        generator_id: receipt.generator_id,
        version: receipt.version,
        algorithm_version: receipt.algorithm_version,
        seed: receipt.seed,
        sha256_hex: receipt.sha256_hex,
        size_bytes: receipt.size_bytes,
    }
}

/// AC1+AC2+AC3 (derivative leg): publish through the real C09
/// -> C02 path, persist the TASK-239 receipt, and contrast
/// query vs receipt vs materialized bytes. Tampered fields
/// conflict by name; a human override re-attributes the
/// effective content to its author; queries never write.
#[test]
fn derivative_provenance_contrasts_receipt_and_materialized() {
    let registry = setup_native_platformer();
    let mut recipes = RecipeRegistry::new();
    let outcome = execute_and_publish(
        &registry,
        &mut recipes,
        &GenerateAndPublishRequest {
            generator_id: "gen.platformer.fragment".to_string(),
            derivative_id: "level-provenance-808".to_string(),
            seed: Some(42),
            parameters: json!({}),
            expected_revision: None,
            published_at: Timestamp(100),
        },
    )
    .expect("publish native candidate");
    let derivative = DerivativeId::new("level-provenance-808");

    // Persist the sandbox-style receipt over this candidate
    // (native publishes record none; this is the receipt the
    // derivative would carry from a sandbox run, TASK-240).
    let summary = receipt_summary_for(
        &recipes,
        &registry,
        &derivative,
        &outcome.sha256_hex,
        outcome.publish.algorithm_version,
    );
    let full_receipt = ArtifactReceipt {
        kind: "generator-candidate".to_string(),
        sha256_hex: summary.sha256_hex.clone(),
        size_bytes: summary.size_bytes,
        generator_id: summary.generator_id.clone(),
        version: summary.version.clone(),
        algorithm_version: summary.algorithm_version,
        seed: summary.seed,
        parameters_sha256_hex: {
            let synthetic = recipes
                .source(&AssetId::new("generators/gen.platformer.fragment/input"))
                .unwrap()
                .to_vec();
            let parsed: Value = serde_json::from_slice(&synthetic).unwrap();
            parameters_sha256_hex(&GeneratorInput {
                generator_id: summary.generator_id.clone(),
                version: summary.version.clone(),
                seed: summary.seed,
                parameters: parsed["parameters"].clone(),
                inputs: Vec::new(),
            })
        },
    };
    recipes.set_source(
        derivative_receipt_asset_id("gen.platformer.fragment", derivative.as_str()),
        serde_json::to_vec(&full_receipt).unwrap(),
    );
    assert_eq!(
        validate_derivative_receipt(&recipes, &derivative).unwrap(),
        full_receipt,
        "existing TASK-240 validator must agree the receipt is sound"
    );

    let kit = KitInstallation {
        installed_version: Some(summary.version.clone()),
    };
    let before = serde_json::to_vec(&recipes).unwrap();
    let view = provenance_from_derivative(&recipes, &derivative, Some(&summary), Some(&kit))
        .expect("derivative provenance");
    assert_eq!(
        view.generator_id.as_deref(),
        Some("gen.platformer.fragment")
    );
    assert_eq!(view.effective_attribution, EffectiveAttribution::Generated);
    assert_eq!(
        view.materialized_sha256.as_deref(),
        Some(outcome.sha256_hex.as_str())
    );
    assert!(view.conflicts.is_empty(), "{:?}", view.conflicts);
    assert!(view.missing_dependencies.is_empty());
    assert_eq!(serde_json::to_vec(&recipes).unwrap(), before);

    // Tampered receipt fields conflict by identity/version.
    let mut tampered = summary.clone();
    tampered.generator_id = "gen.platformer.other".to_string();
    tampered.sha256_hex = "0".repeat(64);
    tampered.algorithm_version += 1;
    let bad = provenance_from_derivative(&recipes, &derivative, Some(&tampered), Some(&kit))
        .expect("derivative provenance");
    let fields: Vec<&str> = bad.conflicts.iter().map(|c| c.field.as_str()).collect();
    assert!(fields.contains(&"generator_id"), "{fields:?}");
    assert!(fields.contains(&"artifact_sha256"), "{fields:?}");
    assert!(fields.contains(&"algorithm_version"), "{fields:?}");

    // Installed-version disagreement conflicts on version only.
    let stale_kit = KitInstallation {
        installed_version: Some("0.0.0".to_string()),
    };
    let stale = provenance_from_derivative(&recipes, &derivative, Some(&summary), Some(&stale_kit))
        .expect("derivative provenance");
    assert!(
        stale
            .conflicts
            .iter()
            .any(|c| c.field == "generator_version"),
        "{:?}",
        stale.conflicts
    );

    // Manual edit wins attribution; generator keeps the base.
    recipes
        .apply_human_override(
            &derivative,
            b"hand-tuned level".to_vec(),
            Principal::User,
            Timestamp(200),
            "manual polish",
        )
        .unwrap();
    let human = provenance_from_derivative(&recipes, &derivative, None, Some(&kit))
        .expect("derivative provenance");
    assert_eq!(
        human.effective_attribution,
        EffectiveAttribution::HumanEdited
    );
    assert_eq!(human.human_author.as_deref(), Some("user"));
    assert_eq!(
        human.materialized_sha256.as_deref(),
        Some(outcome.sha256_hex.as_str()),
        "published base remains the materialized generator artifact"
    );
}

/// AC3 (derivative leg): a binding whose input asset was never
/// registered (and which never published) names both absences
/// by identity instead of inventing provenance.
#[test]
fn derivative_provenance_names_missing_input_and_artifact() {
    let mut recipes = RecipeRegistry::new();
    recipes
        .register_recipe(RecipeDefinition::new(
            RecipeId::new("gen.ghost"),
            "ghost.kind",
            1,
        ))
        .unwrap();
    let derivative = DerivativeId::new("deriv-ghost");
    recipes
        .register_derivative(DerivativeBinding {
            id: derivative.clone(),
            recipe_id: RecipeId::new("gen.ghost"),
            input_asset_ids: vec![AssetId::new("input/ghost")],
            params: Value::Null,
        })
        .unwrap();
    let view = provenance_from_derivative(&recipes, &derivative, None, None)
        .expect("derivative provenance");
    assert_eq!(view.effective_attribution, EffectiveAttribution::Unknown);
    let missing: Vec<(&str, &str)> = view
        .missing_dependencies
        .iter()
        .map(|m| (m.kind.as_str(), m.identity.as_str()))
        .collect();
    assert!(
        missing.contains(&("input_asset", "input/ghost")),
        "{missing:?}"
    );
    assert!(
        missing.contains(&("published_artifact", "deriv-ghost")),
        "{missing:?}"
    );
    assert!(view.conflicts.is_empty());
}
