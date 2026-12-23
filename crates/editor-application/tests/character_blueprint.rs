//! TASK-219 integration tests for the procedural character
//! blueprint (C13) over the C09 generator registry.
//!
//! Always-run: the shipped manifest installs and discovers
//! (`gen.character.biped`, seed-sensitive), execution returns a
//! candidate that deserializes to a valid C12 `RigStudioState`
//! (appearance layers + real skinned mesh + baked idle/walk),
//! determinism (hash twice), seed variation across a seed set,
//! and schema-layer parameter rejection.
//!
//! NOT_RUN (declared in the model/application module docs):
//! sandbox JS twins (the state exceeds the ~1900-byte Code Mode
//! transport cap), GUI/DSL/WebMCP surfaces (the C12 Rig Studio
//! opens the generated state; no new panel in this slice).
//!
//! Run: `bld rust cargo test -p editor-application --test character_blueprint`

use std::path::{Path, PathBuf};

use editor_application::InMemoryProjectStore;
use editor_application::extension::ExtensionRegistry;
use editor_application::extension::generator::{
    GeneratorClass, GeneratorError, GeneratorRegistry, PermissionGrants, describe_generator,
    execute_candidate, install_generator_from_dir, list_generators, parse_generator_manifest,
};
use editor_model::RigStudioState;
use editor_model::character_blueprint::{CHARACTER_GENERATOR_ID, CHARACTER_NATIVE_ENTRY};
use editor_model::rig_templates::RigTemplateKind;
use serde_json::{Value, json};

fn repo_generator_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("kits/generators")
        .join("character-biped")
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
    .expect("install character-biped kit");
    assert_eq!(summary.id, CHARACTER_GENERATOR_ID);
    assert_eq!(summary.class, GeneratorClass::Native);
    assert_eq!(summary.entry, CHARACTER_NATIVE_ENTRY);
    (store, extensions, registry)
}

#[test]
fn shipped_manifest_is_valid_and_matches_model() {
    let bytes = std::fs::read(repo_generator_dir().join("generator.json")).unwrap();
    let manifest = parse_generator_manifest(&bytes).unwrap();
    manifest.validate().unwrap();
    assert_eq!(manifest.id, CHARACTER_GENERATOR_ID);
    assert_eq!(manifest.entry, CHARACTER_NATIVE_ENTRY);
    assert_eq!(manifest.class, GeneratorClass::Native);
    assert!(
        manifest.seed_sensitive,
        "blueprint appearance is seed-driven"
    );
    let defaults = RigTemplateKind::Biped.default_params();
    let props = &manifest.parameters_schema["properties"];
    assert_eq!(props["size"]["default"], json!(defaults.size as u64));
    assert_eq!(
        props["segments"]["default"],
        json!(defaults.segments as u64)
    );
}

#[test]
fn installs_discovers_and_executes_to_valid_studio_state() {
    let (store, mut extensions, mut registry) = setup();
    let listed = list_generators(&store, &mut registry, &mut extensions).unwrap();
    assert!(
        listed.iter().any(|g| g.id == CHARACTER_GENERATOR_ID),
        "listed {CHARACTER_GENERATOR_ID}"
    );
    let described = describe_generator(
        &store,
        &mut registry,
        &mut extensions,
        CHARACTER_GENERATOR_ID,
    )
    .unwrap();
    assert!(described.seed_sensitive);

    let candidate =
        execute_candidate(&registry, CHARACTER_GENERATOR_ID, Some(42), &json!({})).unwrap();
    let state: RigStudioState = serde_json::from_slice(&candidate.bytes).unwrap();
    state.validate().unwrap();
    let mesh = state.skinned_mesh.as_ref().expect("appearance mesh");
    assert!(mesh.mesh.vertices.len() > state.skeleton.bones.len());
    assert_eq!(state.active_clip.as_deref(), Some("walk"));
    assert!(state.clips.iter().any(|c| c.name == "idle"));
}

#[test]
fn determinism_and_seed_variation() {
    let (_store, _extensions, registry) = setup();
    let a = execute_candidate(&registry, CHARACTER_GENERATOR_ID, Some(42), &json!({})).unwrap();
    let b = execute_candidate(&registry, CHARACTER_GENERATOR_ID, Some(42), &json!({})).unwrap();
    assert_eq!(a.sha256_hex, b.sha256_hex, "hash twice");
    assert_eq!(a.bytes, b.bytes, "bytes twice");
    // Some seed in the set must produce a different variant.
    let differs = [43u64, 44, 45].iter().any(|seed| {
        let c =
            execute_candidate(&registry, CHARACTER_GENERATOR_ID, Some(*seed), &json!({})).unwrap();
        c.sha256_hex != a.sha256_hex
    });
    assert!(differs, "expected a seed variant among 43..=45");
}

#[test]
fn schema_rejects_out_of_range_size_before_execution() {
    let (_store, _extensions, registry) = setup();
    let params: Value = json!({ "size": 0 });
    let err = execute_candidate(&registry, CHARACTER_GENERATOR_ID, Some(1), &params).unwrap_err();
    assert!(
        matches!(err, GeneratorError::InvalidParameter { ref field, .. } if field == "size"),
        "got {err:?}"
    );
}
