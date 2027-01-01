//! TASK-826 (A01 / INT-A01): consult and edit by revision
//! from the Studio clients — SDK, CLI and MCP over equivalent
//! project copies, plus the shared-history ChangeSet route.
//!
//! - AC1: the same authorized change (`translation.x` -270 →
//!   42, `expected_revision` carried by the caller) executes
//!   on three equivalent copies through the real CLI binary,
//!   the real SDK persistent server (no GUI anywhere) and the
//!   real MCP stdio server. Each effect is read back through
//!   an independent channel and by direct file parse.
//! - AC2: every edit response carries the new revision; the
//!   ChangeSet route returns base/preview/new revisions and
//!   the typed diff (delta) separately, persists, and undoes
//!   / redoes through the shared `SceneService::change_sets()`
//!   history holder that Studio consumes (B03) — read back
//!   from the stored file after each step.
//! - AC3: stale `expected_revision` rejects on all three
//!   channels with `revision_conflict` and the stored bytes
//!   unchanged; an MCP `--read-only` server rejects with
//!   `permission_denied`; a closed SDK session executes
//!   nothing. Unobserved effects are never credited here:
//!   the live Bevy window is NOT_RUN (dispatch-level only,
//!   no injection into an operator session) and WebMCP /
//!   Code Mode provider execution remains NOT_RUN on their
//!   own lanes (TASK-793 precedent).
//! - AC4: `discovery-query` consultation over the CLI filters
//!   by operation and granted permission before delivering
//!   context and returns the document revision (also pinned
//!   at the protocol/service layers).

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

#[path = "support/mod.rs"]
mod support;

use support::SdkClient;

static COUNTER: AtomicU64 = AtomicU64::new(0);
const SCENE: &str = "scenes/main.scene.json";
const HERO_TRANSFORM: &str =
    "[{\"type_id\":\"editor.Transform2D\",\"values\":{\"translation\":{\"x\":-270,\"y\":-116}}}]";

/// Unique temp directory, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-a01-{tag}-{}-{n}-{nanos}",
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

/// Sibling-binary lookup (the contracts prelude builds
/// `editor-bevy` first so siblings are fresh, TASK-326).
fn sibling_binary(name: &str) -> PathBuf {
    let exe = std::env::current_exe().expect("test exe path");
    let candidate = exe
        .parent()
        .and_then(|deps| deps.parent())
        .map(|profile| profile.join(name))
        .expect("binary sibling of the test target dir");
    assert!(
        candidate.exists(),
        "{name} binary at {}",
        candidate.display()
    );
    candidate
}

// ── CLI channel ───────────────────────────────────────────────────

fn run_cli(args: &[&str]) -> Output {
    Command::new(sibling_binary("editor-scene-cli"))
        .args(args)
        .output()
        .expect("spawn editor-scene-cli")
}

fn parse_envelope(out: &Output) -> Value {
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !stdout.trim().is_empty() {
        serde_json::from_str(&stdout).expect("stdout is JSON")
    } else {
        serde_json::from_str(String::from_utf8_lossy(&out.stderr).as_ref()).expect("stderr is JSON")
    }
}

fn cli_ok(args: &[&str]) -> Value {
    let out = run_cli(args);
    assert_eq!(
        out.status.code(),
        Some(0),
        "expected CLI success for {args:?}, stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    parse_envelope(&out)
}

fn cli_err(args: &[&str]) -> (i32, Value) {
    let out = run_cli(args);
    let code = out.status.code().expect("exit code");
    assert_ne!(code, 0, "expected CLI failure for {args:?}");
    (code, parse_envelope(&out))
}

/// One equivalent copy: a fresh project whose scene holds
/// `hero` at translation (-270, -116). Returns the project
/// dir and the stored revision after entity creation.
fn make_copy(tag: &str) -> (TempDir, PathBuf, String) {
    let dir = TempDir::new(tag);
    let pd = dir.path().join("project");
    std::fs::create_dir_all(&pd).unwrap();
    let pd_s = pd.to_str().unwrap().to_string();
    cli_ok(&[
        "create",
        "--project-dir",
        &pd_s,
        "--path",
        SCENE,
        "--scene-id",
        "main",
        "--name",
        "Main",
    ]);
    let created = cli_ok(&[
        "entity-create",
        "--project-dir",
        &pd_s,
        "--path",
        SCENE,
        "--id",
        "hero",
        "--name",
        "Hero",
        "--components",
        HERO_TRANSFORM,
    ]);
    let revision = created["revision"]
        .as_str()
        .expect("entity-create revision")
        .to_string();
    assert_eq!(file_hero_xy(&pd), (-270.0, -116.0), "copy fixture pose");
    (dir, pd, revision)
}

fn scene_file(pd: &Path) -> PathBuf {
    pd.join(SCENE)
}

fn scene_bytes(pd: &Path) -> Vec<u8> {
    std::fs::read(scene_file(pd)).expect("scene bytes")
}

/// Independent read-back straight from the stored file (no
/// client involved): hero translation (x, y).
fn file_hero_xy(pd: &Path) -> (f64, f64) {
    let doc: Value = serde_json::from_slice(&scene_bytes(pd)).expect("scene JSON");
    let hero = doc["entities"]
        .as_array()
        .expect("entities")
        .iter()
        .find(|e| e["id"] == json!("hero"))
        .expect("hero entity");
    let transform = hero["components"]
        .as_array()
        .expect("components")
        .iter()
        .find(|c| c["type_id"] == json!("editor.Transform2D"))
        .expect("Transform2D component");
    (
        transform["values"]["translation"]["x"]
            .as_f64()
            .expect("translation.x"),
        transform["values"]["translation"]["y"]
            .as_f64()
            .expect("translation.y"),
    )
}

fn envelope_revision(envelope: &Value, what: &str) -> String {
    let revision = envelope["revision"]
        .as_str()
        .unwrap_or_else(|| panic!("{what} envelope revision: {envelope}"))
        .to_string();
    assert_eq!(revision.len(), 64, "{what} revision is a sha256 hex");
    revision
}

// ── MCP channel ───────────────────────────────────────────────────

struct ServerChild(Child);

impl Drop for ServerChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct McpClient {
    _child: ServerChild,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: u64,
}

impl McpClient {
    fn spawn(project_dir: &Path, extra_args: &[&str]) -> Self {
        let mut child = Command::new(sibling_binary("editor-mcp-server"))
            .arg("--project-dir")
            .arg(project_dir)
            .args(extra_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn editor-mcp-server");
        let stdin = child.stdin.take().expect("child stdin");
        let stdout = child.stdout.take().expect("child stdout");
        let (tx, rx) = channel::<String>();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            _child: ServerChild(child),
            stdin: Some(stdin),
            lines: rx,
            next_id: 0,
        }
    }

    fn send(&mut self, value: &Value) {
        let mut line = serde_json::to_string(value).unwrap();
        line.push('\n');
        self.stdin
            .as_mut()
            .expect("stdin open")
            .write_all(line.as_bytes())
            .expect("write to editor-mcp-server");
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let deadline = Duration::from_secs(30);
        loop {
            let line = match self.lines.recv_timeout(deadline) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => panic!("timeout waiting for {method} response"),
                Err(RecvTimeoutError::Disconnected) => {
                    panic!("server closed stdout during {method}")
                }
            };
            let msg: Value = serde_json::from_str(&line).expect("server line is JSON");
            if msg.get("id").and_then(Value::as_u64) == Some(id) {
                assert!(msg.get("error").is_none(), "wire error for {method}: {msg}");
                return msg.get("result").cloned().expect("result present");
            }
        }
    }

    fn call(&mut self, name: &str, arguments: Value) -> Value {
        let result = self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        assert_eq!(
            result["isError"],
            Value::Bool(false),
            "{name} failed: {result}"
        );
        let structured = result["structuredContent"].clone();
        assert!(
            structured.as_object().is_some_and(|o| !o.is_empty()),
            "{name} must return a non-empty structured payload: {result}"
        );
        structured
    }

    fn call_error(&mut self, name: &str, arguments: Value) -> Value {
        let result = self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        assert_eq!(
            result["isError"],
            Value::Bool(true),
            "{name} must fail: {result}"
        );
        result["structuredContent"].clone()
    }

    fn handshake(&mut self) {
        let init = self.request(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "a01-revision-clients", "version": "0.1.0" }
            }),
        );
        assert_eq!(init["serverInfo"]["name"], json!("editor-mcp-server"));
        self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    }

    fn shutdown(mut self) {
        drop(self.stdin.take());
        let _ = self._child.0.wait();
    }
}

// ── SDK args helper (same shape as capability_channels_793) ───────

fn sdk_args(client: &mut SdkClient, pd: &str, tail: &[&str]) -> (i64, Value) {
    let mut args: Vec<String> = vec![
        tail[0].to_string(),
        "--project-dir".to_string(),
        pd.to_string(),
    ];
    args.extend(tail[1..].iter().map(|s| s.to_string()));
    let (code, stdout, stderr) = client.args(args);
    let value = if stdout.is_empty() {
        serde_json::from_str(&stderr).unwrap_or(Value::Null)
    } else {
        serde_json::from_str(&stdout).unwrap_or(Value::Null)
    };
    (code, value)
}

/// AC1/AC2/AC4 over the CLI copy: same revision-guarded edit,
/// independent file read-back with geometric compliance (y
/// untouched), stale-revision negative with bytes preserved,
/// and the pre-context consultation filter over the binary.
#[test]
fn cli_revision_edit_consultation_and_stale_negative() {
    let (_dir, pd, rev0) = make_copy("cli");
    let pd_s = pd.to_str().unwrap().to_string();

    // Consultation before the edit (AC4): read-only session
    // gets no write operation; granted session gets it flagged.
    let consult = |grants: &str| {
        cli_ok(&[
            "discovery-query",
            "--project-dir",
            &pd_s,
            "--path",
            SCENE,
            "--query",
            &format!(
                "{{\"surface\":\"cli\",\"operation\":\"component.set_field\",\
                 \"granted_permissions\":[{grants}]}}"
            ),
        ])
    };
    let denied = consult("\"project.read\"");
    assert_eq!(
        denied["result"]["total_capabilities"],
        json!(0),
        "write op withheld from read-only consultation: {denied}"
    );
    assert!(
        denied["result"]["notes"]
            .as_array()
            .expect("notes")
            .iter()
            .any(|n| n
                .as_str()
                .is_some_and(|s| s.contains("permission-not-granted="))),
        "denied consultation names the cause: {}",
        denied["result"]["notes"]
    );
    let consult_revision = denied["result"]["revision"]
        .as_str()
        .expect("consultation revision")
        .to_string();
    assert_eq!(consult_revision.len(), 64);
    let granted = consult("\"project.read\",\"project.external-write\"");
    assert_eq!(granted["result"]["total_capabilities"], json!(1));
    assert_eq!(
        granted["result"]["capabilities"][0]["id"],
        json!("component.set_field")
    );
    assert_eq!(
        granted["result"]["capabilities"][0]["permission_granted"],
        json!(true)
    );
    assert_eq!(
        granted["result"]["revision"],
        json!(consult_revision),
        "same document, same consultation revision"
    );

    // The authorized edit by revision.
    let set = cli_ok(&[
        "component-set-field",
        "--project-dir",
        &pd_s,
        "--path",
        SCENE,
        "--entity-id",
        "hero",
        "--type-id",
        "editor.Transform2D",
        "--field-path",
        "translation.x",
        "--value",
        "42",
        "--expected-revision",
        &rev0,
    ]);
    let rev1 = envelope_revision(&set, "cli set-field");
    assert_ne!(rev1, rev0);
    assert_eq!(set["old_value"].as_f64(), Some(-270.0));
    // Independent read-back from the stored file: x moved, y kept.
    assert_eq!(file_hero_xy(&pd), (42.0, -116.0));
    // The consultation revision tracks the edit (new document).
    let after = consult("\"project.read\"");
    assert_ne!(
        after["result"]["revision"].as_str().unwrap(),
        consult_revision,
        "consultation revision must advance after the edit"
    );

    // Stale negative: replaying rev0 rejects without overwrite.
    let bytes_before = scene_bytes(&pd);
    let (code, envelope) = cli_err(&[
        "component-set-field",
        "--project-dir",
        &pd_s,
        "--path",
        SCENE,
        "--entity-id",
        "hero",
        "--type-id",
        "editor.Transform2D",
        "--field-path",
        "translation.x",
        "--value",
        "99",
        "--expected-revision",
        &rev0,
    ]);
    assert_eq!(code, 4, "stale CLI exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("revision_conflict"));
    assert_eq!(envelope["error"]["expected_revision"], json!(rev0));
    assert_eq!(envelope["error"]["actual_revision"], json!(rev1));
    assert_eq!(scene_bytes(&pd), bytes_before, "stale write overwrote");
    assert_eq!(file_hero_xy(&pd), (42.0, -116.0));
}

/// AC1/AC3 over the SDK copy: the same edit through the
/// persistent SDK server (no GUI), read back independently
/// through the CLI binary and the stored file; stale revision
/// denied; after `session.close` the dead session executes
/// nothing (dispatch attempt fails, bytes preserved).
#[test]
fn sdk_revision_edit_stale_and_closed_session_negatives() {
    let (_dir, pd, rev0) = make_copy("sdk");
    let pd_s = pd.to_str().unwrap().to_string();
    let mut client = SdkClient::spawn(&pd);

    let (code, set) = sdk_args(
        &mut client,
        &pd_s,
        &[
            "component-set-field",
            "--path",
            SCENE,
            "--entity-id",
            "hero",
            "--type-id",
            "editor.Transform2D",
            "--field-path",
            "translation.x",
            "--value",
            "42",
            "--expected-revision",
            &rev0,
        ],
    );
    assert_eq!(code, 0, "sdk set-field: {set}");
    let rev1 = envelope_revision(&set, "sdk set-field");
    assert_ne!(rev1, rev0);

    // Independent read-back: CLI binary + stored file.
    let got = cli_ok(&[
        "entity-get",
        "--project-dir",
        &pd_s,
        "--path",
        SCENE,
        "--id",
        "hero",
    ]);
    let transform = got["entity"]["components"]
        .as_array()
        .expect("components")
        .iter()
        .find(|c| c["type_id"] == json!("editor.Transform2D"))
        .expect("Transform2D component");
    assert_eq!(
        transform["values"]["translation"]["x"].as_f64(),
        Some(42.0),
        "CLI read-back of the SDK edit"
    );
    assert_eq!(file_hero_xy(&pd), (42.0, -116.0));

    // Stale negative over the same transport.
    let bytes_before = scene_bytes(&pd);
    let (code, envelope) = sdk_args(
        &mut client,
        &pd_s,
        &[
            "component-set-field",
            "--path",
            SCENE,
            "--entity-id",
            "hero",
            "--type-id",
            "editor.Transform2D",
            "--field-path",
            "translation.x",
            "--value",
            "99",
            "--expected-revision",
            &rev0,
        ],
    );
    assert_eq!(code, 4, "sdk stale exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("revision_conflict"));
    assert_eq!(scene_bytes(&pd), bytes_before, "stale SDK write overwrote");

    // Closed-session negative: after session.close the server
    // is gone; a dispatch attempt on the dead session fails
    // (broken pipe / closed stdout) and writes nothing.
    let response = client.call(json!({ "method": "session.close", "params": {} }));
    assert_eq!(response["ok"], json!(true));
    std::thread::sleep(Duration::from_millis(300));
    let status = client
        .try_wait()
        .expect("poll child after close")
        .expect("child exits after session.close");
    assert!(status.success(), "clean shutdown, got {status}");
    // Dispatch attempt on the dead session handle must fail
    // (broken pipe or closed stdout); it executes nothing.
    let attempted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        sdk_args(
            &mut client,
            &pd_s,
            &[
                "component-set-field",
                "--path",
                SCENE,
                "--entity-id",
                "hero",
                "--type-id",
                "editor.Transform2D",
                "--field-path",
                "translation.x",
                "--value",
                "99",
                "--expected-revision",
                &rev1,
            ],
        )
    }));
    assert!(attempted.is_err(), "closed SDK session must not dispatch");
    // A fresh session serves reads again and sees the value
    // the live session persisted — nothing else changed.
    let mut fresh = SdkClient::spawn_with_timeout(&pd, Duration::from_secs(10));
    let (code, got) = sdk_args(
        &mut fresh,
        &pd_s,
        &["entity-get", "--path", SCENE, "--id", "hero"],
    );
    assert_eq!(code, 0, "fresh session read-back: {got}");
    let response = fresh.call(json!({ "method": "session.close", "params": {} }));
    assert_eq!(response["ok"], json!(true));
    assert_eq!(
        scene_bytes(&pd),
        bytes_before,
        "closed-session window overwrote the scene"
    );
    assert_eq!(file_hero_xy(&pd), (42.0, -116.0));
}

/// AC1/AC3 over the MCP copy: the same edit through MCP
/// tools/call, read back through the CLI; stale revision
/// denied with `revision_conflict`; a `--read-only` server
/// denies the write with `permission_denied` and writes
/// nothing.
#[test]
fn mcp_revision_edit_stale_and_readonly_negatives() {
    let (_dir, pd, rev0) = make_copy("mcp");
    let pd_s = pd.to_str().unwrap().to_string();

    let mut mcp = McpClient::spawn(&pd, &[]);
    mcp.handshake();
    let set = mcp.call(
        "component.set_field",
        json!({
            "path": SCENE, "entity_id": "hero", "type_id": "editor.Transform2D",
            "field_path": "translation.x", "value": 42,
            "expected_revision": rev0
        }),
    );
    let rev1 = envelope_revision(&set, "mcp set-field");
    assert_ne!(rev1, rev0);
    assert_eq!(set["old_value"].as_f64(), Some(-270.0));
    assert_eq!(file_hero_xy(&pd), (42.0, -116.0), "MCP edit on stored file");

    // Independent read-back through the CLI binary.
    let got = cli_ok(&[
        "entity-get",
        "--project-dir",
        &pd_s,
        "--path",
        SCENE,
        "--id",
        "hero",
    ]);
    let transform = got["entity"]["components"]
        .as_array()
        .expect("components")
        .iter()
        .find(|c| c["type_id"] == json!("editor.Transform2D"))
        .expect("Transform2D component");
    assert_eq!(transform["values"]["translation"]["x"].as_f64(), Some(42.0));

    // Stale negative over MCP.
    let bytes_before = scene_bytes(&pd);
    let denied = mcp.call_error(
        "component.set_field",
        json!({
            "path": SCENE, "entity_id": "hero", "type_id": "editor.Transform2D",
            "field_path": "translation.x", "value": 99,
            "expected_revision": rev0
        }),
    );
    assert_eq!(
        denied["error"]["code"],
        json!("revision_conflict"),
        "mcp stale denial: {denied}"
    );
    assert_eq!(scene_bytes(&pd), bytes_before, "stale MCP write overwrote");
    mcp.shutdown();

    // Permission negative: read-only MCP refuses before dispatch.
    let mut readonly = McpClient::spawn(&pd, &["--read-only"]);
    readonly.handshake();
    let denied = readonly.call_error(
        "component.set_field",
        json!({
            "path": SCENE, "entity_id": "hero", "type_id": "editor.Transform2D",
            "field_path": "translation.x", "value": 7,
            "expected_revision": rev1
        }),
    );
    assert_eq!(
        denied["error"]["code"],
        json!("permission_denied"),
        "read-only denial: {denied}"
    );
    assert_eq!(scene_bytes(&pd), bytes_before, "read-only write overwrote");
    assert_eq!(file_hero_xy(&pd), (42.0, -116.0));
    readonly.shutdown();
}

// ── Service route: ChangeSet delta + shared-history undo ──────────

/// AC2 on the service route Studio also consumes (B03):
/// preview returns base/preview revisions and the typed diff
/// (delta) separately and writes nothing; apply persists and
/// records in the shared history; undo/redo through the same
/// `SceneService::change_sets()` holder restore/reapply and
/// persist, each step read back from the stored scene. A
/// stale re-apply conflicts and leaves the bytes untouched.
#[test]
fn changeset_delta_persists_and_shared_history_undoes() {
    use editor_application::scene_service::SceneService;
    use editor_bevy::operation_log::ProcessorApply;
    use editor_model::command::Command;
    use editor_model::document::Entity;
    use editor_model::ids::{LocalId, StableId};
    use editor_model::pending_change_set::PendingChangeSet;
    use editor_model::semantic_selection::{Selection, SemanticRef, document_revision};

    let dir = TempDir::new("service");
    let pd = dir.path().join("project");
    std::fs::create_dir_all(&pd).unwrap();
    let service = SceneService::open_project(&pd).expect("open project");
    let created = service.create(SCENE, "main", None).expect("create scene");
    let doc = editor_model::SceneDocument {
        scene_id: "main".to_string(),
        name: "main".to_string(),
        entities: vec![Entity {
            id: StableId::new("hero"),
            local_id: LocalId::new("hero"),
            name: "Hero".to_string(),
            parent: None,
            components: vec![],
            extension_data: Default::default(),
        }],
        ..Default::default()
    };
    service
        .save(SCENE, &doc, Some(&created.revision))
        .expect("save fixture");
    let (_, doc) = service.open(SCENE).expect("reopen fixture");

    let hero_ref = SemanticRef::for_entity(&doc, StableId::new("hero"));
    let rename = Command::RenameEntity {
        entity_id: StableId::new("hero"),
        old_name: None,
        new_name: "Hero2".to_string(),
    };
    let cs = PendingChangeSet {
        id: "a01-rename".to_string(),
        origin: editor_model::transaction::ChangeOrigin::Agent,
        actor: editor_model::Principal::Agent("a01-test".to_string()),
        rationale: "TASK-826 delta and shared undo".to_string(),
        ops: vec![serde_json::to_value(&rename).unwrap()],
        submitted_at_ms: 42,
        base_revision: Some(hero_ref.observed_revision.clone()),
        selection: Some(Selection::single(hero_ref)),
    };
    let file = pd.join(SCENE);
    let bytes_before = std::fs::read(&file).unwrap();

    // Preview: revisions + delta delivered separately, no write.
    let preview = service
        .preview_change_set_at(SCENE, &cs, &ProcessorApply)
        .expect("preview");
    assert_eq!(preview.base_revision, document_revision(&doc));
    assert_ne!(preview.preview_revision, preview.base_revision);
    assert_eq!(preview.change_id, "a01-rename");
    assert_eq!(
        preview.diff.modified_entities,
        vec![StableId::new("hero")],
        "delta names exactly the changed entity"
    );
    assert!(
        preview.diff.added_entities.is_empty()
            && preview.diff.removed_entities.is_empty()
            && preview.diff.added_instances.is_empty()
            && preview.diff.removed_instances.is_empty()
            && preview.diff.modified_instances.is_empty(),
        "no other dependency is invalidated by this rename: {:?}",
        preview.diff
    );
    assert_eq!(
        std::fs::read(&file).unwrap(),
        bytes_before,
        "preview must discard without writing"
    );

    // Apply persists; independent reopen reads the new value.
    let (info, applied) = service
        .apply_change_set_at(SCENE, &cs, &ProcessorApply)
        .expect("apply");
    assert_eq!(applied.base_revision, preview.base_revision);
    // Apply normalizes through a roundtrip trial, so its
    // reported new revision is its own axis, distinct from
    // the preview revision; both are delivered separately
    // from the base revision and the diff.
    assert_ne!(applied.new_revision, preview.base_revision);
    assert_eq!(info.revision.len(), 64);
    let (_, stored) = service.open(SCENE).expect("reopen after apply");
    assert_eq!(stored.entities[0].name, "Hero2");

    // Shared-history undo through the holder Studio consumes:
    // revert in memory, persist deliberately, reopen.
    let (info_now, mut current) = service.open(SCENE).expect("open before undo");
    let receipt = service
        .change_sets()
        .undo_change_set(&mut current, &ProcessorApply)
        .expect("shared undo");
    assert_eq!(receipt.change_id.as_deref(), Some("a01-rename"));
    assert_eq!(receipt.document.entities[0].name, "Hero");
    service
        .save(SCENE, &receipt.document, Some(&info_now.revision))
        .expect("persist undo");
    let (_, stored) = service.open(SCENE).expect("reopen after undo");
    assert_eq!(stored.entities[0].name, "Hero");

    // Redo through the same holder.
    let (info_now, mut current) = service.open(SCENE).expect("open before redo");
    let receipt = service
        .change_sets()
        .redo_change_set(&mut current, &ProcessorApply)
        .expect("shared redo");
    assert_eq!(receipt.document.entities[0].name, "Hero2");
    service
        .save(SCENE, &receipt.document, Some(&info_now.revision))
        .expect("persist redo");
    let (_, stored) = service.open(SCENE).expect("reopen after redo");
    assert_eq!(stored.entities[0].name, "Hero2");

    // Stale re-apply of the original proposal conflicts and
    // leaves the stored bytes untouched.
    let bytes_now = std::fs::read(&file).unwrap();
    let err = service
        .apply_change_set_at(SCENE, &cs, &ProcessorApply)
        .expect_err("stale re-apply");
    assert_eq!(err.code().as_str(), "revision_conflict");
    assert_eq!(std::fs::read(&file).unwrap(), bytes_now);
}
