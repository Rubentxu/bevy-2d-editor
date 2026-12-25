//! TASK-264: semantic-unit undo/redo of applied ChangeSets.
//!
//! TASK-263 unified recording (one `OperationLog` entry per op tagged
//! with `change_id`, in session, port and store paths) and group
//! undo/redo by consecutive `change_id`. This suite pins the
//! composition semantics on top of that recording — without repeating
//! TASK-263's lifecycle/history cases:
//!
//! - One undo call reverts a whole N-op composition to the exact prior
//!   document and one redo reapplies it, in the session service and
//!   through the `ChangeSetServicePort` (GUI/WASM seam), with a receipt
//!   exposing the unit (`change_id`, `op_count`, both revisions).
//! - Sequential proposals undo as separate units: undoing never jumps
//!   over or erases a later proposal's recorded history.
//! - After a later foreign edit on the same resources (a document
//!   diverged outside the log), group undo/redo refuse typed
//!   (`revision_conflict` / `apply_failed`) and leave both the
//!   document — foreign edit included — and the history untouched:
//!   no partial revert, no silently overwritten foreign edit.
//! - The CLI apply receipt exposes the same semantic unit
//!   (`change_id`, `op_count`) as the SDK `AppliedChangeSet`.
//!
//! Declared NOT_RUN: real browser GUI/WASM execution (the port route
//! exercised here is the exact trait object the bridge calls).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::ChangeSetService;
use editor_application::scene_cli::{ExecResult, execute};
use editor_bevy::operation_log::ProcessorApply;
use editor_application::scene_service::SceneService;
use editor_model::SceneDocument;
use editor_model::command::Command;
use editor_model::document::Entity;
use editor_model::ids::{LocalId, StableId};
use editor_model::pending_change_set::PendingChangeSet;
use editor_model::ports::ChangeSetServicePort;
use editor_model::semantic_selection::{Selection, SemanticRef, document_revision};
use serde_json::{Value, json};

/// Test-only applier for the create/delete/rename subset (same stub
/// pattern as the TASK-248/263 suite; inverses are exact for these).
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

fn rename(id: &str, new_name: &str) -> Command {
    Command::RenameEntity {
        entity_id: StableId::new(id),
        old_name: None,
        new_name: new_name.to_string(),
    }
}

fn create(id: &str, name: &str) -> Command {
    Command::CreateEntity {
        id: StableId::new(id),
        name: name.to_string(),
        components: vec![],
    }
}

/// A guarded proposal stamped from the current hero ref, as in the
/// TASK-248 suite.
fn guarded_proposal(doc: &SceneDocument, id: &str, ops: Vec<Command>) -> PendingChangeSet {
    let hero_ref = SemanticRef::for_entity(doc, StableId::new("hero"));
    PendingChangeSet {
        id: id.to_string(),
        origin: editor_model::transaction::ChangeOrigin::Agent,
        actor: editor_model::Principal::Agent("code-writer".to_string()),
        rationale: "task-264 composition test proposal".to_string(),
        ops: ops
            .iter()
            .map(|c| serde_json::to_value(c).unwrap())
            .collect(),
        submitted_at_ms: 42,
        base_revision: Some(hero_ref.observed_revision.clone()),
        selection: Some(Selection::single(hero_ref)),
    }
}

fn apply_session(service: &ChangeSetService, doc: &mut SceneDocument, cs: &PendingChangeSet) {
    service.propose(doc, None, cs).expect("proposes");
    service
        .apply(doc, None, &cs.id, &StubApply)
        .expect("applies");
}

fn bytes(doc: &SceneDocument) -> Vec<u8> {
    serde_json::to_vec(doc).unwrap()
}

#[test]
fn session_group_undo_redo_as_one_unit_with_receipt() {
    let mut doc = doc_with_hero();
    let original = bytes(&doc);
    let service = ChangeSetService::new();
    let cs = guarded_proposal(
        &doc,
        "cs-comp",
        vec![
            create("npc", "Npc"),
            rename("hero", "Hero2"),
            create("chest", "Chest"),
        ],
    );
    apply_session(&service, &mut doc, &cs);
    let applied_bytes = bytes(&doc);
    let applied_revision = document_revision(&doc);
    assert_ne!(applied_bytes, original);

    // One undo call reverts all three ops to the exact prior document.
    let receipt = service
        .undo_change_set(&mut doc, &StubApply)
        .expect("group undo");
    assert_eq!(receipt.change_id.as_deref(), Some("cs-comp"));
    assert_eq!(
        receipt.op_count, 3,
        "the whole composition reverts as one unit"
    );
    assert_eq!(receipt.base_revision, applied_revision);
    assert_eq!(receipt.new_revision, document_revision(&doc));
    assert_eq!(bytes(&doc), original, "exact prior state restored");
    assert_eq!(bytes(&receipt.document), original);

    // One redo call reapplies the whole composition.
    let receipt = service
        .redo_change_set(&mut doc, &StubApply)
        .expect("group redo");
    assert_eq!(receipt.change_id.as_deref(), Some("cs-comp"));
    assert_eq!(receipt.op_count, 3);
    assert_eq!(receipt.new_revision, applied_revision);
    assert_eq!(bytes(&doc), applied_bytes, "exact applied state restored");

    // The receipt-less compat forms ride the same core: a second
    // undo/redo cycle lands on the same two states.
    service.undo(&mut doc, &StubApply).expect("compat undo");
    assert_eq!(bytes(&doc), original);
    service.redo(&mut doc, &StubApply).expect("compat redo");
    assert_eq!(bytes(&doc), applied_bytes);
    assert_eq!(
        service.history().get_log_size(),
        3,
        "undo/redo add no entries"
    );
}

#[test]
fn port_group_undo_redo_as_one_unit_with_receipt() {
    let mut doc = doc_with_hero();
    let original = bytes(&doc);
    let cs = guarded_proposal(
        &doc,
        "cs-port-comp",
        vec![rename("hero", "PortHero"), create("npc", "Npc")],
    );

    // GUI/WASM seam: the registered trait object applies, undoes and
    // redoes the composition as one unit (TASK-264 port completion).
    let concrete = Arc::new(ChangeSetService::new());
    let port: Arc<dyn ChangeSetServicePort> = concrete.clone();
    port.apply_change_set(&mut doc, None, &cs, &StubApply)
        .expect("port applies");
    let applied_bytes = bytes(&doc);

    let receipt = port
        .undo_change_set(&mut doc, &StubApply)
        .expect("port group undo");
    assert_eq!(receipt.change_id.as_deref(), Some("cs-port-comp"));
    assert_eq!(receipt.op_count, 2);
    assert_eq!(
        bytes(&doc),
        original,
        "port undo restores the exact prior state"
    );

    let receipt = port
        .redo_change_set(&mut doc, &StubApply)
        .expect("port group redo");
    assert_eq!(receipt.change_id.as_deref(), Some("cs-port-comp"));
    assert_eq!(receipt.op_count, 2);
    assert_eq!(
        bytes(&doc),
        applied_bytes,
        "port redo reapplies the whole composition"
    );
    assert_eq!(concrete.history().get_log_size(), 2);
}

#[test]
fn sequential_proposals_undo_as_separate_units_without_erasing_history() {
    let mut doc = doc_with_hero();
    let original = bytes(&doc);
    let service = ChangeSetService::new();

    let cs1 = guarded_proposal(
        &doc,
        "cs-seq-1",
        vec![create("npc", "Npc"), rename("hero", "HeroA")],
    );
    apply_session(&service, &mut doc, &cs1);
    let after_cs1 = bytes(&doc);

    let cs2 = guarded_proposal(&doc, "cs-seq-2", vec![rename("hero", "HeroB")]);
    apply_session(&service, &mut doc, &cs2);
    assert_eq!(doc.entities[0].name, "HeroB");
    assert_eq!(service.history().get_log_size(), 3);

    // First undo reverts cs2 only — one semantic unit — and leaves
    // cs1's entries recorded (foreign history is not erased).
    let receipt = service
        .undo_change_set(&mut doc, &StubApply)
        .expect("undo cs2");
    assert_eq!(receipt.change_id.as_deref(), Some("cs-seq-2"));
    assert_eq!(receipt.op_count, 1);
    assert_eq!(bytes(&doc), after_cs1, "cs1 state intact after cs2 undo");
    assert_eq!(
        service.history().get_log_size(),
        3,
        "undo erases no history"
    );

    // Second undo reverts cs1 as its own unit.
    let receipt = service
        .undo_change_set(&mut doc, &StubApply)
        .expect("undo cs1");
    assert_eq!(receipt.change_id.as_deref(), Some("cs-seq-1"));
    assert_eq!(receipt.op_count, 2);
    assert_eq!(bytes(&doc), original);

    // Redo walks the units back in order, never merging them.
    let receipt = service
        .redo_change_set(&mut doc, &StubApply)
        .expect("redo cs1");
    assert_eq!(receipt.change_id.as_deref(), Some("cs-seq-1"));
    assert_eq!(receipt.op_count, 2);
    assert_eq!(bytes(&doc), after_cs1);
    let receipt = service
        .redo_change_set(&mut doc, &StubApply)
        .expect("redo cs2");
    assert_eq!(receipt.change_id.as_deref(), Some("cs-seq-2"));
    assert_eq!(doc.entities[0].name, "HeroB");
    assert_eq!(service.history().get_log_size(), 3);
}

#[test]
fn diverged_same_resource_edit_refuses_typed_and_preserves_state_and_history() {
    let mut doc = doc_with_hero();
    let service = ChangeSetService::new();
    let cs = guarded_proposal(
        &doc,
        "cs-diverged",
        vec![create("npc", "Npc"), rename("hero", "Hero2")],
    );
    apply_session(&service, &mut doc, &cs);

    // A later foreign edit on the same resource, applied outside the
    // log (the document moved under the recorded group).
    doc.entities[0].name = "Foreign".to_string();
    let diverged = bytes(&doc);
    let history_before = service.history();

    let err = service
        .undo_change_set(&mut doc, &StubApply)
        .expect_err("diverged undo refuses");
    assert_eq!(err.code().as_str(), "revision_conflict");
    assert_eq!(
        bytes(&doc),
        diverged,
        "foreign edit survives the refused undo"
    );
    assert_eq!(
        service.history(),
        history_before,
        "history untouched by the refused undo"
    );

    // Same guard on the redo side: undo cleanly, move the document
    // again, and the redo must refuse without touching anything.
    // (Fresh service: reusing the first half's service would record
    // the same change_id consecutively and merge both applies into
    // one group.)
    let service2 = ChangeSetService::new();
    let mut doc2 = doc_with_hero();
    apply_session(&service2, &mut doc2, &cs);
    service2
        .undo_change_set(&mut doc2, &StubApply)
        .expect("clean undo");
    doc2.entities[0].name = "Foreign2".to_string();
    let diverged2 = bytes(&doc2);
    let history_before2 = service2.history();
    let err = service2
        .redo_change_set(&mut doc2, &StubApply)
        .expect_err("diverged redo refuses");
    assert_eq!(err.code().as_str(), "revision_conflict");
    assert_eq!(
        bytes(&doc2),
        diverged2,
        "foreign edit survives the refused redo"
    );
    assert_eq!(service2.history(), history_before2);
}

#[test]
fn diverged_structural_edit_fails_group_undo_atomically() {
    let mut doc = doc_with_hero();
    let service = ChangeSetService::new();
    let cs = guarded_proposal(
        &doc,
        "cs-structural",
        vec![create("npc", "Npc"), rename("hero", "Hero2")],
    );
    apply_session(&service, &mut doc, &cs);

    // Structural divergence: the created entity disappears outside
    // the log, so the group's second inverse cannot apply. The
    // first inverse (rename back) must NOT stay applied.
    doc.entities.retain(|e| e.id.as_str() != "npc");
    let diverged = bytes(&doc);
    let history_before = service.history();

    let err = service
        .undo_change_set(&mut doc, &StubApply)
        .expect_err("group undo fails");
    assert_eq!(err.code().as_str(), "apply_failed");
    assert_eq!(
        err.error_object()["index"],
        json!(1),
        "second trial step is the failing one"
    );
    assert_eq!(
        doc.entities[0].name, "Hero2",
        "no partial revert: rename not left undone"
    );
    assert_eq!(
        bytes(&doc),
        diverged,
        "document exactly as before the refused undo"
    );
    assert_eq!(
        service.history(),
        history_before,
        "cursor and entries untouched"
    );
}

#[test]
fn empty_history_undo_redo_fail_typed_and_touch_nothing() {
    let mut doc = doc_with_hero();
    let before = bytes(&doc);
    let service = ChangeSetService::new();
    let err = service
        .undo_change_set(&mut doc, &StubApply)
        .expect_err("nothing to undo");
    assert_eq!(err.code().as_str(), "invalid_input");
    let err = service
        .redo_change_set(&mut doc, &StubApply)
        .expect_err("nothing to redo");
    assert_eq!(err.code().as_str(), "invalid_input");
    assert_eq!(bytes(&doc), before);
    assert_eq!(service.history().get_log_size(), 0);
}

// ── CLI receipt parity (TASK-264 §3) ───────────────────────────────────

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
            "bevy2d-changeset-undo-{tag}-{}-{n}-{nanos}",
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

const SCENE: &str = "scenes/main.scene.json";

fn ok(args: &[&str]) -> Value {
    let out: ExecResult = execute(args.iter().map(|s| s.to_string()).collect(), ProcessorApply);
    assert_eq!(
        out.exit_code, 0,
        "expected success for {args:?}, stderr: {}",
        out.stderr
    );
    serde_json::from_str(&out.stdout).expect("stdout is JSON")
}

#[test]
fn cli_apply_receipt_exposes_change_id_and_op_count() {
    let dir = TempDir::new("cli-receipt");
    let service = SceneService::open_project(dir.path()).expect("open project");
    let created = service.create(SCENE, "main", None).expect("create scene");
    let doc = doc_with_hero();
    service
        .save(SCENE, &doc, Some(&created.revision))
        .expect("save scene");
    let (_, parsed) = service.open(SCENE).expect("reopen scene");

    let cs = guarded_proposal(
        &parsed,
        "cs-cli-unit",
        vec![create("npc", "Npc"), rename("hero", "Hero2")],
    );
    let cs_json = serde_json::to_string(&cs).expect("proposal serializes");
    let envelope = ok(&[
        "change-set-apply",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--change-set",
        &cs_json,
    ]);
    // The CLI receipt exposes the same semantic unit as the SDK
    // `AppliedChangeSet` (change_id + op count), plus the recorded
    // history size TASK-263 already proved.
    assert_eq!(envelope["command"], "change-set-apply");
    assert_eq!(envelope["change_id"], json!("cs-cli-unit"));
    assert_eq!(envelope["op_count"], json!(2));
    assert_eq!(envelope["recorded_history_entries"], json!(2));
}
