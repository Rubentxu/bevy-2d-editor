//! TASK-712 (R26 b30): characterization of the scene-lifecycle
//! workflows now owned by `scene_session` (moved from the
//! `editor-bevy` root). One sequential test drives the whole
//! lifecycle because the session root and the `SceneRegistry` are
//! process-global singletons.
//!
//! The typed cores are exercised here; the thin `#[wasm_bindgen]`
//! root wrappers only translate `SceneLifecycleError` back to the
//! historical JS encodings, so preserving the core error taxonomy
//! (registry codes, exact messages) preserves the JS contract.

#[path = "support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use editor_bevy::document::{Entity, SceneDocument};
use editor_bevy::operation_log::OperationLog;
use editor_bevy::scene_session::{
    clear_active_doc, create_scene, create_scene_copy, delete_scene, discard_and_switch,
    discard_scene_changes, list_scene_entities, list_scenes_extended, registry_current_scene_id,
    rename_scene, replace_active_doc, snapshot_active_doc, switch_scene, switch_scene_commit,
    with_active_doc_mut, SceneLifecycleError,
};
use editor_bevy::scene_state::{with_registry, with_registry_mut};
use editor_bevy::StableId;
use editor_model::EditorSessionPort;

fn fresh_session() {
    let session = support::FakeSessionWithDefaults(support::FakeSession::new());
    let arc: Arc<Mutex<dyn EditorSessionPort>> = Arc::new(Mutex::new(session));
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new().with_editor_session(arc),
    );
}

fn empty_doc(id: &str, name: &str) -> SceneDocument {
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: id.to_string(),
        name: name.to_string(),
        entities: Vec::new(),
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    }
}

fn entity(id: &str, name: &str) -> Entity {
    Entity {
        id: StableId::new(id),
        local_id: editor_model::ids::LocalId::new(""),
        name: name.to_string(),
        parent: None,
        components: Vec::new(),
        extension_data: BTreeMap::new(),
    }
}

#[test]
fn scene_lifecycle_workflows_keep_contract() {
    fresh_session();
    clear_active_doc();

    // No source to copy from and no current scene to commit from:
    // the historical messages survive as typed variants.
    let err = create_scene_copy("Copy").unwrap_err();
    assert!(matches!(err, SceneLifecycleError::NoSceneToCopy), "{err:?}");
    assert_eq!(
        err.to_string(),
        "scene_create_copy: no current scene to copy from"
    );
    let err = switch_scene_commit("Anything").unwrap_err();
    assert!(
        matches!(err, SceneLifecycleError::NoCurrentScene),
        "{err:?}"
    );
    assert_eq!(err.to_string(), "No current scene");

    // TASK-537: with a provisional (unregistered) document focused,
    // create must not steal the registry current pointer from it
    // (`replace_active_doc` points current at the provisional doc).
    replace_active_doc(empty_doc("prov-1", "Provisional")).expect("session installed");
    assert_eq!(create_scene("First").expect("create"), "First");
    assert_eq!(registry_current_scene_id().as_deref(), Some("prov-1"));
    assert_eq!(create_scene("First").expect("create dedupes"), "First-2");
    assert_eq!(registry_current_scene_id().as_deref(), Some("prov-1"));

    // With nothing focused and no current, the next create claims it.
    clear_active_doc();
    with_registry_mut(|r| r.set_current(None));
    assert_eq!(create_scene("Second").expect("create"), "Second");
    assert_eq!(registry_current_scene_id().as_deref(), Some("Second"));

    // Clean the Second entry so the probe switch below is direct.
    let second_doc = with_registry(|r| r.get("Second")).expect("Second").scene;
    with_registry_mut(|r| {
        r.mark_saved_for("Second", second_doc);
    });

    // Probe switch from a clean source swaps immediately.
    let result = switch_scene("First").expect("probe switch");
    assert!(result.switched);
    assert!(!result.dirty_prompt_required);
    assert_eq!(registry_current_scene_id().as_deref(), Some("First"));
    assert_eq!(
        snapshot_active_doc().expect("focused").name,
        "First",
        "swap loads the target document into the focus"
    );

    // Edit the focus in place (replace_active_doc would re-key the
    // registry by scene_id) and flag the entry dirty: the probe now
    // demands the dirty prompt without switching.
    let pushed = with_active_doc_mut(|doc| doc.entities.push(entity("ent-1", "Hero")));
    assert_eq!(pushed, Some(()));
    with_registry_mut(|r| r.mark_current_dirty());
    let listed = list_scenes_extended();
    let first = listed
        .iter()
        .find(|s| s.id == "First")
        .expect("First listed");
    assert!(first.is_dirty, "current entry overlays focus dirty state");

    let result = switch_scene("First-2").expect("probe switch");
    assert!(!result.switched);
    assert!(result.dirty_prompt_required);
    assert_eq!(registry_current_scene_id().as_deref(), Some("First"));

    // Discard-and-switch reverts the source to its baseline BEFORE
    // the swap, so the unsaved entity does not survive in First.
    discard_and_switch("First-2").expect("discard and switch");
    assert_eq!(registry_current_scene_id().as_deref(), Some("First-2"));
    assert_eq!(snapshot_active_doc().expect("focused").name, "First-2");
    let first_entry = with_registry(|r| r.get("First")).expect("First entry");
    assert!(
        first_entry.scene.entities.is_empty(),
        "discard reverted First to its baseline"
    );

    // Dirty-prompt round-trip via commit.
    with_registry_mut(|r| r.mark_current_dirty());
    let result = switch_scene("Second").expect("probe switch");
    assert!(result.dirty_prompt_required);
    switch_scene_commit("Second").expect("commit switch");
    assert_eq!(registry_current_scene_id().as_deref(), Some("Second"));

    // Rename dedupes against existing names and keeps the typed
    // NOT_FOUND code for unknown scenes.
    assert_eq!(
        rename_scene("Second", "First").expect("rename dedupes"),
        "First-3"
    );
    assert_eq!(registry_current_scene_id().as_deref(), Some("First-3"));
    let err = rename_scene("nope", "X").unwrap_err();
    assert_eq!(err.code, "NOT_FOUND");

    // Entity listing reads the registry entry; unknown scenes are empty.
    let mut with_ent = empty_doc("scene-first", "First");
    with_ent.entities.push(entity("ent-1", "Hero"));
    with_registry_mut(|r| r.store_to("First", with_ent, OperationLog::new_const()));
    let entities = list_scene_entities("First");
    assert_eq!(entities.len(), 1);
    assert_eq!(entities[0]["stable_id"], "ent-1");
    assert_eq!(entities[0]["name"], "Hero");
    assert!(list_scene_entities("missing").is_empty());

    // Discard of a non-current scene reverts its entry to baseline.
    discard_scene_changes("First").expect("discard non-current");
    let first_entry = with_registry(|r| r.get("First")).expect("First entry");
    assert!(first_entry.scene.entities.is_empty());

    // Copy seeds from the focused document (explicit copy path only).
    assert_eq!(
        create_scene_copy("CopyOfCurrent").expect("copy current"),
        "CopyOfCurrent"
    );

    // Delete: unknown scene is NOT_FOUND; the last scene is LAST_SCENE.
    delete_scene("CopyOfCurrent").expect("delete copy");
    let err = delete_scene("CopyOfCurrent").unwrap_err();
    assert_eq!(err.code, "NOT_FOUND");
    delete_scene("First-2").expect("delete First-2");
    delete_scene("First-3").expect("delete First-3");
    let err = delete_scene("First").unwrap_err();
    assert_eq!(err.code, "LAST_SCENE");
}
