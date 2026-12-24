//! TASK-241 integration tests for the procedural creature
//! blueprint over the C09 generator registry (the SDK surface).
//!
//! Mirrors `character_blueprint.rs` (TASK-219) for the quadruped
//! creature: the shipped manifest installs and discovers
//! (`gen.character.creature`, seed-sensitive), execution returns
//! a candidate deserializing to a valid C12 `RigStudioState`
//! (coat layers + real skinned mesh + baked idle/walk),
//! determinism (hash twice), seed variation, and schema-layer
//! parameter rejection.
//!
//! The composed physics colliders ride the model-API outcome
//! (`generate_character_blueprint`), not the generator candidate
//! bytes (the candidate contract stays one `RigStudioState`, as
//! for the biped); that surface is covered in the model tests.
//!
//! NOT_RUN (declared): GUI/DSL/WebMCP surfaces — the C12 Rig
//! Studio opens the generated state through the same bridge the
//! biped uses; no frontend run in this headless slice.
//!
//! Run: `bld rust cargo test -p editor-application --test character_creature_blueprint`

use std::path::{Path, PathBuf};

use editor_application::InMemoryProjectStore;
use editor_application::extension::ExtensionRegistry;
use editor_application::extension::generator::{
    GeneratorClass, GeneratorError, GeneratorRegistry, PermissionGrants, describe_generator,
    execute_candidate, install_generator_from_dir, list_generators, parse_generator_manifest,
};
use editor_model::RigStudioState;
use editor_model::character_blueprint::{CREATURE_GENERATOR_ID, CREATURE_NATIVE_ENTRY};
use editor_model::rig::BoneRoleKind;
use editor_model::rig_templates::RigTemplateKind;
use serde_json::{Value, json};

fn repo_generator_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("kits/generators")
        .join("character-creature")
}

fn setup() -> (InMemoryProjectStore, ExtensionRegistry, GeneratorRegistry) {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    let mut registry = GeneratorRegistry::with_builtins();
    let summary = install_generator_from_dir(
        &store,
        &mut extensions,
        &mut registry,
        &repo_generator_dir(),
        PermissionGrants::default(),
    )
    .expect("install character-creature kit");
    assert_eq!(summary.id, CREATURE_GENERATOR_ID);
    assert_eq!(summary.class, GeneratorClass::Native);
    assert_eq!(summary.entry, CREATURE_NATIVE_ENTRY);
    (store, extensions, registry)
}

#[test]
fn shipped_manifest_is_valid_and_matches_model() {
    let bytes = std::fs::read(repo_generator_dir().join("generator.json")).unwrap();
    let manifest = parse_generator_manifest(&bytes).unwrap();
    manifest.validate().unwrap();
    assert_eq!(manifest.id, CREATURE_GENERATOR_ID);
    assert_eq!(manifest.entry, CREATURE_NATIVE_ENTRY);
    assert_eq!(manifest.class, GeneratorClass::Native);
    assert!(
        manifest.seed_sensitive,
        "creature appearance is seed-driven"
    );
    let defaults = RigTemplateKind::Quadruped.default_params();
    let props = &manifest.parameters_schema["properties"];
    assert_eq!(props["size"]["default"], json!(defaults.size as u64));
    assert_eq!(
        props["segments"]["default"],
        json!(defaults.segments as u64)
    );
}

#[test]
fn installs_discovers_and_executes_to_valid_creature_state() {
    let (store, mut extensions, mut registry) = setup();
    let listed = list_generators(&store, &mut registry, &mut extensions).unwrap();
    assert!(
        listed.iter().any(|g| g.id == CREATURE_GENERATOR_ID),
        "listed {CREATURE_GENERATOR_ID}"
    );
    let described = describe_generator(
        &store,
        &mut registry,
        &mut extensions,
        CREATURE_GENERATOR_ID,
    )
    .unwrap();
    assert!(described.seed_sensitive);

    let candidate =
        execute_candidate(&registry, CREATURE_GENERATOR_ID, Some(42), &json!({})).unwrap();
    let state: RigStudioState = serde_json::from_slice(&candidate.bytes).unwrap();
    state.validate().unwrap();
    for role in [
        BoneRoleKind::UpperLeg,
        BoneRoleKind::LowerLeg,
        BoneRoleKind::Paw,
        BoneRoleKind::Tail,
    ] {
        assert!(!state.skeleton.bones_by_role(role).is_empty(), "{role:?}");
    }
    let mesh = state.skinned_mesh.as_ref().expect("coat mesh");
    assert!(mesh.mesh.vertices.len() > state.skeleton.bones.len());
    assert_eq!(state.active_clip.as_deref(), Some("walk"));
    assert!(state.clips.iter().any(|c| c.name == "idle"));
    assert_eq!(state.slot_rig.skins.len(), 2);
}

#[test]
fn determinism_and_seed_variation() {
    let (_store, _extensions, registry) = setup();
    let a = execute_candidate(&registry, CREATURE_GENERATOR_ID, Some(42), &json!({})).unwrap();
    let b = execute_candidate(&registry, CREATURE_GENERATOR_ID, Some(42), &json!({})).unwrap();
    assert_eq!(a.sha256_hex, b.sha256_hex, "hash twice");
    assert_eq!(a.bytes, b.bytes, "bytes twice");
    let differs = [43u64, 44, 45].iter().any(|seed| {
        let c =
            execute_candidate(&registry, CREATURE_GENERATOR_ID, Some(*seed), &json!({})).unwrap();
        c.sha256_hex != a.sha256_hex
    });
    assert!(differs, "expected a seed variant among 43..=45");
}

#[test]
fn schema_rejects_out_of_range_size_before_execution() {
    let (_store, _extensions, registry) = setup();
    let params: Value = json!({ "size": 0 });
    let err = execute_candidate(&registry, CREATURE_GENERATOR_ID, Some(1), &params).unwrap_err();
    assert!(
        matches!(err, GeneratorError::InvalidParameter { ref field, .. } if field == "size"),
        "got {err:?}"
    );
}
