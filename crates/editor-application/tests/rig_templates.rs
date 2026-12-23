//! TASK-216 integration tests for anatomical rig templates (C10)
//! over the C09 generator registry.
//!
//! Always-run: all nine shipped manifests install and discover
//! (serialized proportional schemas), every template executes
//! natively and its candidate deserializes to a valid bundle
//! (skeleton + slot rig + limits, expected bone counts),
//! determinism (hash twice; seed sensitivity only where declared),
//! C02 publication of the biped bundle, two-layer parameter
//! rejection (schema `InvalidParameter` before execution; model
//! cross-field rule as `GeneratorFailed`), custom parameter flow,
//! and the fixed C09 uninstall policy.
//!
//! NOT_RUN (declared in the model/application module docs):
//! sandbox JS twins (bundles exceed the ~1900-byte Code Mode
//! transport cap), GUI/DSL/WebMCP surfaces (C12 Rig Studio).

use std::path::{Path, PathBuf};

use editor_application::InMemoryProjectStore;
use editor_application::extension::ExtensionRegistry;
use editor_application::extension::generator::{
    GenerateAndPublishRequest, GeneratorClass, GeneratorError, GeneratorRegistry, PermissionGrants,
    describe_generator, execute_and_publish, execute_candidate, install_generator_from_dir,
    list_generators, parse_generator_manifest, uninstall_generator,
};
use editor_model::recipes::{DerivativeId, RecipeRegistry};
use editor_model::rig_templates::{RigTemplateBundle, RigTemplateKind};
use editor_model::time::Timestamp;
use serde_json::{Value, json};

fn repo_generator_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("kits/generators")
        .join(name)
}

/// Expected bone counts at schema defaults, per template spec:
/// biped segments+15, quadruped segments+18, serpentine
/// segments+2, avian 12+2*limb_segments, aquatic segments+5,
/// reptile segments+16, arthropod 7+2*pairs*segs, mechanical
/// segments+5, vegetation segments+6*pairs.
fn expected_default_bones(kind: RigTemplateKind) -> usize {
    match kind {
        RigTemplateKind::Biped => 17,
        RigTemplateKind::Quadruped => 21,
        RigTemplateKind::Serpentine => 14,
        RigTemplateKind::Avian => 18,
        RigTemplateKind::Aquatic => 15,
        RigTemplateKind::Reptile => 24,
        RigTemplateKind::Arthropod => 25,
        RigTemplateKind::Mechanical => 8,
        RigTemplateKind::Vegetation => 22,
    }
}

fn setup_all_nine() -> (InMemoryProjectStore, ExtensionRegistry, GeneratorRegistry) {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    let mut registry = GeneratorRegistry::with_builtins();
    for kind in RigTemplateKind::all() {
        let dir = repo_generator_dir(&format!("rig-{}", kind.slug()));
        let summary = install_generator_from_dir(
            &store,
            &mut extensions,
            &mut registry,
            &dir,
            PermissionGrants::default(),
        )
        .unwrap_or_else(|e| panic!("install {}: {e:?}", kind.generator_id()));
        assert_eq!(summary.id, kind.generator_id());
        assert_eq!(summary.class, GeneratorClass::Native);
        assert_eq!(summary.entry, kind.native_entry());
    }
    (store, extensions, registry)
}

fn publish_request(
    generator_id: &str,
    derivative_id: &str,
    seed: Option<u64>,
    parameters: Value,
) -> GenerateAndPublishRequest {
    GenerateAndPublishRequest {
        generator_id: generator_id.to_string(),
        derivative_id: derivative_id.to_string(),
        seed,
        parameters,
        expected_revision: None,
        published_at: Timestamp(100),
    }
}

#[test]
fn shipped_rig_manifests_are_valid_and_match_model() {
    for kind in RigTemplateKind::all() {
        let dir = repo_generator_dir(&format!("rig-{}", kind.slug()));
        let bytes = std::fs::read(dir.join("generator.json")).unwrap();
        let manifest = parse_generator_manifest(&bytes).unwrap();
        manifest.validate().unwrap();
        assert_eq!(manifest.id, kind.generator_id());
        assert_eq!(manifest.entry, kind.native_entry());
        assert_eq!(manifest.class, GeneratorClass::Native);
        assert_eq!(manifest.required_domain_version, "0.1");
        // Schema defaults agree with the model defaults.
        let defaults = kind.default_params();
        let props = &manifest.parameters_schema["properties"];
        assert_eq!(
            props["size"]["default"],
            json!(defaults.size as u64),
            "{} size default",
            kind.slug()
        );
        let seed_expected = kind == RigTemplateKind::Vegetation;
        assert_eq!(
            manifest.seed_sensitive,
            seed_expected,
            "{} seed flag",
            kind.slug()
        );
    }
}

#[test]
fn all_nine_install_and_discover() {
    let (store, mut extensions, mut registry) = setup_all_nine();
    let listed = list_generators(&store, &mut registry, &mut extensions).unwrap();
    assert_eq!(listed.len(), 9);
    for kind in RigTemplateKind::all() {
        assert!(
            listed.iter().any(|g| g.id == kind.generator_id()),
            "listed {}",
            kind.generator_id()
        );
    }
    // Discovery payload carries the proportional schema verbatim.
    let described =
        describe_generator(&store, &mut registry, &mut extensions, "gen.rig.biped").unwrap();
    assert_eq!(
        described.parameters_schema["properties"]["size"]["default"],
        json!(180)
    );
    assert_eq!(
        described.parameters_schema["properties"]["segments"]["maximum"],
        json!(4)
    );
    assert!(!described.seed_sensitive);
    let wire = serde_json::to_value(&described).unwrap();
    assert_eq!(wire["id"], "gen.rig.biped");
    assert!(wire["parameters_schema"]["properties"].is_object());

    let veg =
        describe_generator(&store, &mut registry, &mut extensions, "gen.rig.vegetation").unwrap();
    assert!(veg.seed_sensitive);

    let err =
        describe_generator(&store, &mut registry, &mut extensions, "gen.rig.absent").unwrap_err();
    assert!(matches!(err, GeneratorError::NotFound(_)), "got {err:?}");
}

#[test]
fn every_template_executes_to_a_valid_bundle() {
    let (_store, _extensions, registry) = setup_all_nine();
    for kind in RigTemplateKind::all() {
        let candidate = execute_candidate(&registry, &kind.generator_id(), Some(42), &json!({}))
            .unwrap_or_else(|e| panic!("execute {}: {e:?}", kind.slug()));
        let bundle: RigTemplateBundle = serde_json::from_slice(&candidate.bytes).unwrap();
        assert_eq!(bundle.template, kind, "{} kind", kind.slug());
        bundle
            .validate_internal()
            .unwrap_or_else(|e| panic!("bundle {} valid: {e:?}", kind.slug()));
        assert_eq!(
            bundle.skeleton.bones.len(),
            expected_default_bones(kind),
            "{} default bone count",
            kind.slug()
        );
        assert!(
            bundle
                .skeleton
                .bones
                .iter()
                .all(|b| b.role != editor_model::BoneRoleKind::Generic),
            "{} roles stamped",
            kind.slug()
        );
        assert!(!bundle.joint_limits.is_empty(), "{} limits", kind.slug());
        assert!(!bundle.slot_rig.slots.is_empty(), "{} slots", kind.slug());
    }
}

#[test]
fn determinism_and_declared_seed_sensitivity() {
    let (_store, _extensions, registry) = setup_all_nine();
    for kind in RigTemplateKind::all() {
        let a = execute_candidate(&registry, &kind.generator_id(), Some(42), &json!({})).unwrap();
        let b = execute_candidate(&registry, &kind.generator_id(), Some(42), &json!({})).unwrap();
        assert_eq!(a.sha256_hex, b.sha256_hex, "{} hash twice", kind.slug());
        assert_eq!(a.bytes, b.bytes, "{} bytes twice", kind.slug());
        let other_seed =
            execute_candidate(&registry, &kind.generator_id(), Some(43), &json!({})).unwrap();
        if kind == RigTemplateKind::Vegetation {
            assert_ne!(
                a.sha256_hex, other_seed.sha256_hex,
                "vegetation is seed-sensitive"
            );
        } else {
            assert_eq!(
                a.sha256_hex,
                other_seed.sha256_hex,
                "{} declares seed-insensitive",
                kind.slug()
            );
        }
    }
}

#[test]
fn biped_publishes_via_c02() {
    let (_store, _extensions, registry) = setup_all_nine();
    let mut recipes = RecipeRegistry::new();
    let outcome = execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request("gen.rig.biped", "rig-biped-1", Some(42), json!({})),
    )
    .unwrap();
    let candidate = execute_candidate(&registry, "gen.rig.biped", Some(42), &json!({})).unwrap();
    assert_eq!(outcome.sha256_hex, candidate.sha256_hex);

    let derivative = DerivativeId::new("rig-biped-1");
    let effective = recipes.effective(&derivative).expect("published candidate");
    assert_eq!(effective.content, candidate.bytes.as_slice());
    match recipes.provenance(&derivative) {
        Some(editor_model::recipes::Provenance::Generated { fingerprint, .. }) => {
            assert_eq!(fingerprint, outcome.publish.fingerprint);
        }
        other => panic!("expected Generated provenance, got {other:?}"),
    }
    // The published bytes are the bundle: params are recorded.
    let bundle: RigTemplateBundle = serde_json::from_slice(effective.content).unwrap();
    assert_eq!(bundle.params.size, 180.0);
    assert_eq!(bundle.params.segments, 2);
}

#[test]
fn schema_rejects_before_execution_and_model_rejects_cross_field() {
    let (_store, _extensions, registry) = setup_all_nine();
    // Schema layer: size 0 is below the manifest minimum — typed
    // InvalidParameter, generator never runs.
    let err =
        execute_candidate(&registry, "gen.rig.biped", Some(42), &json!({ "size": 0 })).unwrap_err();
    assert!(
        matches!(err, GeneratorError::InvalidParameter { ref field, .. } if field == "size"),
        "got {err:?}"
    );
    // Missing seed is typed too (C09 contract).
    let err = execute_candidate(&registry, "gen.rig.biped", None, &json!({})).unwrap_err();
    assert!(
        matches!(err, GeneratorError::MissingSeed { .. }),
        "got {err:?}"
    );
    // Undeclared parameter (additionalProperties: false).
    let err = execute_candidate(
        &registry,
        "gen.rig.biped",
        Some(42),
        &json!({ "limb_pairs": 3 }),
    )
    .unwrap_err();
    assert!(
        matches!(err, GeneratorError::InvalidParameter { ref field, .. } if field == "limb_pairs"),
        "got {err:?}"
    );
    // Model layer: each value is inside its schema range, but the
    // combination (3 branch pairs on 2 trunk segments) is
    // unbuildable — the generator runs and fails typed.
    let err = execute_candidate(
        &registry,
        "gen.rig.vegetation",
        Some(42),
        &json!({ "segments": 2, "limb_pairs": 3 }),
    )
    .unwrap_err();
    assert!(
        matches!(err, GeneratorError::GeneratorFailed(ref m) if m.contains("vegetation")),
        "got {err:?}"
    );
}

#[test]
fn custom_parameters_flow_to_bundle() {
    let (_store, _extensions, registry) = setup_all_nine();
    let candidate = execute_candidate(
        &registry,
        "gen.rig.biped",
        Some(42),
        &json!({ "size": 90, "segments": 4 }),
    )
    .unwrap();
    let bundle: RigTemplateBundle = serde_json::from_slice(&candidate.bytes).unwrap();
    assert_eq!(bundle.params.size, 90.0);
    assert_eq!(bundle.params.segments, 4);
    assert_eq!(bundle.skeleton.bones.len(), 19);
    bundle.validate_internal().unwrap();

    let candidate = execute_candidate(
        &registry,
        "gen.rig.serpentine",
        Some(42),
        &json!({ "segments": 2 }),
    )
    .unwrap();
    let bundle: RigTemplateBundle = serde_json::from_slice(&candidate.bytes).unwrap();
    assert_eq!(bundle.skeleton.bones.len(), 4);
}

#[test]
fn uninstall_follows_c09_policy() {
    let (store, mut extensions, mut registry) = setup_all_nine();
    let mut recipes = RecipeRegistry::new();
    execute_and_publish(
        &registry,
        &mut recipes,
        &publish_request("gen.rig.quadruped", "rig-quad-1", Some(42), json!({})),
    )
    .unwrap();
    let removed = uninstall_generator(
        &store,
        &mut extensions,
        &mut registry,
        &recipes,
        "gen.rig.quadruped",
    )
    .unwrap();
    assert_eq!(removed.id, "gen.rig.quadruped");
    assert_eq!(
        removed.affected_derivative_ids,
        vec![DerivativeId::new("rig-quad-1")]
    );
    // Published candidate stays readable and intact (C09 policy).
    let effective = recipes.effective(&DerivativeId::new("rig-quad-1")).unwrap();
    let bundle: RigTemplateBundle = serde_json::from_slice(effective.content).unwrap();
    assert_eq!(bundle.template, RigTemplateKind::Quadruped);
    // The generator itself is gone; siblings remain.
    let err = describe_generator(&store, &mut registry, &mut extensions, "gen.rig.quadruped")
        .unwrap_err();
    assert!(matches!(err, GeneratorError::NotFound(_)), "got {err:?}");
    let listed = list_generators(&store, &mut registry, &mut extensions).unwrap();
    assert_eq!(listed.len(), 8);
}
