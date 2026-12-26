//! TASK-479 — valid commands inside a `Command::Batch` (R9-K).
//!
//! Boundary pinned here (processor lane + transaction-kernel lane):
//!
//! | Operation kind | Single | Inside `Batch` |
//! |---|---|
//! | Local document edit (`SetComponentField`, …) | applies, inverse restores | applies identically; simulation sees sequential effects; inverse batch restores |
//! | `ReplaceInstanceAsset` with a resolved asset body (`ProcessorContext::with_asset_body`) | resyncs overrides against the new asset | same resync (the body is read-only input and propagates to batch children) |
//! | `ReplaceInstanceAsset` without a body | legacy: no resync | legacy: no resync (unchanged) |
//! | Gallery scene-file ops (`Create/RemoveGallerySceneFile`, project-store effect) | applies against the context store; inverse swaps variants | **rejected early** at validate with `BatchFailed { index, Unsupported(..) }` — a document snapshot cannot roll back a store write, so the combination has no transactional guarantee |
//!
//! Guarantees demonstrated with a counting fake `ProjectStore`:
//!   - A `Command::Batch` simulation (`validate`) and a rejected batch
//!     produce **zero** external writes/deletes.
//!   - The accepted single gallery op writes exactly once; undo deletes once.
//!   - Kernel lane (`SceneCommandApplier`): the kernel's preflight
//!     simulation runs gallery ops against a throwaway store, so a
//!     changeset rejected at preflight writes nothing; a successful
//!     single-op changeset writes exactly once (at real apply); an
//!     apply-phase gallery failure is compensated by the kernel
//!     rollback inverses (net store effect zero, typed cause kept).

use editor_bevy::document::{ComponentInstance, Entity, LocalId, SceneDocument, StableId};
use editor_bevy::processor::{ProcessorContext, apply_with_context, validate};
use editor_bevy::scene_asset::{AssetReference, SceneAssetDocument, SceneAssetRole};
use editor_bevy::scene_instance::{ComponentOverride, ComponentOverrideStatus, SceneInstance};
use editor_model::command::{Command, CommandError};
use editor_model::ports::{ProjectStore, StoreEntry, StoreError};
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Counting fake `ProjectStore`: every `write`/`delete` call is tallied
/// so tests can prove "zero external writes" instead of inferring it.
#[derive(Default)]
struct CountingStore {
    files: Mutex<HashMap<String, Vec<u8>>>,
    writes: AtomicUsize,
    deletes: AtomicUsize,
}

impl CountingStore {
    fn counts(&self) -> (usize, usize) {
        (
            self.writes.load(Ordering::SeqCst),
            self.deletes.load(Ordering::SeqCst),
        )
    }
    /// Seed a file without counting it as a write under test.
    fn seed(&self, path: &str, bytes: &[u8]) {
        self.files
            .lock()
            .unwrap()
            .insert(path.to_string(), bytes.to_vec());
    }
    fn get(&self, path: &str) -> Option<Vec<u8>> {
        self.files.lock().unwrap().get(path).cloned()
    }
}

impl ProjectStore for CountingStore {
    fn list(&self, prefix: &str) -> Result<Vec<StoreEntry>, StoreError> {
        Ok(self
            .files
            .lock()
            .unwrap()
            .keys()
            .filter(|p| p.starts_with(prefix))
            .map(|p| StoreEntry {
                path: p.clone(),
                size: 0,
                modified_ms: 0,
            })
            .collect())
    }
    fn read(&self, path: &str) -> Result<Vec<u8>, StoreError> {
        self.files
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .ok_or_else(|| StoreError::NotFound(path.to_string()))
    }
    fn write(&self, path: &str, bytes: &[u8], _atomic: bool) -> Result<(), StoreError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.files
            .lock()
            .unwrap()
            .insert(path.to_string(), bytes.to_vec());
        Ok(())
    }
    fn delete(&self, path: &str) -> Result<(), StoreError> {
        self.deletes.fetch_add(1, Ordering::SeqCst);
        self.files.lock().unwrap().remove(path);
        Ok(())
    }
    fn exists(&self, path: &str) -> Result<bool, StoreError> {
        Ok(self.files.lock().unwrap().contains_key(path))
    }
    fn flush(&self) -> Pin<Box<dyn Future<Output = Result<(), StoreError>> + '_>> {
        Box::pin(async { Ok(()) })
    }
}

fn counting_store() -> Arc<CountingStore> {
    Arc::new(CountingStore::default())
}

fn store_ctx(store: &Arc<CountingStore>) -> ProcessorContext {
    ProcessorContext::empty().with_project_store(Some(store.clone() as Arc<dyn ProjectStore>))
}

// ---- fixtures ----

fn doc_with_transform() -> SceneDocument {
    let mut doc = SceneDocument {
        version: "0.1".to_string(),
        scene_id: "batch_boundary_test".to_string(),
        name: "Batch Boundary Test".to_string(),
        entities: vec![],
        instances: BTreeMap::new(),
        extension_data: Default::default(),
    };
    doc.entities.push(Entity {
        id: StableId::new("ent_a"),
        local_id: LocalId::new("ent_a"),
        name: "A".to_string(),
        parent: None,
        components: vec![ComponentInstance {
            type_id: editor_bevy::schema::ComponentTypeId::new("editor.Transform2D"),
            values: json!({"translation": {"x": 1.0, "y": 2.0}, "rotation": 0.0}),
        }],
        extension_data: Default::default(),
    });
    doc
}

fn set_field(field_path: &str, value: serde_json::Value) -> Command {
    Command::SetComponentField {
        entity_id: StableId::new("ent_a"),
        type_id: editor_bevy::schema::ComponentTypeId::new("editor.Transform2D"),
        field_path: field_path.to_string(),
        value,
    }
}

const GALLERY_TARGET: &str = "scenes/composition-lab.scene.json";

fn gallery_document(name: &str) -> SceneDocument {
    let mut doc = doc_with_transform();
    doc.scene_id = "composition-lab".to_string();
    doc.name = name.to_string();
    doc
}

fn gallery_create(name: &str) -> Command {
    Command::CreateGallerySceneFile {
        entry_id: "gallery.composition-lab".to_string(),
        target_path: GALLERY_TARGET.to_string(),
        document: gallery_document(name),
    }
}

fn doc_json(doc: &SceneDocument) -> serde_json::Value {
    serde_json::to_value(doc).unwrap()
}

/// Document with one instance whose single override is Active against
/// asset local entity "abc".
fn doc_with_instance() -> SceneDocument {
    let mut doc = doc_with_transform();
    doc.instances.insert(
        StableId::new("inst_1"),
        SceneInstance {
            instance_id: StableId::new("inst_1"),
            asset_ref: AssetReference::new("assets/test"),
            asset_version_seen: 1,
            id_map: BTreeMap::new(),
            instance_components: vec![],
            component_overrides: vec![ComponentOverride {
                target_local_id: editor_bevy::scene_asset::LocalId::new("abc"),
                component_type_id: editor_bevy::schema::ComponentTypeId::new("editor.Sprite2D"),
                field_path: vec!["asset".to_string()],
                value: json!("cannon.png"),
                status: ComponentOverrideStatus::Active,
            }],
            orphaned_component_overrides: vec![],
        },
    );
    doc
}

/// Asset body v2 with no entities: resync orphans the "abc" override.
fn asset_body_v2() -> SceneAssetDocument {
    SceneAssetDocument {
        layers: vec![],
        asset_id: "asset_test".to_string(),
        logical_path: "assets/new".to_string(),
        role: SceneAssetRole::Actor,
        version: 2,
        entities: vec![],
        relationships: vec![],
        exposed_properties: vec![],
        metadata: Default::default(),
        extension_data: Default::default(),
    }
}

fn replace_cmd() -> Command {
    Command::ReplaceInstanceAsset {
        instance_id: StableId::new("inst_1"),
        new_asset_ref: AssetReference::new("assets/new"),
        new_asset_version: 2,
        captured_old: None,
    }
}

// ---- processor lane: local edits ----

#[test]
fn single_vs_batch_local_edit_same_result_and_inverse_restores() {
    let store = counting_store();
    let ctx = store_ctx(&store);
    let batch = Command::Batch {
        label: "two fields".to_string(),
        commands: vec![
            set_field("translation.x", json!(10.0)),
            set_field("translation.y", json!(20.0)),
        ],
    };

    // Single lane: two sequential applies.
    let mut single_doc = doc_with_transform();
    let original = doc_json(&single_doc);
    let inv1 = apply_with_context(
        &mut single_doc,
        &set_field("translation.x", json!(10.0)),
        &ctx,
    )
    .unwrap();
    let inv2 = apply_with_context(
        &mut single_doc,
        &set_field("translation.y", json!(20.0)),
        &ctx,
    )
    .unwrap();

    // Batch lane: one grouped apply.
    let mut batch_doc = doc_with_transform();
    let batch_inverse = apply_with_context(&mut batch_doc, &batch, &ctx).unwrap();

    assert_eq!(doc_json(&single_doc), doc_json(&batch_doc));
    assert_eq!(
        batch_doc.entities[0].components[0].values["translation"],
        json!({"x": 10.0, "y": 20.0})
    );
    // Local ops never touch the store, even when one is wired in.
    assert_eq!(store.counts(), (0, 0));

    // Batch inverse restores the pre-batch document exactly; single
    // inverses restore it in reverse order too.
    apply_with_context(&mut batch_doc, &batch_inverse, &ctx).unwrap();
    assert_eq!(doc_json(&batch_doc), original);
    apply_with_context(&mut single_doc, &inv2, &ctx).unwrap();
    apply_with_context(&mut single_doc, &inv1, &ctx).unwrap();
    assert_eq!(doc_json(&single_doc), original);
    assert_eq!(store.counts(), (0, 0));
}

#[test]
fn batch_invalid_second_op_rejected_before_any_write() {
    let store = counting_store();
    let ctx = store_ctx(&store);
    let mut doc = doc_with_transform();
    let before = doc_json(&doc);
    let batch = Command::Batch {
        label: "one good, one bad".to_string(),
        commands: vec![
            set_field("translation.x", json!(99.0)),
            set_field("translation.z", json!(1.0)),
        ],
    };
    let err = apply_with_context(&mut doc, &batch, &ctx).unwrap_err();
    assert!(
        matches!(
            err,
            CommandError::BatchFailed {
                index: 1,
                ref source
            } if matches!(source.as_ref(), CommandError::FieldNotFound(_))
        ),
        "expected BatchFailed{{index:1, FieldNotFound}}, got {err:?}"
    );
    assert_eq!(doc_json(&doc), before);
    assert_eq!(store.counts(), (0, 0));
}

// ---- processor lane: gallery ops ----

#[test]
fn batch_with_gallery_rejected_early_zero_writes_both_positions() {
    for (label, commands, expected_index) in [
        (
            "gallery second",
            vec![
                set_field("translation.x", json!(10.0)),
                gallery_create("One"),
            ],
            1usize,
        ),
        (
            "gallery first",
            vec![
                gallery_create("One"),
                set_field("translation.x", json!(10.0)),
            ],
            0usize,
        ),
    ] {
        let store = counting_store();
        let ctx = store_ctx(&store);
        let mut doc = doc_with_transform();
        let before = doc_json(&doc);
        let batch = Command::Batch {
            label: label.to_string(),
            commands,
        };

        // Pure simulation (`validate`) rejects with the same typed
        // cause before anything is applied.
        let sim_err = validate(&doc, &batch).unwrap_err();
        assert!(
            matches!(
                sim_err,
                CommandError::BatchFailed {
                    index,
                    ref source
                } if index == expected_index && matches!(source.as_ref(), CommandError::Unsupported(_))
            ),
            "{label}: expected BatchFailed{{index:{expected_index}, Unsupported}}, got {sim_err:?}"
        );
        assert!(
            sim_err.to_string().contains("not valid inside a Batch"),
            "{label}: early rejection must name the boundary, got: {sim_err}"
        );

        let err = apply_with_context(&mut doc, &batch, &ctx).unwrap_err();
        assert_eq!(format!("{err:?}"), format!("{sim_err:?}"), "{label}");
        assert_eq!(doc_json(&doc), before, "{label}: document untouched");
        assert_eq!(store.counts(), (0, 0), "{label}: zero external writes");
        assert!(!store.get(GALLERY_TARGET).is_some(), "{label}");
    }
}

#[test]
fn nested_batch_with_gallery_rejected_zero_writes() {
    let store = counting_store();
    let ctx = store_ctx(&store);
    let mut doc = doc_with_transform();
    let before = doc_json(&doc);
    let batch = Command::Batch {
        label: "outer".to_string(),
        commands: vec![Command::Batch {
            label: "inner".to_string(),
            commands: vec![gallery_create("Nested")],
        }],
    };
    let err = apply_with_context(&mut doc, &batch, &ctx).unwrap_err();
    assert!(
        err.to_string().contains("not valid inside a Batch"),
        "nested gallery op must be rejected with the boundary cause, got: {err:?}"
    );
    assert_eq!(doc_json(&doc), before);
    assert_eq!(store.counts(), (0, 0));
}

#[test]
fn single_gallery_roundtrip_counts_one_write_one_delete() {
    let store = counting_store();
    let ctx = store_ctx(&store);
    let mut doc = doc_with_transform();
    let before = doc_json(&doc);

    let inverse = apply_with_context(&mut doc, &gallery_create("One"), &ctx).unwrap();
    assert_eq!(store.counts(), (1, 0));
    assert!(store.get(GALLERY_TARGET).is_some());
    assert_eq!(
        doc_json(&doc),
        before,
        "gallery ops never mutate the current document"
    );

    let redo = apply_with_context(&mut doc, &inverse, &ctx).unwrap();
    assert_eq!(store.counts(), (1, 1));
    assert!(store.get(GALLERY_TARGET).is_none());

    apply_with_context(&mut doc, &redo, &ctx).unwrap();
    assert_eq!(store.counts(), (2, 1));
    assert!(store.get(GALLERY_TARGET).is_some());
}

// ---- processor lane: replace with body ----

#[test]
fn replace_with_body_single_and_batch_resync_identically() {
    let ctx = ProcessorContext::with_asset_body(Some(asset_body_v2()));
    let batch = Command::Batch {
        label: "replace in batch".to_string(),
        commands: vec![replace_cmd()],
    };

    let mut single_doc = doc_with_instance();
    let single_inverse = apply_with_context(&mut single_doc, &replace_cmd(), &ctx).unwrap();

    let mut batch_doc = doc_with_instance();
    let batch_inverse = apply_with_context(&mut batch_doc, &batch, &ctx).unwrap();

    // Both lanes resync: the "abc" override is orphaned against the
    // entity-less v2 body, and the instance records equal out JSON.
    let single_inst = &single_doc.instances[&StableId::new("inst_1")];
    assert_eq!(single_inst.asset_ref.as_str(), "assets/new");
    assert_eq!(single_inst.asset_version_seen, 2);
    assert!(single_inst.component_overrides.is_empty());
    assert_eq!(single_inst.orphaned_component_overrides.len(), 1);
    assert_eq!(
        serde_json::to_value(&single_doc.instances).unwrap(),
        serde_json::to_value(&batch_doc.instances).unwrap(),
        "batch apply must resync exactly like the single apply"
    );

    // Inverses restore ref/version on both lanes (no body on undo:
    // override reclassification is not replayed, as before TASK-479).
    let empty = ProcessorContext::empty();
    let single_back = match &single_inverse {
        Command::ReplaceInstanceAsset { .. } => single_inverse.clone(),
        other => panic!("unexpected single inverse: {other:?}"),
    };
    apply_with_context(&mut single_doc, &single_back, &empty).unwrap();
    apply_with_context(&mut batch_doc, &batch_inverse, &empty).unwrap();
    for doc in [&single_doc, &batch_doc] {
        let inst = &doc.instances[&StableId::new("inst_1")];
        assert_eq!(inst.asset_ref.as_str(), "assets/test");
        assert_eq!(inst.asset_version_seen, 1);
    }
}

#[test]
fn replace_in_batch_without_body_keeps_legacy_no_resync() {
    let mut doc = doc_with_instance();
    let batch = Command::Batch {
        label: "replace without body".to_string(),
        commands: vec![replace_cmd()],
    };
    apply_with_context(&mut doc, &batch, &ProcessorContext::empty()).unwrap();
    let inst = &doc.instances[&StableId::new("inst_1")];
    assert_eq!(inst.asset_ref.as_str(), "assets/new");
    assert_eq!(inst.asset_version_seen, 2);
    assert_eq!(
        inst.component_overrides.len(),
        1,
        "no body, no resync (legacy)"
    );
    assert_eq!(
        inst.component_overrides[0].status,
        ComponentOverrideStatus::Active
    );
    assert!(inst.orphaned_component_overrides.is_empty());
}

// ---- kernel lane (transaction_bridge) ----

fn install_store(store: Arc<CountingStore>) {
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new()
            .with_project_store(store as Arc<dyn ProjectStore>),
    );
}

fn kernel_changeset(id: &str, ops: Vec<Command>) -> editor_model::transaction::ChangeSet<Command> {
    use editor_model::transaction::{ChangeOrigin, ChangeSet};
    let mut cs = ChangeSet::new(
        id.to_string(),
        ChangeOrigin::Human,
        editor_model::Principal::User,
        "TASK-479 batch boundary".to_string(),
    );
    for op in ops {
        cs.push_op(op);
    }
    cs
}

/// One sequential test: composition-root installs are process-global,
/// so every kernel scenario reinstalls its own counting store here
/// instead of racing parallel installs.
#[test]
fn kernel_lane_simulation_writes_nothing_real_apply_writes_once() {
    use editor_bevy::transaction_bridge::scene_transaction_kernel;
    use editor_model::session::HistoryScope;
    use editor_model::transaction::KernelError;

    let kernel = scene_transaction_kernel();

    // (a) Successful single-op gallery changeset: exactly one write
    // (real apply), none from the kernel's simulation phase; undo
    // changeset deletes exactly once.
    let store = counting_store();
    install_store(store.clone());
    let mut doc = doc_with_transform();
    let mut history = HistoryScope::new();
    let cs = kernel_changeset("k-gallery", vec![gallery_create("One")]);
    let receipt = kernel.apply_atomic(&cs, &mut doc, &mut history).unwrap();
    assert_eq!(store.counts(), (1, 0));
    assert!(store.get(GALLERY_TARGET).is_some());
    assert_eq!(receipt.inverses.len(), 1);
    assert!(matches!(
        &receipt.inverses[0],
        Command::RemoveGallerySceneFile { .. }
    ));
    let undo = kernel_changeset("k-gallery-undo", receipt.inverses.clone());
    kernel.apply_atomic(&undo, &mut doc, &mut history).unwrap();
    assert_eq!(store.counts(), (1, 1));
    assert!(store.get(GALLERY_TARGET).is_none());

    // (b) Changeset rejected at preflight (second op invalid): the
    // gallery op must not have written during simulation.
    let store = counting_store();
    install_store(store.clone());
    let mut doc = doc_with_transform();
    let before = doc_json(&doc);
    let mut history = HistoryScope::new();
    let cs = kernel_changeset(
        "k-rejected",
        vec![
            gallery_create("One"),
            Command::RenameEntity {
                entity_id: StableId::new("ent_missing"),
                old_name: None,
                new_name: "Ghost".to_string(),
            },
        ],
    );
    let err = kernel
        .apply_atomic(&cs, &mut doc, &mut history)
        .unwrap_err();
    assert!(matches!(err, KernelError::Preflight(_)), "got {err:?}");
    assert_eq!(store.counts(), (0, 0), "preflight rejection writes nothing");
    assert!(store.get(GALLERY_TARGET).is_none());
    assert_eq!(doc_json(&doc), before);

    // (c) Apply-phase gallery collision: typed ApplyFailed, the
    // earlier local op is rolled back, the seeded file is intact and
    // no counted write/delete happened (collision precedes the write).
    let store = counting_store();
    store.seed(GALLERY_TARGET, b"{}\n");
    install_store(store.clone());
    let mut doc = doc_with_transform();
    let mut history = HistoryScope::new();
    let cs = kernel_changeset(
        "k-collision",
        vec![
            Command::RenameEntity {
                entity_id: StableId::new("ent_a"),
                old_name: None,
                new_name: "Renamed".to_string(),
            },
            gallery_create("One"),
        ],
    );
    let err = kernel
        .apply_atomic(&cs, &mut doc, &mut history)
        .unwrap_err();
    assert!(
        matches!(
            err,
            KernelError::ApplyFailed { index: 1, ref cause }
                if cause.to_string().contains("already exists with different content")
        ),
        "expected ApplyFailed{{index:1, collision}}, got {err:?}"
    );
    assert_eq!(doc.entities[0].name, "A", "rename rolled back by inverse");
    assert_eq!(store.counts(), (0, 0));
    assert_eq!(store.get(GALLERY_TARGET), Some(b"{}\n".to_vec()));

    // (d) Two gallery creates for one target with different bytes:
    // the second collides at real apply; kernel rollback replays the
    // first op's inverse, so the net store effect is zero (one write
    // compensated by one delete) and the cause stays typed.
    let store = counting_store();
    install_store(store.clone());
    let mut doc = doc_with_transform();
    let mut history = HistoryScope::new();
    let cs = kernel_changeset(
        "k-compensate",
        vec![gallery_create("One"), gallery_create("Two")],
    );
    let err = kernel
        .apply_atomic(&cs, &mut doc, &mut history)
        .unwrap_err();
    assert!(
        matches!(err, KernelError::ApplyFailed { index: 1, .. }),
        "expected ApplyFailed at index 1, got {err:?}"
    );
    assert_eq!(
        store.counts(),
        (1, 1),
        "write compensated by inverse delete"
    );
    assert!(store.get(GALLERY_TARGET).is_none());
}
