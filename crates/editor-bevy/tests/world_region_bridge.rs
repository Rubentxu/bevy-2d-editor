//! TASK-771 bridge witness: the `wasm_world_region` native cores
//! (the same bodies the WASM wrappers delegate to) persist the world
//! studio manifest into the level asset document, preview without
//! mutating it, and gate seed adoption on a reviewed diff.

#[path = "support/mod.rs"]
mod support;

use editor_bevy::asset_state::{with_asset_body_cache_mut, with_asset_doc};
use editor_bevy::scene_asset::{SceneAssetDocument, SceneAssetRole};
use editor_bevy::wasm_world_region::{
    world_studio_adopt_region_inner, world_studio_preview_region_inner,
    world_studio_save_manifest_inner,
};
use editor_model::principal::Principal;
use editor_model::time::Timestamp;
use editor_model::world_studio::{
    WORLD_STUDIO_KEY, WorldGenParams, WorldRegion, WorldStudioState, generate,
};
use std::sync::{Arc, Mutex};

const ASSET_PATH: &str = "t771-level.asset.json";
const ASSET_ID: &str = "level-771";

fn fresh_session() {
    let session: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
        Arc::new(Mutex::new(support::FakeSessionWithDefaults::default()));
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new().with_editor_session(session),
    );
}

fn level_doc() -> SceneAssetDocument {
    SceneAssetDocument {
        layers: vec![],
        asset_id: ASSET_ID.to_string(),
        logical_path: ASSET_PATH.to_string(),
        role: SceneAssetRole::Level,
        version: 1,
        entities: vec![],
        relationships: vec![],
        exposed_properties: vec![],
        metadata: Default::default(),
        extension_data: Default::default(),
    }
}

fn focus(d: SceneAssetDocument) {
    with_asset_body_cache_mut(|cache| {
        cache.insert(d.logical_path.clone(), d.clone());
    });
    let _ = editor_bevy::ports_bridge::with_asset_mut(|s| {
        s.focus_asset(editor_model::AssetFocus::Focused {
            doc: d,
            log: editor_model::AssetOperationLog::new(),
        });
    });
}

fn doc_json() -> String {
    with_asset_doc(|doc_opt| {
        serde_json::to_string(doc_opt.expect("asset must stay focused")).unwrap()
    })
}

fn stored_seed() -> Option<u64> {
    with_asset_doc(|doc_opt| {
        let doc = doc_opt.expect("asset must stay focused");
        let state: WorldStudioState =
            serde_json::from_value(doc.extension_data.get(WORLD_STUDIO_KEY)?.clone()).ok()?;
        state.params.and_then(|p| p.seed)
    })
}

fn params_json(seed: u64, width: u32, height: u32) -> String {
    serde_json::to_string(&WorldGenParams::new(seed, width, height)).unwrap()
}

fn region_json() -> String {
    serde_json::to_string(&WorldRegion {
        x: 0,
        y: 0,
        width: 40,
        height: 24,
    })
    .unwrap()
}

#[test]
fn save_preview_adopt_roundtrip_through_asset_document() {
    fresh_session();
    focus(level_doc());

    // Missing seed fails typed before any mutation.
    let mut no_seed = WorldGenParams::new(42, 40, 24);
    no_seed.seed = None;
    let err = world_studio_save_manifest_inner(
        ASSET_PATH,
        &serde_json::to_string(&no_seed).unwrap(),
    )
    .unwrap_err();
    assert!(err.contains("missing seed"), "typed missing-seed error: {err}");
    assert_eq!(stored_seed(), None, "failed save must not persist a manifest");

    // Preview before saving a manifest names the missing manifest.
    let err = world_studio_preview_region_inner(ASSET_PATH, &params_json(43, 40, 24), &region_json())
        .unwrap_err();
    assert!(
        err.contains("no saved generation manifest"),
        "preview without manifest must fail honestly: {err}"
    );

    // Save the manifest (seed 42); the document now carries it.
    let saved = world_studio_save_manifest_inner(ASSET_PATH, &params_json(42, 40, 24)).unwrap();
    let saved_state: WorldStudioState = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved_state.params.unwrap().seed, Some(42));
    assert_eq!(stored_seed(), Some(42));

    // Preview a new seed: hash equals the Rust generator's, document
    // byte-identical afterwards (discard-safe).
    let doc_before = doc_json();
    let preview_json =
        world_studio_preview_region_inner(ASSET_PATH, &params_json(43, 40, 24), &region_json())
            .unwrap();
    let preview: serde_json::Value = serde_json::from_str(&preview_json).unwrap();
    let expected = generate(&WorldGenParams::new(43, 40, 24)).unwrap();
    assert_eq!(preview["candidate_hash"], expected.world_hash());
    assert_eq!(preview["seed_changed"], true);
    assert_eq!(doc_json(), doc_before, "preview must never mutate the document");

    // Seed a manual override directly in the stored state, then the
    // adopt gate applies through the bridge too.
    let mut seeded = with_asset_doc(|doc_opt| {
        doc_opt.expect("asset must stay focused").clone()
    });
    let mut state: WorldStudioState =
        serde_json::from_value(seeded.extension_data.get(WORLD_STUDIO_KEY).unwrap().clone())
            .unwrap();
    state
        .paint_override((10, 20), 5, Principal::User, Timestamp(3), "hand pond")
        .unwrap();
    seeded.extension_data.insert(
        WORLD_STUDIO_KEY.to_string(),
        serde_json::to_value(&state).unwrap(),
    );
    focus(seeded);
    let seeded_overrides = with_asset_doc(|doc_opt| {
        let doc = doc_opt.expect("asset must stay focused");
        let state: WorldStudioState =
            serde_json::from_value(doc.extension_data.get(WORLD_STUDIO_KEY).unwrap().clone())
                .unwrap();
        state.overrides.len()
    });
    assert_eq!(seeded_overrides, 1, "seeded override must be in the focused document");
    let err = world_studio_adopt_region_inner(ASSET_PATH, &params_json(44, 40, 24), "").unwrap_err();
    assert!(err.contains("unreviewed"), "unreviewed adoption must fail: {err}");
    assert_eq!(stored_seed(), Some(42), "refused adoption keeps the saved manifest");

    // With the reviewed preview the adoption lands and persists.
    let preview_json =
        world_studio_preview_region_inner(ASSET_PATH, &params_json(44, 40, 24), &region_json())
            .unwrap();
    let adopted =
        world_studio_adopt_region_inner(ASSET_PATH, &params_json(44, 40, 24), &preview_json)
            .unwrap();
    let adopted_value: serde_json::Value = serde_json::from_str(&adopted).unwrap();
    assert_eq!(adopted_value["state"]["params"]["seed"], 44);
    assert_eq!(stored_seed(), Some(44));
    // The effective world keeps the hand override (declared policy):
    // its hash is exactly the regeneration of the persisted state.
    let persisted: WorldStudioState =
        serde_json::from_value(adopted_value["state"].clone()).unwrap();
    let effective = editor_model::world_studio::regenerate_from_state(&persisted).unwrap();
    assert_eq!(adopted_value["world_hash"], effective.world_hash());
    assert_eq!(effective.value_at(10, 20), 5, "hand override survives adoption");
}
