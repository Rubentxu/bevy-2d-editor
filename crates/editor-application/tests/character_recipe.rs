//! TASK-785 focal tests: instantiate a reproducible character
//! from one high-level project recipe.
//!
//! - AC2 parity: `gallery.describe` (source kit/version/schema)
//!   and the preview's executed blueprint facts agree with the
//!   Rust C09 generator (`execute_candidate` over the installed
//!   `gen.character.*` kits): same effective parameters, same
//!   output fingerprint, byte-identical candidates on rerun.
//! - AC1: a recipe instantiates an editable rig instance whose
//!   origin record (kit, version, template, seed, inputs,
//!   fingerprint) is stamped on the instance itself.
//! - AC3: same-named kits (distinct kit ids/templates) never
//!   swap definitions; a kit/template mismatch, an invalid
//!   optional palette override and an absent declared provider
//!   all refuse atomically — no partial definition or instance,
//!   project bytes unchanged.
//!
//! Run: `bld rust cargo test -p editor-application --test character_recipe`

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::InMemoryProjectStore;
use editor_application::RigService;
use editor_application::extension::ExtensionRegistry;
use editor_application::extension::generator::{
    GeneratorRegistry, PermissionGrants, execute_candidate, install_generator_from_dir,
};
use editor_application::gallery::{
    GalleryInstantiateRequest, GalleryPreviewRequest, character_template_for_kit,
};
use editor_application::scene_service::SceneService;
use editor_model::character_blueprint::{
    CHARACTER_GENERATOR_ID, CREATURE_GENERATOR_ID, CharacterBlueprintError, CharacterRecipe,
    instantiate_character_from_recipe,
};
use editor_model::rig_contract::{RigContractError, RigOp};
use editor_model::rig_studio::RigStudioState;
use editor_model::rig_templates::{RigTemplateKind, RigTemplateParams};
use editor_model::{Principal, SceneDocument, rig_revision};
use serde_json::{Value, json};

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
            "bevy2d-character-recipe-{tag}-{}-{n}-{nanos}",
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

fn biped_params(size: f32, segments: u32) -> RigTemplateParams {
    RigTemplateParams {
        size,
        segments,
        ..RigTemplateKind::Biped.default_params()
    }
}

/// AC2: gallery.describe, the executed preview and the Rust C09
/// generator all agree on kit, version, schema, effective
/// parameters and the verifiable output fingerprint.
#[test]
fn describe_preview_and_rust_generator_agree() {
    let dir = TempDir::new("parity");
    let service = SceneService::open_project(dir.path()).expect("open project");
    let root = repo_root();

    for (entry_id, kit_id, template_slug) in [
        ("gallery.character-biped", CHARACTER_GENERATOR_ID, "biped"),
        (
            "gallery.character-creature",
            CREATURE_GENERATOR_ID,
            "quadruped",
        ),
    ] {
        assert_eq!(
            character_template_for_kit(kit_id)
                .expect("character kit")
                .slug(),
            template_slug
        );
        let entry = service.gallery_describe(&root, entry_id).expect("describe");
        assert!(entry.resolves, "{entry_id} notes: {:?}", entry.notes);
        assert_eq!(entry.source_version.as_deref(), Some("1.0.0"));
        assert_eq!(entry.manifest.source.expected_id, kit_id);
        assert_eq!(entry.manifest.recipe.ids, [kit_id]);

        // describe schema == manifest schema == shipped generator schema.
        let generator_json: Value = serde_json::from_slice(
            &std::fs::read(
                root.join("kits/generators")
                    .join(if kit_id == CHARACTER_GENERATOR_ID {
                        "character-biped"
                    } else {
                        "character-creature"
                    })
                    .join("generator.json"),
            )
            .expect("generator.json"),
        )
        .expect("generator.json parses");
        assert_eq!(
            entry
                .source_parameters_schema
                .as_ref()
                .expect("source schema"),
            &generator_json["parameters_schema"],
            "{kit_id} describe schema must equal the Rust generator schema"
        );

        // Preview executes the blueprint (seed mandatory first).
        let no_seed = service
            .gallery_preview(&root, entry_id, &GalleryPreviewRequest::default())
            .expect("preview without seed");
        assert!(!no_seed.ready, "{entry_id} must require a seed");
        assert!(no_seed.character_preview.is_none());

        let preview = service
            .gallery_preview(
                &root,
                entry_id,
                &GalleryPreviewRequest {
                    seed: Some(42),
                    ..GalleryPreviewRequest::default()
                },
            )
            .expect("preview with seed");
        assert!(preview.ready, "{entry_id} blockers: {:?}", preview.blockers);
        let facts = preview.character_preview.expect("character facts executed");
        assert_eq!(facts.template, template_slug);
        assert_eq!(facts.recipe.kit_id, kit_id);
        assert_eq!(facts.recipe.kit_version, "1.0.0");
        assert_eq!(facts.recipe.gallery_entry_id.as_deref(), Some(entry_id));
        assert_eq!(facts.recipe.seed, 42);
        assert!(facts.bones > 8, "{entry_id} bones: {}", facts.bones);
        assert!(facts.slots > 0, "{entry_id} slots: {}", facts.slots);
        assert_eq!(facts.skins.len(), 2, "{entry_id} skins: {:?}", facts.skins);
        assert!(
            facts.clips.iter().any(|c| c == "walk"),
            "{entry_id} clips: {:?}",
            facts.clips
        );
        assert!(
            facts.colliders > 0,
            "{entry_id} colliders: {}",
            facts.colliders
        );
        assert_eq!(facts.output_fingerprint.len(), 64);

        // Independent Rust leg: install the kit through the C09
        // registry and execute the generator with the preview's
        // effective parameters — the candidate must reproduce
        // the preview fingerprint exactly.
        let store = InMemoryProjectStore::new();
        let mut extensions = ExtensionRegistry::with_builtins();
        let mut registry = GeneratorRegistry::with_builtins();
        let kit_dir = root
            .join("kits/generators")
            .join(if kit_id == CHARACTER_GENERATOR_ID {
                "character-biped"
            } else {
                "character-creature"
            });
        install_generator_from_dir(
            &store,
            &mut extensions,
            &mut registry,
            &kit_dir,
            PermissionGrants::default(),
        )
        .expect("install character kit");
        let candidate =
            execute_candidate(&registry, kit_id, Some(42), &preview.effective_parameters)
                .expect("execute Rust generator");
        let candidate_state: RigStudioState =
            serde_json::from_slice(&candidate.bytes).expect("candidate is a RigStudioState");
        assert_eq!(
            rig_revision(&candidate_state),
            facts.output_fingerprint,
            "{kit_id} generator output must match the gallery preview fingerprint"
        );
        let again = execute_candidate(&registry, kit_id, Some(42), &preview.effective_parameters)
            .expect("re-execute Rust generator");
        assert_eq!(
            again.bytes, candidate.bytes,
            "{kit_id} must be byte-reproducible"
        );
    }
}

/// AC1 (native leg): one recipe instantiates an editable
/// instance with its origin stamped, through the same RigOp the
/// browser bridge drives; the generated preview fingerprint and
/// the stamped origin fingerprint coincide.
#[test]
fn recipe_instantiation_stamps_origin_and_stays_editable() {
    let dir = TempDir::new("origin");
    let service = SceneService::open_project(dir.path()).expect("open project");
    let preview = service
        .gallery_preview(
            &repo_root(),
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
    let recipe = facts.recipe.clone();
    assert_eq!(recipe.rig_params.size, 200.0);
    assert_eq!(recipe.rig_params.segments, 2);

    // Model leg: instantiate into an empty studio, then edit the
    // instance in place (it is ordinary editable Rigging state).
    let made = instantiate_character_from_recipe(None, &recipe).expect("instantiate from recipe");
    assert_eq!(made.origin.output_fingerprint, facts.output_fingerprint);
    assert_eq!(made.origin.kit_id, CHARACTER_GENERATOR_ID);
    assert_eq!(made.origin.kit_version, "1.0.0");
    assert_eq!(made.origin.template, "biped");
    assert_eq!(made.origin.seed, 42);
    assert_eq!(made.origin.size, 200.0);
    assert_eq!(made.origin.segments, 2);
    assert_eq!(
        made.origin.gallery_entry_id.as_deref(),
        Some("gallery.character-biped")
    );
    let (_, stamped) = made.state.selected_pair().expect("selected pair");
    assert_eq!(stamped.id, made.instance_id);
    assert_eq!(stamped.character_origin.as_ref(), Some(&made.origin));
    let mut editable = made.state.clone();
    editable
        .set_instance_bone_rotation(
            &made.instance_id,
            &editable.definitions[0].skeleton.bones[1].id.clone(),
            0.25,
            0.0,
        )
        .expect("generated instance accepts Rigging edits");
    editable.validate().expect("edited state still validates");

    // Service leg: the RigOp the WASM bridge sends commits
    // through the production processor onto a document with no
    // rig yet, and the document's instance carries the origin.
    let rig_service = RigService::new(Principal::Agent("character-recipe-ac1".to_string()));
    let mut doc = SceneDocument {
        scene_id: "character-recipe-ac1".to_string(),
        name: "Character Recipe AC1".to_string(),
        ..SceneDocument::default()
    };
    let outcome = rig_service
        .apply_op(
            &doc,
            None,
            &RigOp::InstantiateCharacterRecipe {
                recipe: recipe.clone(),
            },
        )
        .expect("rig op instantiates");
    assert!(
        doc.rig_studio().is_none(),
        "the service itself never mutates the borrowed document"
    );
    editor_bevy::processor::apply(&mut doc, &outcome.envelope.command)
        .expect("envelope applies through the processor");
    let persisted = doc.rig_studio().expect("rig persisted");
    let (_, persisted_inst) = persisted
        .selected_pair()
        .expect("selected persisted instance");
    assert_eq!(
        persisted_inst
            .character_origin
            .as_ref()
            .expect("origin stamped")
            .output_fingerprint,
        facts.output_fingerprint
    );
}

/// AC3 (identity): recipes for two same-display-name kits
/// (biped vs creature character kits) keep separate definitions
/// and origins; re-instantiating one recipe shares its
/// definition and mints an independent instance.
#[test]
fn same_named_kits_keep_separate_definitions_and_origins() {
    let biped = CharacterRecipe::biped("1.0.0", 42, biped_params(180.0, 2));
    let mut creature = CharacterRecipe::creature(
        "1.0.0",
        42,
        RigTemplateParams {
            size: 120.0,
            segments: 3,
            ..RigTemplateKind::Quadruped.default_params()
        },
    );
    creature.gallery_entry_id = Some("gallery.character-creature".to_string());

    let first = instantiate_character_from_recipe(None, &biped).expect("biped instance");
    let second = instantiate_character_from_recipe(Some(&first.state), &creature)
        .expect("creature instance beside biped");
    assert_eq!(second.state.definitions.len(), 2);
    assert_eq!(second.state.instances.len(), 2);
    assert_ne!(second.definition_id, first.definition_id);
    assert_ne!(second.instance_id, first.instance_id);
    assert_ne!(
        second.origin.output_fingerprint, first.origin.output_fingerprint,
        "distinct kits/templates must not produce the same output"
    );

    // Each instance keeps its own origin; neither definition was
    // overwritten by the other kit's generation.
    let biped_inst = second
        .state
        .instances
        .iter()
        .find(|i| i.id == first.instance_id)
        .expect("biped instance still registered");
    assert_eq!(biped_inst.definition_id, first.definition_id);
    assert_eq!(
        biped_inst
            .character_origin
            .as_ref()
            .expect("biped origin")
            .kit_id,
        CHARACTER_GENERATOR_ID
    );
    let creature_inst = second
        .state
        .instances
        .iter()
        .find(|i| i.id == second.instance_id)
        .expect("creature instance registered");
    assert_eq!(
        creature_inst
            .character_origin
            .as_ref()
            .expect("creature origin")
            .kit_id,
        CREATURE_GENERATOR_ID
    );
    let first_def = second
        .state
        .definitions
        .iter()
        .find(|d| d.id == first.definition_id)
        .expect("biped definition intact");
    assert_eq!(first_def, &first.state.definitions[0]);

    // Same recipe again: definition shared, instance independent.
    let third = instantiate_character_from_recipe(Some(&second.state), &biped)
        .expect("second biped instance");
    assert_eq!(
        third.state.definitions.len(),
        2,
        "equal definition must be reused"
    );
    assert_eq!(third.state.instances.len(), 3);
    assert_eq!(third.definition_id, first.definition_id);
    assert_ne!(third.instance_id, first.instance_id);
    assert_eq!(third.origin, first.origin);
}

fn state_bytes(state: &RigStudioState) -> Vec<u8> {
    serde_json::to_vec(state).expect("state serializes")
}

fn project_snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).expect("read dir") {
            let entry = entry.expect("dir entry");
            let path = entry.path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                let rel = path
                    .strip_prefix(base)
                    .expect("prefix")
                    .to_string_lossy()
                    .into_owned();
                out.insert(rel, std::fs::read(&path).expect("read file"));
            }
        }
    }
    let mut snapshot = BTreeMap::new();
    if root.exists() {
        walk(root, root, &mut snapshot);
    }
    snapshot
}

/// AC3 (atomicity): a kit/template mismatch and an invalid
/// optional palette override refuse with the caller's state
/// byte-identical — no partial definition or instance is left
/// behind in either the model or the rig service.
#[test]
fn refusals_are_atomic_without_partial_entities() {
    let biped = CharacterRecipe::biped("1.0.0", 42, biped_params(180.0, 2));
    let made = instantiate_character_from_recipe(None, &biped).expect("seed instance");
    let before = state_bytes(&made.state);

    // Same display identity, wrong kit id for the template: the
    // mismatch must fail loud instead of generating creature
    // content under the biped definition (or vice versa).
    let mut mismatched = biped.clone();
    mismatched.kit_id = CREATURE_GENERATOR_ID.to_string();
    let err = instantiate_character_from_recipe(Some(&made.state), &mismatched)
        .expect_err("kit/template mismatch must refuse");
    assert!(
        matches!(err, CharacterBlueprintError::InvalidRecipe(_)),
        "expected InvalidRecipe, got {err:?}"
    );
    assert_eq!(
        state_bytes(&made.state),
        before,
        "mismatch left the state changed"
    );

    // Invalid optional palette override (the absent provider of
    // appearance variants): generation rejects before any merge.
    let mut bad_palette = biped.clone();
    bad_palette.palette = Some(99);
    let err = instantiate_character_from_recipe(Some(&made.state), &bad_palette)
        .expect_err("invalid palette must refuse");
    assert!(
        matches!(err, CharacterBlueprintError::InvalidPaletteIndex(99)),
        "expected InvalidPaletteIndex, got {err:?}"
    );
    assert_eq!(
        state_bytes(&made.state),
        before,
        "palette refusal left the state changed"
    );

    // Through the rig service the same refusals surface typed
    // and still mutate nothing in the document.
    let rig_service = RigService::new(Principal::Agent("character-recipe-ac3".to_string()));
    let mut doc = SceneDocument {
        scene_id: "character-recipe-ac3".to_string(),
        name: "Character Recipe AC3".to_string(),
        ..SceneDocument::default()
    };
    doc.set_rig_studio(Some(made.state.clone()));
    let doc_before = state_bytes(&doc.rig_studio().expect("rig present"));
    let err = rig_service
        .apply_op(
            &doc,
            None,
            &RigOp::InstantiateCharacterRecipe { recipe: mismatched },
        )
        .expect_err("service must refuse the mismatched recipe");
    assert!(
        matches!(
            err,
            RigContractError::CharacterBlueprint(CharacterBlueprintError::InvalidRecipe(_))
        ),
        "expected typed blueprint refusal, got {err:?}"
    );
    assert_eq!(
        state_bytes(&doc.rig_studio().expect("rig still present")),
        doc_before,
        "service refusal mutated the document rig"
    );
}

/// AC3 (absent provider) at the gallery gate: an entry declaring
/// a dependency on a provider that is not installed previews
/// blocked (no executed character facts) and instantiates
/// nothing — the project stays byte-identical.
#[test]
fn absent_declared_provider_blocks_without_writing() {
    let dir = TempDir::new("absent-provider");
    let root = repo_root();
    // Stage a minimal root: the biped entry edited to require an
    // absent provider, its real generator source, and the cited
    // test file (this file) so resolution itself stays green.
    let stage = dir.path().join("stage");
    let gallery_dir = stage.join("gallery");
    std::fs::create_dir_all(&gallery_dir).unwrap();
    let mut manifest: Value = serde_json::from_slice(
        &std::fs::read(root.join("gallery/character-biped.gallery.json")).unwrap(),
    )
    .expect("shipped manifest parses");
    manifest["dependencies"] = json!([{ "id": "kit.absent-provider", "min_version": "1.0.0" }]);
    std::fs::write(
        gallery_dir.join("character-biped.gallery.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
    let kit_dst = stage.join("kits/generators/character-biped");
    std::fs::create_dir_all(&kit_dst).unwrap();
    std::fs::copy(
        root.join("kits/generators/character-biped/generator.json"),
        kit_dst.join("generator.json"),
    )
    .unwrap();
    let tests_dst = stage.join("crates/editor-application/tests");
    std::fs::create_dir_all(&tests_dst).unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/character_recipe.rs"),
        tests_dst.join("character_recipe.rs"),
    )
    .unwrap();

    let service = SceneService::open_project(dir.path()).expect("open project");
    let project_root = dir.path().to_path_buf();
    let before = project_snapshot(&project_root);

    let request = GalleryPreviewRequest {
        seed: Some(42),
        ..GalleryPreviewRequest::default()
    };
    let preview = service
        .gallery_preview(&stage, "gallery.character-biped", &request)
        .expect("preview with absent provider");
    assert!(
        !preview.ready,
        "absent provider must block: {:?}",
        preview.blockers
    );
    assert!(
        preview
            .blockers
            .iter()
            .any(|b| b.contains("kit.absent-provider")),
        "blocker must name the absent provider: {:?}",
        preview.blockers
    );
    assert!(
        preview.character_preview.is_none(),
        "a blocked preview must not execute character generation"
    );

    let err = service
        .gallery_instantiate(
            &stage,
            &GalleryInstantiateRequest {
                entry_id: "gallery.character-biped".to_string(),
                preview: request,
            },
        )
        .expect_err("instantiate must refuse on the absent provider");
    assert!(err.to_string().contains("kit.absent-provider"), "{err}");
    assert_eq!(
        project_snapshot(&project_root),
        before,
        "a refused instantiate must leave the project byte-identical (no partial install)"
    );
}

/// AC2 (reproducibility): the same recipe regenerates identical
/// bytes and fingerprint; a different seed records a different
/// verifiable output instead of silently reusing the first.
#[test]
fn same_recipe_reproduces_identical_output() {
    let recipe = CharacterRecipe::biped("1.0.0", 7, biped_params(180.0, 2));
    let first = instantiate_character_from_recipe(None, &recipe).expect("first generation");
    let second = instantiate_character_from_recipe(None, &recipe).expect("second generation");
    assert_eq!(state_bytes(&first.state), state_bytes(&second.state));
    assert_eq!(first.origin, second.origin);
    assert_eq!(first.instance_id, second.instance_id);

    let other_seed = CharacterRecipe::biped("1.0.0", 8, biped_params(180.0, 2));
    let other = instantiate_character_from_recipe(None, &other_seed).expect("other seed");
    assert_ne!(
        other.origin.output_fingerprint,
        first.origin.output_fingerprint
    );
    assert_eq!(other.origin.seed, 8);
}
