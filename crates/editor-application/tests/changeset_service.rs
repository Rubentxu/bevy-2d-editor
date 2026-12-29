//! TASK-248 (AC1/AC2): transactional ChangeSet proposals across surfaces.
//!
//! - In-process lifecycle: propose → inspect → preview (discardable) →
//!   reject (original untouched, nothing published) → propose again →
//!   atomic apply → undo/redo, with the base revision taken from the
//!   selection the proposal was built against.
//! - A document that moved since proposing conflicts typed on preview
//!   and apply; conflict/permission/apply failures preserve the
//!   document (and, store-backed, the stored bytes) exactly.
//! - Store-backed SDK + CLI: `change-set-preview` writes nothing,
//!   `change-set-apply` is atomic under both CAS stages, a stale
//!   re-apply exits 4 with `revision_conflict`, and
//!   `change-set-reject` proves the stored revision unchanged.
//! - The registered port (the GUI bridge's seam) previews/applies the
//!   identical proposal to the identical result as the SDK route.
//!
//! Declared NOT_RUN: real browser GUI/WASM execution and the MCP stdio
//! binary (the port route exercised here is the exact trait object the
//! bridge calls; browser execution was likewise NOT_RUN for TASK-247).
//! The in-process lifecycle uses a test-only applier stub for the
//! create/delete/rename subset (the `operation_log` test pattern); the
//! store-backed routes run the production Bevy processor.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::scene_cli::{ExecResult, execute};
use editor_application::scene_service::SceneService;
use editor_application::{ChangeSetService, ChangeSetStoreError};
use editor_bevy::operation_log::ProcessorApply;
use editor_model::SceneDocument;
use editor_model::command::Command;
use editor_model::document::Entity;
use editor_model::ids::{LocalId, StableId};
use editor_model::pending_change_set::{PendingChangeSet, ProposalError};
use editor_model::ports::{
    ChangeSetServicePort, register_change_set_service, with_change_set_service,
};
use editor_model::semantic_selection::{Selection, SemanticRef, document_revision};
use serde_json::{Value, json};

/// Test-only applier for the create/delete/rename subset (in-process
/// lifecycle only; store-backed routes use the production processor).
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
            "bevy2d-changeset-{tag}-{}-{n}-{nanos}",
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

fn run(args: &[&str]) -> ExecResult {
    execute(args.iter().map(|s| s.to_string()).collect(), ProcessorApply)
}

fn ok(args: &[&str]) -> Value {
    let out = run(args);
    assert_eq!(
        out.exit_code, 0,
        "expected success for {args:?}, stderr: {}",
        out.stderr
    );
    serde_json::from_str(&out.stdout).expect("stdout is JSON")
}

fn err(args: &[&str]) -> (i32, Value) {
    let out = run(args);
    assert_ne!(out.exit_code, 0, "expected failure for {args:?}");
    assert!(out.stdout.is_empty(), "failure writes nothing to stdout");
    let envelope: Value = serde_json::from_str(&out.stderr).expect("stderr is JSON");
    assert_eq!(envelope["ok"], json!(false));
    (out.exit_code, envelope)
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

/// A guarded proposal: base revision and selection both stamped from
/// the observed hero ref (TASK-247), ops typed.
fn guarded_proposal(doc: &SceneDocument, id: &str, ops: Vec<Command>) -> PendingChangeSet {
    let hero_ref = SemanticRef::for_entity(doc, StableId::new("hero"));
    PendingChangeSet {
        id: id.to_string(),
        origin: editor_model::transaction::ChangeOrigin::Agent,
        actor: editor_model::Principal::Agent("code-writer".to_string()),
        rationale: "task-248 test proposal".to_string(),
        ops: ops
            .iter()
            .map(|c| serde_json::to_value(c).unwrap())
            .collect(),
        submitted_at_ms: 42,
        base_revision: Some(hero_ref.observed_revision.clone()),
        selection: Some(Selection::single(hero_ref)),
    }
}

fn project_with_scene(dir: &Path) -> (SceneService, SceneDocument) {
    let service = SceneService::open_project(dir).expect("open project");
    let created = service.create(SCENE, "main", None).expect("create scene");
    let doc = doc_with_hero();
    service
        .save(SCENE, &doc, Some(&created.revision))
        .expect("save scene");
    let (_, parsed) = service.open(SCENE).expect("reopen scene");
    (service, parsed)
}

#[test]
fn lifecycle_propose_inspect_preview_reject_apply_undo_redo() {
    let mut doc = doc_with_hero();
    let service = ChangeSetService::new();
    let cs = guarded_proposal(
        &doc,
        "cs-life",
        vec![create("npc", "Npc"), rename("hero", "Hero2")],
    );
    let original_bytes = serde_json::to_vec(&doc).unwrap();

    // Propose + inspect: stored, document untouched.
    let summary = service.propose(&doc, None, &cs).expect("proposes");
    assert_eq!(summary.op_count, 2);
    assert_eq!(
        summary.base_revision.as_deref(),
        Some(document_revision(&doc).as_str())
    );
    assert_eq!(service.inspect("cs-life").expect("pending").ops.len(), 2);
    assert_eq!(serde_json::to_vec(&doc).unwrap(), original_bytes);

    // Duplicate id is typed.
    let dup = service.propose(&doc, None, &cs).expect_err("duplicate");
    assert_eq!(dup.code().as_str(), "duplicate_change_set");

    // Preview: inspectable diff, original untouched.
    let preview = service
        .preview(&doc, None, "cs-life", &StubApply)
        .expect("previews");
    assert_eq!(preview.diff.added_entities, vec![StableId::new("npc")]);
    assert_eq!(preview.diff.modified_entities, vec![StableId::new("hero")]);
    assert_eq!(
        serde_json::to_vec(&doc).unwrap(),
        original_bytes,
        "discardable preview"
    );

    // Reject: proposal gone, document byte-identical (nothing applied
    // or published by the rejection).
    assert!(service.reject("cs-life"));
    assert!(
        !service.reject("cs-life"),
        "second reject reports nothing pending"
    );
    assert!(service.inspect("cs-life").is_none());
    assert_eq!(serde_json::to_vec(&doc).unwrap(), original_bytes);

    // Re-propose the same id and apply atomically.
    service.propose(&doc, None, &cs).expect("re-proposes");
    let applied = service
        .apply(&mut doc, None, "cs-life", &StubApply)
        .expect("applies");
    assert_eq!(applied.ops.len(), 2);
    assert_eq!(applied.new_revision, document_revision(&doc));
    assert!(
        service.inspect("cs-life").is_none(),
        "applied proposal leaves the book"
    );
    assert_eq!(doc.entities.len(), 2);
    assert_eq!(doc.entities[0].name, "Hero2");

    // The applied proposal is recorded in the log (TASK-263).
    let history = service.history();
    assert_eq!(history.get_log_size(), 2);
    assert!(
        history
            .get_log()
            .iter()
            .all(|e| e.change_id.as_deref() == Some("cs-life"))
    );

    // Undo/redo span the whole proposal (TASK-263): one undo reverts
    // both ops (rename, then create), one redo reapplies both.
    service.undo(&mut doc, &StubApply).expect("undo proposal");
    assert_eq!(serde_json::to_vec(&doc).unwrap(), original_bytes);
    service.redo(&mut doc, &StubApply).expect("redo proposal");
    assert_eq!(doc.entities.len(), 2);
    assert_eq!(doc.entities[0].name, "Hero2");
    assert_eq!(
        service.history().get_log_size(),
        2,
        "undo/redo add no entries"
    );
}

#[test]
fn moved_document_conflicts_on_preview_and_apply_and_preserves_state() {
    let mut doc = doc_with_hero();
    let service = ChangeSetService::new();
    let cs = guarded_proposal(&doc, "cs-stale", vec![rename("hero", "StaleWrite")]);
    service.propose(&doc, None, &cs).expect("proposes");

    // Another writer moves the document after proposing.
    doc.entities[0].name = "MovedByOther".to_string();
    let moved_bytes = serde_json::to_vec(&doc).unwrap();

    let err = service
        .preview(&doc, None, "cs-stale", &StubApply)
        .expect_err("stale preview");
    assert_eq!(err.code().as_str(), "revision_conflict");
    let err = service
        .apply(&mut doc, None, "cs-stale", &StubApply)
        .expect_err("stale apply");
    assert_eq!(err.code().as_str(), "revision_conflict");
    assert_eq!(
        err.error_object()["expected_revision"],
        cs.base_revision.as_ref().unwrap().as_str()
    );
    assert_eq!(
        serde_json::to_vec(&doc).unwrap(),
        moved_bytes,
        "conflict applies nothing"
    );
    assert!(
        service.inspect("cs-stale").is_some(),
        "conflicted proposal stays inspectable"
    );
}

#[test]
fn mid_apply_failure_is_atomic_and_keeps_proposal_pending() {
    let mut doc = doc_with_hero();
    let service = ChangeSetService::new();
    let cs = guarded_proposal(
        &doc,
        "cs-atomic",
        vec![create("npc", "Npc"), rename("ghost", "Nope")],
    );
    service.propose(&doc, None, &cs).expect("proposes");
    let before = serde_json::to_vec(&doc).unwrap();
    let err = service
        .apply(&mut doc, None, "cs-atomic", &StubApply)
        .expect_err("fails at op 1");
    assert_eq!(err.code().as_str(), "apply_failed");
    assert_eq!(err.error_object()["index"], 1);
    assert_eq!(
        serde_json::to_vec(&doc).unwrap(),
        before,
        "no partial op survives"
    );
    assert!(service.inspect("cs-atomic").is_some());
    assert_eq!(
        service.history().get_log_size(),
        0,
        "failed apply records nothing (TASK-263)"
    );
}

#[test]
fn permissions_are_checked_at_apply_and_shape_at_propose() {
    use editor_model::ports::{ExtensionRegistryPort, ImporterRegistryPort};
    use std::sync::Mutex as StdMutex;
    let mut doc = doc_with_hero();
    // TASK-278: registries are constructor-injected; an empty extension
    // registry denies the unknown plugin below.
    let service = ChangeSetService::new_with_registries(
        Arc::new(StdMutex::new(
            editor_application::extension::ExtensionRegistry::empty(),
        )),
        Arc::new(StdMutex::new(
            editor_application::importer_registry::ImporterRegistry::empty(),
        )),
    );

    // Shape: a Human origin carrying an extension actor never proposes.
    let mut bad = guarded_proposal(&doc, "cs-shape", vec![rename("hero", "X")]);
    bad.origin = editor_model::transaction::ChangeOrigin::Human;
    bad.actor =
        editor_model::Principal::parse_or_unknown("extension:builtin.logic-bricks.controllers");
    let err = service
        .propose(&doc, None, &bad)
        .expect_err("shape mismatch");
    assert_eq!(err.code().as_str(), "invalid_actor");
    assert!(service.inspect("cs-shape").is_none());

    // Permission: unknown extension is denied at apply; doc + book intact.
    let _ = &service;
    let mut plugin = guarded_proposal(&doc, "cs-plugin", vec![rename("hero", "Plug")]);
    plugin.origin = editor_model::transaction::ChangeOrigin::Plugin;
    plugin.actor = editor_model::Principal::parse_or_unknown("extension:com.unknown.extension");
    service
        .propose(&doc, None, &plugin)
        .expect("shape ok, proposes");
    let before = serde_json::to_vec(&doc).unwrap();
    let err = service
        .apply(&mut doc, None, "cs-plugin", &StubApply)
        .expect_err("denied");
    assert_eq!(err.code().as_str(), "permission_denied");
    assert_eq!(err.error_object()["extension"], "com.unknown.extension");
    assert_eq!(serde_json::to_vec(&doc).unwrap(), before);
    assert!(
        service.inspect("cs-plugin").is_some(),
        "denied proposal stays pending"
    );

    // Registered builtin with Commands standing applies (a service wired
    // with the builtin registries by constructor, TASK-278).
    let builtins_service = ChangeSetService::new_with_registries(
        Arc::new(StdMutex::new(
            editor_application::extension::ExtensionRegistry::with_builtins(),
        )) as Arc<StdMutex<dyn ExtensionRegistryPort>>,
        Arc::new(StdMutex::new(
            editor_application::importer_registry::ImporterRegistry::with_builtins(),
        )) as Arc<StdMutex<dyn ImporterRegistryPort>>,
    );
    let mut allowed = guarded_proposal(&doc, "cs-plugin-ok", vec![rename("hero", "PlugOk")]);
    allowed.origin = editor_model::transaction::ChangeOrigin::Plugin;
    allowed.actor =
        editor_model::Principal::parse_or_unknown("extension:builtin.logic-bricks.controllers");
    builtins_service
        .propose(&doc, None, &allowed)
        .expect("proposes");
    builtins_service
        .apply(&mut doc, None, "cs-plugin-ok", &StubApply)
        .expect("builtin applies");
    assert_eq!(doc.entities[0].name, "PlugOk");
}

#[test]
fn store_backed_preview_apply_reject_are_atomic_and_cli_parity() {
    let dir = TempDir::new("store");
    let (service, doc) = project_with_scene(dir.path());
    let scene_file = dir.path().join(SCENE);
    let cs = guarded_proposal(
        &doc,
        "cs-store",
        vec![create("npc", "Npc"), rename("hero", "Hero2")],
    );
    let cs_json = serde_json::to_string(&cs).expect("proposal serializes");

    // SDK preview: writes nothing.
    let bytes_before = std::fs::read(&scene_file).expect("bytes before");
    let preview = service
        .preview_change_set_at(SCENE, &cs, &ProcessorApply)
        .expect("sdk preview");
    assert_eq!(preview.diff.added_entities, vec![StableId::new("npc")]);
    assert_eq!(preview.base_revision, document_revision(&doc));
    assert_eq!(
        std::fs::read(&scene_file).expect("bytes after preview"),
        bytes_before
    );

    // CLI preview: same diff shape, still nothing written.
    let envelope = ok(&[
        "change-set-preview",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--change-set",
        &cs_json,
    ]);
    assert_eq!(envelope["command"], "change-set-preview");
    assert_eq!(envelope["diff"]["added_entities"], json!(["npc"]));
    assert_eq!(envelope["diff"]["modified_entities"], json!(["hero"]));
    assert_eq!(
        std::fs::read(&scene_file).expect("bytes after cli preview"),
        bytes_before
    );

    // CLI reject: receipt revision equals the stored revision; bytes unchanged.
    let envelope = ok(&[
        "change-set-reject",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--change-set",
        &cs_json,
    ]);
    assert_eq!(envelope["rejected"], json!(true));
    assert_eq!(
        envelope["revision"],
        service.get(SCENE).expect("info").revision
    );
    assert_eq!(
        std::fs::read(&scene_file).expect("bytes after reject"),
        bytes_before
    );

    // SDK apply: stored scene gains both ops atomically.
    let (info, applied) = service
        .apply_change_set_at(SCENE, &cs, &ProcessorApply)
        .expect("sdk apply");
    assert_eq!(applied.ops.len(), 2);
    let (_, stored) = service.open(SCENE).expect("reopen after apply");
    assert_eq!(stored.entities.len(), 2);
    assert_eq!(stored.entities[0].name, "Hero2");
    assert_eq!(stored.entities[1].id, StableId::new("npc"));
    assert_eq!(
        info.revision,
        service.get(SCENE).expect("info after").revision
    );

    // Re-applying the same (now stale) proposal conflicts typed and
    // writes nothing — on SDK and CLI (exit 4) alike.
    let bytes_after = std::fs::read(&scene_file).expect("bytes after apply");
    let sdk_err = service
        .apply_change_set_at(SCENE, &cs, &ProcessorApply)
        .expect_err("stale re-apply");
    assert_eq!(sdk_err.code().as_str(), "revision_conflict");
    assert_eq!(
        std::fs::read(&scene_file).expect("bytes after stale"),
        bytes_after
    );
    let (code, envelope) = err(&[
        "change-set-apply",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--change-set",
        &cs_json,
    ]);
    assert_eq!(code, 4);
    assert_eq!(envelope["error"]["code"], "revision_conflict");
    assert_eq!(
        std::fs::read(&scene_file).expect("bytes after cli stale"),
        bytes_after
    );
}

#[test]
fn gui_port_and_sdk_apply_the_same_proposal_to_the_same_document() {
    let dir = TempDir::new("parity");
    let (service, doc) = project_with_scene(dir.path());
    let cs = guarded_proposal(&doc, "cs-parity", vec![rename("hero", "Parity")]);

    // GUI route: registered port trait object over an in-memory doc.
    let concrete = Arc::new(ChangeSetService::new());
    let port: Arc<dyn ChangeSetServicePort> = concrete.clone();
    register_change_set_service(port);
    let gui = with_change_set_service().expect("port registered");
    gui.propose(&doc, None, &cs).expect("port proposes");
    let mut gui_doc = doc.clone();
    // The bridge supplies the production processor; the stub stands in
    // for it here (store-backed route below runs the real one and must
    // land on the identical document).
    let gui_applied = gui
        .apply_change_set(&mut gui_doc, None, &cs, &StubApply)
        .expect("port applies");

    // SDK route: store-backed atomic apply with the real processor.
    let (_, sdk_applied) = service
        .apply_change_set_at(SCENE, &cs, &ProcessorApply)
        .expect("sdk applies");
    let (_, stored) = service.open(SCENE).expect("reopen");
    assert_eq!(gui_applied.new_revision, sdk_applied.new_revision);
    assert_eq!(gui_applied.diff, sdk_applied.diff);
    assert_eq!(
        serde_json::to_vec(&gui_doc).unwrap(),
        serde_json::to_vec(&stored).unwrap()
    );

    // TASK-263: both paths recorded the proposal in history.
    let port_history = concrete.history();
    let store_history = service.change_set_history();
    assert_eq!(port_history.get_log_size(), 1);
    assert_eq!(store_history.get_log_size(), 1);
    assert_eq!(
        port_history.get_log()[0].change_id.as_deref(),
        Some("cs-parity")
    );
    assert_eq!(
        store_history.get_log()[0].change_id.as_deref(),
        Some("cs-parity")
    );
    assert_eq!(
        port_history.get_log()[0].forward,
        store_history.get_log()[0].forward
    );
    // Inverses differ by applier (stub vs real processor), so only the
    // recording shape — not the inverse payload — is compared here.
}

#[test]
fn session_and_port_record_identical_history() {
    let doc = doc_with_hero();
    let cs = guarded_proposal(
        &doc,
        "cs-hist",
        vec![create("npc", "Npc"), rename("hero", "Hero2")],
    );

    // Session path: book + inherent apply.
    let session = ChangeSetService::new();
    session.propose(&doc, None, &cs).expect("session proposes");
    let mut session_doc = doc.clone();
    session
        .apply(&mut session_doc, None, "cs-hist", &StubApply)
        .expect("session applies");

    // Port path: stateless over the explicit proposal (the GUI seam).
    // The Arc keeps a concrete handle for history inspection.
    let shared = Arc::new(ChangeSetService::new());
    let port_handle: Arc<dyn ChangeSetServicePort> = shared.clone();
    let mut port_doc = doc.clone();
    port_handle
        .apply_change_set(&mut port_doc, None, &cs, &StubApply)
        .expect("port applies");

    assert_eq!(
        serde_json::to_vec(&session_doc).unwrap(),
        serde_json::to_vec(&port_doc).unwrap()
    );
    assert_eq!(
        session.history(),
        shared.history(),
        "identical recorded history"
    );
    let entries = session.history();
    assert_eq!(entries.get_log_size(), 2);
    for entry in entries.get_log() {
        assert_eq!(entry.change_id.as_deref(), Some("cs-hist"));
        assert_eq!(
            entry.origin,
            Some(editor_model::transaction::ChangeOrigin::Agent)
        );
        assert_eq!(
            entry.actor,
            Some(editor_model::Principal::Agent("code-writer".to_string()))
        );
        assert_eq!(entry.metadata.timestamp, 42);
    }

    // A failing port apply records nothing.
    let failing = ChangeSetService::new();
    let bad = guarded_proposal(&doc, "cs-hist-bad", vec![rename("ghost", "Nope")]);
    let mut bad_doc = doc.clone();
    let err = failing
        .apply_change_set(&mut bad_doc, None, &bad, &StubApply)
        .expect_err("fails");
    assert_eq!(err.code().as_str(), "apply_failed");
    assert_eq!(failing.history().get_log_size(), 0);
}

#[test]
fn store_apply_records_history_preview_and_reject_never_do() {
    let dir = TempDir::new("hist");
    let (service, doc) = project_with_scene(dir.path());
    let scene_file = dir.path().join(SCENE);
    let bytes_before = std::fs::read(&scene_file).expect("bytes before");
    assert_eq!(service.change_set_history().get_log_size(), 0);

    let cs = guarded_proposal(
        &doc,
        "cs-store-hist",
        vec![create("npc", "Npc"), rename("hero", "Hero2")],
    );

    // Preview and reject: no history, no writes.
    service
        .preview_change_set_at(SCENE, &cs, &ProcessorApply)
        .expect("sdk preview");
    service
        .reject_change_set_at(SCENE, &cs)
        .expect("sdk reject");
    assert_eq!(
        service.change_set_history().get_log_size(),
        0,
        "preview/reject record nothing"
    );
    assert_eq!(
        std::fs::read(&scene_file).expect("bytes after preview/reject"),
        bytes_before
    );

    // A failing apply records nothing and writes nothing.
    let bad = guarded_proposal(&doc, "cs-store-bad", vec![rename("ghost", "Nope")]);
    let err = service
        .apply_change_set_at(SCENE, &bad, &ProcessorApply)
        .expect_err("failing apply");
    assert_eq!(err.code().as_str(), "apply_failed");
    assert_eq!(service.change_set_history().get_log_size(), 0);
    assert_eq!(
        std::fs::read(&scene_file).expect("bytes after failing apply"),
        bytes_before
    );

    // Successful apply: recorded exactly once, only after the save.
    let (_, applied) = service
        .apply_change_set_at(SCENE, &cs, &ProcessorApply)
        .expect("sdk apply");
    let history = service.change_set_history();
    assert_eq!(history.get_log_size(), applied.ops.len());
    for entry in history.get_log() {
        assert_eq!(entry.change_id.as_deref(), Some("cs-store-hist"));
        assert_eq!(
            entry.origin,
            Some(editor_model::transaction::ChangeOrigin::Agent)
        );
        assert_eq!(
            entry.actor,
            Some(editor_model::Principal::Agent("code-writer".to_string()))
        );
    }

    // A stale re-apply conflicts and records nothing further.
    let err = service
        .apply_change_set_at(SCENE, &cs, &ProcessorApply)
        .expect_err("stale re-apply");
    assert_eq!(err.code().as_str(), "revision_conflict");
    assert_eq!(service.change_set_history().get_log_size(), 2);

    // CLI apply receipt proves the recording on the CLI surface too.
    let dir2 = TempDir::new("hist-cli");
    let (cli_service, doc2) = project_with_scene(dir2.path());
    let _ = cli_service;
    let cs2 = guarded_proposal(&doc2, "cs-cli-hist", vec![rename("hero", "CliHero")]);
    let cs2_json = serde_json::to_string(&cs2).expect("proposal serializes");
    let envelope = ok(&[
        "change-set-apply",
        "--project-dir",
        dir2.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--change-set",
        &cs2_json,
    ]);
    assert_eq!(envelope["recorded_history_entries"], json!(1));
}

#[test]
fn unguarded_proposal_preview_and_apply_conflict_identically_everywhere() {
    let dir = TempDir::new("unguarded");
    let (service, doc) = project_with_scene(dir.path());
    let mut cs = guarded_proposal(&doc, "cs-unguarded", vec![rename("hero", "X")]);
    cs.base_revision = None;
    cs.selection = None;

    // Port: preview and apply refuse with the same code.
    let concrete = ChangeSetService::new();
    let port: Arc<dyn ChangeSetServicePort> = Arc::new(concrete);
    let preview_err = port
        .preview_change_set(&doc, None, &cs, &StubApply)
        .expect_err("port preview");
    assert_eq!(preview_err.code().as_str(), "invalid_input");
    let mut port_doc = doc.clone();
    let apply_err = port
        .apply_change_set(&mut port_doc, None, &cs, &StubApply)
        .expect_err("port apply");
    assert_eq!(apply_err.code().as_str(), "invalid_input");

    // Store/SDK preview: same code.
    let sdk_err = service
        .preview_change_set_at(SCENE, &cs, &ProcessorApply)
        .expect_err("sdk preview");
    assert_eq!(sdk_err.code().as_str(), "invalid_input");

    // CLI preview: same code in the error envelope.
    let cs_json = serde_json::to_string(&cs).expect("proposal serializes");
    let (_, envelope) = err(&[
        "change-set-preview",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--change-set",
        &cs_json,
    ]);
    assert_eq!(envelope["error"]["code"], "invalid_input");
}

/// TASK-418: filesystem gallery applier with a concurrent-writer
/// hook. Gallery ops write/remove real files under the project dir
/// (the simplified store semantics the test needs); document ops
/// delegate to the production processor. The first rename
/// overwrites the stored scene mid-apply, simulating a writer that
/// wins the CAS race after `apply_change_set_at` read the scene —
/// so the guarded save must refuse, and the gallery file the
/// verified apply already materialized must be rolled back.
struct GallerySaveRaceApply {
    project_dir: PathBuf,
    scene_file: PathBuf,
    writer_bytes: Vec<u8>,
    raced: AtomicBool,
}

impl editor_model::operation_log::ApplyCommandFn for GallerySaveRaceApply {
    fn apply(
        &self,
        doc: &mut SceneDocument,
        cmd: &Command,
    ) -> Result<Command, editor_model::command::CommandError> {
        use editor_model::command::CommandError;
        match cmd {
            Command::CreateGallerySceneFile {
                entry_id,
                target_path,
                document,
            } => {
                let file = self.project_dir.join(target_path);
                if let Some(parent) = file.parent() {
                    std::fs::create_dir_all(parent).expect("gallery parent creates");
                }
                std::fs::write(&file, serde_json::to_vec(document).unwrap())
                    .map_err(|e| CommandError::Other(format!("gallery write: {e}")))?;
                Ok(Command::RemoveGallerySceneFile {
                    entry_id: entry_id.clone(),
                    target_path: target_path.clone(),
                    document: document.clone(),
                })
            }
            Command::RemoveGallerySceneFile {
                entry_id,
                target_path,
                document,
            } => {
                let file = self.project_dir.join(target_path);
                if file.exists() {
                    std::fs::remove_file(&file)
                        .map_err(|e| CommandError::Other(format!("gallery remove: {e}")))?;
                }
                Ok(Command::CreateGallerySceneFile {
                    entry_id: entry_id.clone(),
                    target_path: target_path.clone(),
                    document: document.clone(),
                })
            }
            Command::RenameEntity { .. } => {
                if !self.raced.swap(true, Ordering::SeqCst) {
                    std::fs::write(&self.scene_file, &self.writer_bytes)
                        .expect("concurrent writer lands mid-apply");
                }
                ProcessorApply.apply(doc, cmd)
            }
            _ => ProcessorApply.apply(doc, cmd),
        }
    }
}

#[test]
fn store_apply_gallery_rolls_back_when_guarded_save_loses_cas() {
    let dir = TempDir::new("save-race");
    let (service, doc) = project_with_scene(dir.path());
    let scene_file = dir.path().join(SCENE);
    let gallery_file = dir.path().join("scenes/from-gallery.scene.json");

    let gallery_doc = SceneDocument {
        scene_id: "from-gallery".to_string(),
        name: "From Gallery".to_string(),
        ..Default::default()
    };
    let create_gallery = Command::CreateGallerySceneFile {
        entry_id: "gallery.from-gallery".to_string(),
        target_path: "scenes/from-gallery.scene.json".to_string(),
        document: gallery_doc,
    };
    let cs = guarded_proposal(
        &doc,
        "cs-save-race",
        vec![create_gallery, rename("hero", "Hero2")],
    );

    // The concurrent winner: same scene, another rename.
    let mut winner = doc.clone();
    winner.entities[0].name = "Winner".to_string();
    let writer_bytes = serde_json::to_vec(&winner).unwrap();

    let applier = GallerySaveRaceApply {
        project_dir: dir.path().to_path_buf(),
        scene_file: scene_file.clone(),
        writer_bytes: writer_bytes.clone(),
        raced: AtomicBool::new(false),
    };
    let err = service
        .apply_change_set_at(SCENE, &cs, &applier)
        .expect_err("guarded save must lose the CAS race");
    assert_eq!(
        err.code().as_str(),
        "revision_conflict",
        "the save error is preserved verbatim: {err:?}"
    );
    assert!(
        !gallery_file.exists(),
        "materialized gallery file rolled back when the save refused"
    );
    assert_eq!(
        std::fs::read(&scene_file).expect("scene after race"),
        writer_bytes,
        "the winner's bytes are kept"
    );
    assert_eq!(
        service.change_set_history().get_log_size(),
        0,
        "a refused save records no history"
    );
}

/// TASK-421: same CAS race as above, but the post-save gallery
/// rollback itself fails (second gallery call). The refusal must
/// be the typed `RecoveryRequired` — same `apply_failed` wire code
/// and verbatim message, plus structured divergent diagnosis —
/// while scene bytes and history stay exactly as the winner left
/// them and the divergent gallery file remains for manual recovery.
struct GallerySaveRaceFlakyApply {
    project_dir: PathBuf,
    scene_file: PathBuf,
    writer_bytes: Vec<u8>,
    raced: AtomicBool,
    gallery_calls: AtomicUsize,
}

impl editor_model::operation_log::ApplyCommandFn for GallerySaveRaceFlakyApply {
    fn apply(
        &self,
        doc: &mut SceneDocument,
        cmd: &Command,
    ) -> Result<Command, editor_model::command::CommandError> {
        use editor_model::command::CommandError;
        match cmd {
            Command::CreateGallerySceneFile { .. } | Command::RemoveGallerySceneFile { .. } => {
                // Gallery call 1 = materialization (ok); call 2 =
                // the CAS-refusal rollback (injected failure).
                let n = self.gallery_calls.fetch_add(1, Ordering::SeqCst) + 1;
                if n == 2 {
                    return Err(CommandError::Other(
                        "injected gallery rollback failure".to_string(),
                    ));
                }
                let (target_path, document, create) = match cmd {
                    Command::CreateGallerySceneFile {
                        target_path,
                        document,
                        ..
                    } => (target_path, document, true),
                    Command::RemoveGallerySceneFile {
                        target_path,
                        document,
                        ..
                    } => (target_path, document, false),
                    _ => unreachable!(),
                };
                let file = self.project_dir.join(target_path);
                if create {
                    if let Some(parent) = file.parent() {
                        std::fs::create_dir_all(parent).expect("gallery parent creates");
                    }
                    std::fs::write(&file, serde_json::to_vec(document).unwrap())
                        .map_err(|e| CommandError::Other(format!("gallery write: {e}")))?;
                } else if file.exists() {
                    std::fs::remove_file(&file)
                        .map_err(|e| CommandError::Other(format!("gallery remove: {e}")))?;
                }
                Ok(if create {
                    Command::RemoveGallerySceneFile {
                        entry_id: "gallery.from-gallery".to_string(),
                        target_path: target_path.clone(),
                        document: document.clone(),
                    }
                } else {
                    Command::CreateGallerySceneFile {
                        entry_id: "gallery.from-gallery".to_string(),
                        target_path: target_path.clone(),
                        document: document.clone(),
                    }
                })
            }
            Command::RenameEntity { .. } => {
                if !self.raced.swap(true, Ordering::SeqCst) {
                    std::fs::write(&self.scene_file, &self.writer_bytes)
                        .expect("concurrent writer lands mid-apply");
                }
                ProcessorApply.apply(doc, cmd)
            }
            _ => ProcessorApply.apply(doc, cmd),
        }
    }
}

#[test]
fn store_apply_gallery_rollback_failure_after_cas_loss_is_typed_recovery() {
    let dir = TempDir::new("save-race-recovery");
    let (service, doc) = project_with_scene(dir.path());
    let scene_file = dir.path().join(SCENE);
    let gallery_file = dir.path().join("scenes/from-gallery.scene.json");

    let gallery_doc = SceneDocument {
        scene_id: "from-gallery".to_string(),
        name: "From Gallery".to_string(),
        ..Default::default()
    };
    let create_gallery = Command::CreateGallerySceneFile {
        entry_id: "gallery.from-gallery".to_string(),
        target_path: "scenes/from-gallery.scene.json".to_string(),
        document: gallery_doc,
    };
    let cs = guarded_proposal(
        &doc,
        "cs-save-race-recovery",
        vec![create_gallery, rename("hero", "Hero2")],
    );

    let mut winner = doc.clone();
    winner.entities[0].name = "Winner".to_string();
    let writer_bytes = serde_json::to_vec(&winner).unwrap();

    let applier = GallerySaveRaceFlakyApply {
        project_dir: dir.path().to_path_buf(),
        scene_file: scene_file.clone(),
        writer_bytes: writer_bytes.clone(),
        raced: AtomicBool::new(false),
        gallery_calls: AtomicUsize::new(0),
    };
    let err = service
        .apply_change_set_at(SCENE, &cs, &applier)
        .expect_err("guarded save loses and rollback fails");
    match &err {
        ChangeSetStoreError::Proposal(ProposalError::RecoveryRequired {
            index,
            message,
            cause,
            divergent,
        }) => {
            assert_eq!(*index, 0, "proposal index of the divergent gallery op");
            assert!(message.contains("RECOVERY REQUIRED"), "{message}");
            assert!(
                message.contains("'scenes/from-gallery.scene.json' (op 0)"),
                "{message}"
            );
            assert!(!cause.is_empty(), "structured cause present");
            assert_eq!(divergent.len(), 1);
            assert_eq!(divergent[0].index, 0);
            assert_eq!(divergent[0].target_path, "scenes/from-gallery.scene.json");
            assert_eq!(divergent[0].error, "injected gallery rollback failure");
        }
        other => panic!("expected typed RecoveryRequired, got {other:?}"),
    }
    assert_eq!(err.code().as_str(), "apply_failed");
    let obj = err.error_object();
    assert_eq!(obj["recovery_required"], true);
    assert_eq!(
        obj["divergent_resources"][0]["target_path"],
        "scenes/from-gallery.scene.json"
    );
    assert!(
        gallery_file.exists(),
        "divergent file stays for manual recovery"
    );
    assert_eq!(
        std::fs::read(&scene_file).expect("scene after race"),
        writer_bytes,
        "the winner's bytes are kept"
    );
    assert_eq!(
        service.change_set_history().get_log_size(),
        0,
        "a refused save records no history"
    );
}
