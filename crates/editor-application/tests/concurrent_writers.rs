//! TASK-191: real-process concurrency, recovery and stale-undo
//! behaviour of the shared native semantic service behind
//! `editor-scene-cli` and `editor-mcp-server`.
//!
//! Every test spawns the compiled binaries as separate processes —
//! never two in-process calls — against one temp project:
//! - concurrent guarded CLI saves from the same expected revision:
//!   exactly one wins, losers get `revision_conflict`, and the
//!   stored bytes are the winner's, byte for byte;
//! - CLI vs MCP guarded saves racing on the same revision: exactly
//!   one surface wins (both consume the shared service);
//! - concurrent creates of the same path: exactly one wins;
//! - a writer killed mid-save (simulated by a truncated shadow whose
//!   rename never happened) leaves the last intact revision readable,
//!   shadows invisible to `list`, and the next guarded save succeeds;
//! - an undo-style stale save (the GUI undo history lives in
//!   `editor-bevy`, not in this service) conflicts instead of
//!   diverging from the persisted document.
//!
//! Children are always reaped (CLI outputs are waited; the MCP
//! server guard kills on drop) and temp projects clean up on drop.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::Barrier;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use editor_model::ids::{LocalId, StableId};
use editor_model::{ComponentInstance, Entity, SceneDocument};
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
            "bevy2d-concurrent-{tag}-{}-{n}-{nanos}",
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

fn cli_binary() -> PathBuf {
    if let Some(p) = option_env!("CARGO_BIN_EXE_editor-scene-cli") {
        return PathBuf::from(p);
    }
    let exe = std::env::current_exe().expect("test exe path");
    exe.parent()
        .and_then(|deps| deps.parent())
        .map(|profile| profile.join("editor-scene-cli"))
        .expect("CLI binary sibling of the test target dir")
}

fn mcp_binary() -> PathBuf {
    if let Some(p) = option_env!("CARGO_BIN_EXE_editor-mcp-server") {
        return PathBuf::from(p);
    }
    let exe = std::env::current_exe().expect("test exe path");
    exe.parent()
        .and_then(|deps| deps.parent())
        .map(|profile| profile.join("editor-mcp-server"))
        .expect("MCP binary sibling of the test target dir")
}

fn run_cli(args: &[&str]) -> Output {
    Command::new(cli_binary())
        .args(args)
        .output()
        .expect("spawn editor-scene-cli")
}

fn stdout_json(output: &Output) -> Value {
    assert_eq!(
        output.status.code(),
        Some(0),
        "expected success, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("stdout is one JSON object")
}

fn stderr_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stderr).expect("stderr is one JSON object")
}

fn scene_with_entity(entity_name: &str) -> SceneDocument {
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "scene-main".to_string(),
        name: "Main".to_string(),
        entities: vec![Entity {
            id: StableId::new("ent_hero"),
            local_id: LocalId::new("ent_hero"),
            name: entity_name.to_string(),
            parent: None,
            components: vec![ComponentInstance {
                type_id: editor_model::schema::ComponentTypeId::new("editor.Transform2D"),
                values: json!({ "translation": { "x": 1.0, "y": 2.0 } }),
            }],
            extension_data: BTreeMap::new(),
        }],
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    }
}

fn write_input(dir: &Path, file: &str, doc: &SceneDocument) -> PathBuf {
    let path = dir.join(file);
    std::fs::write(&path, serde_json::to_string_pretty(doc).unwrap()).unwrap();
    path
}

/// Canonical stored bytes for `doc` (pretty JSON + newline), computed
/// independently of the service under test.
fn canonical_bytes(doc: &SceneDocument) -> Vec<u8> {
    let mut text = serde_json::to_string_pretty(doc).unwrap();
    text.push('\n');
    text.into_bytes()
}

fn create_scene(project: &Path, scene_path: &str) -> String {
    let created = stdout_json(&run_cli(&[
        "create",
        "--project-dir",
        project.to_str().unwrap(),
        "--path",
        scene_path,
        "--scene-id",
        "scene-main",
        "--name",
        "Main",
    ]));
    created["revision"].as_str().unwrap().to_string()
}

/// Owning guard for the MCP server child: killing on drop guarantees
/// no orphan stdio server outlives the test, even on panic.
struct ServerChild(Child);

impl Drop for ServerChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Minimal synchronous MCP client over the child's stdin/stdout
/// (same wire pattern as `mcp_stdio.rs`: newline-delimited JSON-RPC,
/// 30 s response deadline, child always reaped).
struct McpClient {
    _child: ServerChild,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: u64,
}

impl McpClient {
    fn spawn(project_dir: &Path) -> Self {
        let mut child = Command::new(mcp_binary())
            .arg("--project-dir")
            .arg(project_dir)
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
        let stdin = self.stdin.as_mut().expect("stdin open");
        stdin
            .write_all(line.as_bytes())
            .expect("write to server stdin");
        stdin.flush().expect("flush server stdin");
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

    /// Raw `tools/call` result (no isError assertion: the race test
    /// needs both the success and the conflict shapes).
    fn call_raw(&mut self, name: &str, arguments: Value) -> Value {
        self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )
    }

    fn handshake(&mut self) {
        self.request(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "task191-test", "version": "0.1.0" }
            }),
        );
        self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    }

    fn shutdown(mut self) {
        drop(self.stdin.take());
        let _ = self._child.0.wait();
    }
}

#[test]
fn concurrent_cli_saves_exactly_one_wins() {
    let tmp = TempDir::new("cli-race");
    let project = tmp.path().join("project");
    let scene_path = "scenes/main.scene.json";
    let pd = project.to_str().unwrap();
    let rev0 = create_scene(&project, scene_path);

    // Four writers, distinct documents, all holding rev0.
    let writers: Vec<(usize, SceneDocument, PathBuf)> = (0..4)
        .map(|i| {
            let doc = scene_with_entity(&format!("Writer{i}"));
            let input = write_input(tmp.path(), &format!("w{i}.json"), &doc);
            (i, doc, input)
        })
        .collect();

    let barrier = Barrier::new(writers.len());
    let rev0_ref = &rev0;
    let outputs: Vec<Output> = std::thread::scope(|scope| {
        let handles: Vec<_> = writers
            .iter()
            .map(|(_, _, input)| {
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    run_cli(&[
                        "save",
                        "--project-dir",
                        pd,
                        "--path",
                        scene_path,
                        "--from",
                        input.to_str().unwrap(),
                        "--expected-revision",
                        rev0_ref,
                    ])
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    let winners: Vec<usize> = outputs
        .iter()
        .enumerate()
        .filter(|(_, o)| o.status.code() == Some(0))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(winners.len(), 1, "exactly one writer must win: {outputs:?}");
    let winner = winners[0];
    let winner_revision = stdout_json(&outputs[winner])["revision"]
        .as_str()
        .unwrap()
        .to_string();

    for (i, output) in outputs.iter().enumerate() {
        if i == winner {
            continue;
        }
        assert_eq!(output.status.code(), Some(4), "writer {i} must conflict");
        let error = stderr_json(output);
        assert_eq!(error["error"]["code"], "revision_conflict");
        assert_eq!(error["error"]["expected_revision"], rev0);
        assert_eq!(
            error["error"]["actual_revision"], winner_revision,
            "loser {i} must learn the winner's revision"
        );
    }

    // The stored document is the winner's bytes, byte for byte: no
    // loser change leaked in, nothing was mixed or truncated.
    let stored = std::fs::read(project.join(scene_path)).unwrap();
    assert_eq!(stored, canonical_bytes(&writers[winner].1));
    let opened = stdout_json(&run_cli(&[
        "open",
        "--project-dir",
        pd,
        "--path",
        scene_path,
    ]));
    assert_eq!(opened["revision"], winner_revision);
    assert_eq!(
        opened["scene"]["entities"][0]["name"],
        format!("Writer{winner}")
    );
}

#[test]
fn concurrent_cli_and_mcp_saves_exactly_one_wins() {
    let tmp = TempDir::new("cli-mcp-race");
    let project = tmp.path().join("project");
    let scene_path = "scenes/main.scene.json";
    let pd = project.to_str().unwrap();
    let rev0 = create_scene(&project, scene_path);

    let cli_doc = scene_with_entity("CliWriter");
    let cli_input = write_input(tmp.path(), "cli.json", &cli_doc);
    let mcp_doc = scene_with_entity("McpWriter");

    let mut client = McpClient::spawn(&project);
    client.handshake();

    let barrier = Barrier::new(2);
    let rev0_mcp = rev0.clone();
    let rev0_ref = &rev0;
    let mcp_doc_ref = &mcp_doc;
    let (cli_output, (mcp_result, client)) = std::thread::scope(|scope| {
        let barrier = &barrier;
        let cli_handle = scope.spawn(move || {
            barrier.wait();
            run_cli(&[
                "save",
                "--project-dir",
                pd,
                "--path",
                scene_path,
                "--from",
                cli_input.to_str().unwrap(),
                "--expected-revision",
                rev0_ref,
            ])
        });
        let mcp_handle = scope.spawn(move || {
            barrier.wait();
            let result = client.call_raw(
                "scene.save",
                json!({
                    "path": scene_path,
                    "document": serde_json::to_value(mcp_doc_ref).unwrap(),
                    "expected_revision": rev0_mcp,
                }),
            );
            (result, client)
        });
        (cli_handle.join().unwrap(), mcp_handle.join().unwrap())
    });

    let cli_won = cli_output.status.code() == Some(0);
    let mcp_won = mcp_result["isError"] == Value::Bool(false);
    assert_ne!(
        cli_won, mcp_won,
        "exactly one surface must win (cli_won={cli_won}, mcp={mcp_result})"
    );

    let (winner_entity, winner_revision) = if cli_won {
        let revision = stdout_json(&cli_output)["revision"]
            .as_str()
            .unwrap()
            .to_string();
        let loser = &mcp_result["structuredContent"];
        assert_eq!(loser["error"]["code"], "revision_conflict");
        assert_eq!(loser["error"]["expected_revision"], rev0);
        assert_eq!(loser["error"]["actual_revision"], revision);
        ("CliWriter", revision)
    } else {
        assert_eq!(cli_output.status.code(), Some(4));
        let error = stderr_json(&cli_output);
        assert_eq!(error["error"]["code"], "revision_conflict");
        assert_eq!(error["error"]["expected_revision"], rev0);
        let revision = mcp_result["structuredContent"]["revision"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(error["error"]["actual_revision"], revision);
        ("McpWriter", revision)
    };

    let winner_doc = if winner_entity == "CliWriter" {
        &cli_doc
    } else {
        &mcp_doc
    };
    let stored = std::fs::read(project.join(scene_path)).unwrap();
    assert_eq!(stored, canonical_bytes(winner_doc));
    let opened = stdout_json(&run_cli(&[
        "open",
        "--project-dir",
        pd,
        "--path",
        scene_path,
    ]));
    assert_eq!(opened["revision"], winner_revision);
    assert_eq!(opened["scene"]["entities"][0]["name"], winner_entity);

    client.shutdown();
}

#[test]
fn concurrent_creates_exactly_one_wins() {
    let tmp = TempDir::new("create-race");
    let project = tmp.path().join("project");
    let scene_path = "scenes/main.scene.json";
    let pd = project.to_str().unwrap();

    let barrier = Barrier::new(4);
    let outputs: Vec<Output> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4)
            .map(|i| {
                let barrier = &barrier;
                let scene_id = format!("scene-writer{i}");
                scope.spawn(move || {
                    barrier.wait();
                    run_cli(&[
                        "create",
                        "--project-dir",
                        pd,
                        "--path",
                        scene_path,
                        "--scene-id",
                        &scene_id,
                    ])
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    let winners: Vec<usize> = outputs
        .iter()
        .enumerate()
        .filter(|(_, o)| o.status.code() == Some(0))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(winners.len(), 1, "exactly one create must win: {outputs:?}");
    for (i, output) in outputs.iter().enumerate() {
        if i == winners[0] {
            continue;
        }
        assert_eq!(output.status.code(), Some(4), "creator {i} must conflict");
        assert_eq!(stderr_json(output)["error"]["code"], "already_exists");
    }

    let got = stdout_json(&run_cli(&[
        "get",
        "--project-dir",
        pd,
        "--path",
        scene_path,
    ]));
    assert_eq!(got["scene_id"], format!("scene-writer{}", winners[0]));
}

#[test]
fn interrupted_write_recovers_last_intact_revision() {
    let tmp = TempDir::new("recovery");
    let project = tmp.path().join("project");
    let scene_path = "scenes/main.scene.json";
    let pd = project.to_str().unwrap();
    let rev0 = create_scene(&project, scene_path);

    let v2_input = write_input(tmp.path(), "v2.json", &scene_with_entity("Hero"));
    let rev1 = stdout_json(&run_cli(&[
        "save",
        "--project-dir",
        pd,
        "--path",
        scene_path,
        "--from",
        v2_input.to_str().unwrap(),
        "--expected-revision",
        &rev0,
    ]))["revision"]
        .as_str()
        .unwrap()
        .to_string();

    // Controlled simulation of a writer killed mid-save: the shadow
    // was (partially) written but the rename commit never happened.
    // Plant both shadow generations next to the intact document.
    let scenes_dir = project.join("scenes");
    let stale_shadow = scenes_dir.join("main.scene.json.tmp-999999-0");
    std::fs::write(&stale_shadow, b"{truncated mid-save").unwrap();
    std::fs::write(scenes_dir.join("main.scene.tmp"), b"{legacy truncated").unwrap();

    // Reopening recovers the last intact revision, uncorrupted.
    let opened = stdout_json(&run_cli(&[
        "open",
        "--project-dir",
        pd,
        "--path",
        scene_path,
    ]));
    assert_eq!(opened["revision"], rev1);
    assert_eq!(opened["scene"]["entities"][0]["name"], "Hero");

    // Neither shadow generation nor the write-lock file is visible
    // as a stored scene.
    let listed = stdout_json(&run_cli(&[
        "list",
        "--project-dir",
        pd,
        "--prefix",
        "scenes/",
    ]));
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["entries"][0]["path"], scene_path);

    // The next guarded save is not wedged by the dead writer and
    // cleans its stale shadow.
    let v3_input = write_input(tmp.path(), "v3.json", &scene_with_entity("Recovered"));
    let rev2 = stdout_json(&run_cli(&[
        "save",
        "--project-dir",
        pd,
        "--path",
        scene_path,
        "--from",
        v3_input.to_str().unwrap(),
        "--expected-revision",
        &rev1,
    ]))["revision"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(!stale_shadow.exists(), "stale shadow must be cleaned");
    let reopened = stdout_json(&run_cli(&[
        "open",
        "--project-dir",
        pd,
        "--path",
        scene_path,
    ]));
    assert_eq!(reopened["revision"], rev2);
    assert_eq!(reopened["scene"]["entities"][0]["name"], "Recovered");
}

#[test]
fn stale_undo_save_conflicts_instead_of_diverging() {
    // Undo/redo history lives in the GUI session (`editor-bevy`),
    // not in the native service — TASK-191 adds no second history.
    // Persisting an undo goes through guarded `save`, so a writer
    // still holding the pre-edit revision conflicts instead of
    // silently diverging from the persisted document.
    let tmp = TempDir::new("stale-undo");
    let project = tmp.path().join("project");
    let scene_path = "scenes/main.scene.json";
    let pd = project.to_str().unwrap();
    let rev0 = create_scene(&project, scene_path);

    // GUI edit persisted: Hero lands at rev1.
    let edit_input = write_input(tmp.path(), "edit.json", &scene_with_entity("Hero"));
    let rev1 = stdout_json(&run_cli(&[
        "save",
        "--project-dir",
        pd,
        "--path",
        scene_path,
        "--from",
        edit_input.to_str().unwrap(),
        "--expected-revision",
        &rev0,
    ]))["revision"]
        .as_str()
        .unwrap()
        .to_string();

    // Undo-style writer: its in-memory document is the pre-edit one
    // (the empty rev0 scene) and it tries to persist it still
    // expecting rev0.
    let pre_edit = {
        let mut doc = scene_with_entity("unused");
        doc.entities.clear();
        doc
    };
    let undo_input = write_input(tmp.path(), "undo.json", &pre_edit);

    let stale = run_cli(&[
        "save",
        "--project-dir",
        pd,
        "--path",
        scene_path,
        "--from",
        undo_input.to_str().unwrap(),
        "--expected-revision",
        &rev0,
    ]);
    assert_eq!(
        stale.status.code(),
        Some(4),
        "stale undo save must conflict"
    );
    let error = stderr_json(&stale);
    assert_eq!(error["error"]["code"], "revision_conflict");
    assert_eq!(error["error"]["expected_revision"], rev0);
    assert_eq!(error["error"]["actual_revision"], rev1);

    // The persisted document is still the edited one, intact.
    let opened = stdout_json(&run_cli(&[
        "open",
        "--project-dir",
        pd,
        "--path",
        scene_path,
    ]));
    assert_eq!(opened["revision"], rev1);
    assert_eq!(opened["scene"]["entities"][0]["name"], "Hero");
}
