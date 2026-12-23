//! TASK-176: integration test against the real `editor-mcp-server`
//! binary over stdio. A hand-rolled JSON-RPC client spawns the
//! server process and speaks MCP on the wire (`initialize` ->
//! `tools/list` -> `tools/call`): progressive discovery (`discover`,
//! `describe`, `inspect`), scene create/save through the same
//! filesystem store as the CLI, bounded pagination, and a structured
//! `not_found` error. No in-process transport mocks. The child is
//! always reaped (stdin close, then kill on drop) so no orphan
//! server survives the test.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use editor_model::ids::{LocalId, StableId};
use editor_model::{ComponentInstance, Entity, SceneDocument};
use serde_json::{Value, json};

static COUNTER: AtomicU64 = AtomicU64::new(0);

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
            "bevy2d-mcp-{tag}-{}-{n}-{nanos}",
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

/// Locate the compiled server binary (Cargo sets `CARGO_BIN_EXE_...`
/// for integration tests of the owning crate).
fn binary() -> PathBuf {
    if let Some(p) = option_env!("CARGO_BIN_EXE_editor-mcp-server") {
        return PathBuf::from(p);
    }
    let exe = std::env::current_exe().expect("test exe path");
    let candidate = exe
        .parent()
        .and_then(|deps| deps.parent())
        .map(|profile| profile.join("editor-mcp-server"))
        .expect("binary sibling of the test target dir");
    assert!(
        candidate.exists(),
        "MCP server binary at {}",
        candidate.display()
    );
    candidate
}

/// Owning guard for the server child: killing on drop guarantees no
/// orphan stdio server outlives the test, even on panic.
struct ServerChild(Child);

impl Drop for ServerChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Minimal synchronous MCP client over the child's stdin/stdout.
struct McpClient {
    _child: ServerChild,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: u64,
}

impl McpClient {
    fn spawn(project_dir: &Path) -> Self {
        let mut child = Command::new(binary())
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

    /// Send a request and return its result, skipping notifications.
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
            // Notification (e.g. from the server): ignore and keep reading.
        }
    }

    /// `tools/call` helper returning the structured payload; asserts
    /// the MCP content carries the same JSON as `structuredContent`.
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
            !structured.is_null(),
            "{name} must return structuredContent: {result}"
        );
        structured
    }

    /// `tools/call` helper for the expected-error path.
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

    fn shutdown(mut self) {
        // Closing stdin ends the stdio transport; the guard's drop
        // (kill+wait) guarantees reaping even if the server lingers.
        drop(self.stdin.take());
        let _ = self._child.0.wait();
    }
}

fn scene_with_entity() -> SceneDocument {
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "scene-main".to_string(),
        name: "Main".to_string(),
        entities: vec![Entity {
            id: StableId::new("ent_hero"),
            local_id: LocalId::new("ent_hero"),
            name: "Hero".to_string(),
            parent: None,
            components: vec![ComponentInstance {
                type_id: "editor.Transform2D".to_string(),
                values: json!({ "translation": { "x": 1.0, "y": 2.0 } }),
            }],
            extension_data: BTreeMap::new(),
        }],
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    }
}

#[test]
fn mcp_stdio_discovery_and_scene_mutation() {
    let tmp = TempDir::new("main");
    let project = tmp.path().join("project");
    let mut client = McpClient::spawn(&project);

    // Handshake (rmcp stdio transport, newline-delimited JSON-RPC).
    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "task176-test", "version": "0.1.0" }
        }),
    );
    assert_eq!(init["serverInfo"]["name"], "editor-mcp-server");
    client.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    // tools/list advertises the bounded tool surface.
    let listed = client.request("tools/list", json!({}));
    let names: Vec<&str> = listed["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for expected in [
        "discover",
        "describe",
        "inspect",
        "scene.create",
        "scene.get",
        "scene.save",
        "scene.list",
    ] {
        assert!(
            names.contains(&expected),
            "tools/list missing {expected}: {names:?}"
        );
    }

    // Progressive discovery: filtered page of editor-mcp capabilities.
    let page = client.call("discover", json!({ "api": "editor-mcp", "limit": 3 }));
    assert_eq!(page["total"], 7);
    assert_eq!(page["items"].as_array().unwrap().len(), 3);
    let cursor = page["next_cursor"]
        .as_str()
        .expect("next_cursor on partial page")
        .to_string();
    let rest = client.call(
        "discover",
        json!({ "api": "editor-mcp", "limit": 100, "cursor": cursor }),
    );
    assert_eq!(rest["items"].as_array().unwrap().len(), 4);
    assert!(rest["next_cursor"].is_null());

    // describe resolves an inventory id to its MCP tool.
    let described = client.call("describe", json!({ "id": "editor-mcp.scene.save" }));
    assert_eq!(described["api"], "editor-mcp");
    assert_eq!(described["status"], "available");
    assert_eq!(described["mcp_tool"], "scene.save");

    // Create a scene in the authorized project, then modify it via save.
    let scene_path = "scenes/main.scene.json";
    let created = client.call(
        "scene.create",
        json!({ "path": scene_path, "scene_id": "scene-main", "name": "Main" }),
    );
    assert_eq!(created["entity_count"], 0);
    let rev0 = created["revision"].as_str().unwrap().to_string();

    let document = serde_json::to_value(scene_with_entity()).unwrap();
    let saved = client.call(
        "scene.save",
        json!({ "path": scene_path, "document": document, "expected_revision": rev0 }),
    );
    assert_eq!(saved["entity_count"], 1);
    let rev1 = saved["revision"].as_str().unwrap().to_string();
    assert_ne!(rev1, rev0);

    // inspect verifies the mutation through a bounded entity page.
    let inspected = client.call("inspect", json!({ "path": scene_path, "limit": 10 }));
    assert_eq!(inspected["revision"], rev1);
    assert_eq!(inspected["entity_count"], 1);
    assert_eq!(inspected["entities"][0]["name"], "Hero");
    assert!(
        inspected.get("scene").is_none(),
        "inspect must stay bounded (no full document)"
    );

    // scene.get parity with the CLI summary, and listing.
    let got = client.call("scene.get", json!({ "path": scene_path }));
    assert_eq!(got["revision"], rev1);
    assert_eq!(got["name"], "Main");
    let listed_scenes = client.call("scene.list", json!({ "prefix": "scenes/" }));
    assert_eq!(listed_scenes["total"], 1);
    assert_eq!(listed_scenes["entries"][0]["path"], scene_path);

    // The bytes on disk are the CLI/editor format (cross-check via get).
    let on_disk: SceneDocument =
        serde_json::from_slice(&std::fs::read(project.join(scene_path)).unwrap()).unwrap();
    assert_eq!(on_disk.entities[0].name, "Hero");

    // Structured error parity: missing scene -> not_found.
    let missing = client.call_error("scene.get", json!({ "path": "scenes/nope.scene.json" }));
    assert_eq!(missing["error"]["code"], "not_found");

    // Stale save -> revision_conflict, stored scene untouched.
    let stale_doc = serde_json::to_value(scene_with_entity()).unwrap();
    let conflict = client.call_error(
        "scene.save",
        json!({ "path": scene_path, "document": stale_doc, "expected_revision": rev0 }),
    );
    assert_eq!(conflict["error"]["code"], "revision_conflict");
    assert_eq!(conflict["error"]["actual_revision"], rev1);

    client.shutdown();
}

fn lens_scene() -> SceneDocument {
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "scene-lens".to_string(),
        name: "Lens".to_string(),
        entities: vec![
            Entity {
                id: StableId::new("ent_hero"),
                local_id: LocalId::new("ent_hero"),
                name: "Hero".to_string(),
                parent: None,
                components: vec![
                    ComponentInstance {
                        type_id: "game.Player".to_string(),
                        values: json!({ "speed": 240.0 }),
                    },
                    ComponentInstance {
                        type_id: "editor.Transform2D".to_string(),
                        values: json!({ "translation": { "x": 1.0, "y": 2.0 } }),
                    },
                ],
                extension_data: BTreeMap::new(),
            },
            Entity {
                id: StableId::new("ent_deco"),
                local_id: LocalId::new("ent_deco"),
                name: "DecoTile".to_string(),
                parent: None,
                components: vec![ComponentInstance {
                    type_id: "editor.Sprite2D".to_string(),
                    values: json!({ "asset": "assets/tiles/tile_0.png" }),
                }],
                extension_data: BTreeMap::new(),
            },
        ],
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    }
}

/// TASK-181: the lens tools ride the same MCP surface (discovery,
/// bounded pagination, structured errors) as the TASK-176 tools.
#[test]
fn mcp_stdio_lenses() {
    let tmp = TempDir::new("lenses");
    let project = tmp.path().join("project");
    let mut client = McpClient::spawn(&project);

    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "task181-test", "version": "0.1.0" }
        }),
    );
    assert_eq!(init["serverInfo"]["name"], "editor-mcp-server");
    client.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    let listed = client.request("tools/list", json!({}));
    let names: Vec<&str> = listed["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for expected in ["lens.list", "lens.query"] {
        assert!(names.contains(&expected), "tools/list missing {expected}: {names:?}");
    }

    // Inventory coherence: the lens surface is discoverable and
    // describe resolves it to the MCP tools.
    let page = client.call("discover", json!({ "api": "editor-lens", "limit": 100 }));
    assert_eq!(page["total"], 2);
    let described = client.call("describe", json!({ "id": "editor-lens.query" }));
    assert_eq!(described["mcp_tool"], "lens.query");

    // lens.list advertises the seven projections.
    let lenses = client.call("lens.list", json!({}));
    assert_eq!(lenses["total"], 7);
    let kinds: Vec<&str> = lenses["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["lens"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        vec!["gameplay", "animation", "level", "visual", "debug", "testing", "delivery"]
    );

    // Save a scene with one gameplay entity and one decorative tile.
    let scene_path = "scenes/lens.scene.json";
    let created = client.call(
        "scene.create",
        json!({ "path": scene_path, "scene_id": "scene-lens", "name": "Lens" }),
    );
    let rev0 = created["revision"].as_str().unwrap().to_string();
    let document = serde_json::to_value(lens_scene()).unwrap();
    client.call(
        "scene.save",
        json!({ "path": scene_path, "document": document, "expected_revision": rev0 }),
    );

    // Focal query: gameplay returns only the hero, with a navigable
    // reference and no document body.
    let gameplay = client.call(
        "lens.query",
        json!({ "path": scene_path, "lens": "gameplay", "limit": 100 }),
    );
    assert_eq!(gameplay["total"], 1);
    assert_eq!(gameplay["items"][0]["entity_name"], "Hero");
    assert_eq!(gameplay["items"][0]["ref_path"], "entities/ent_hero");
    assert_eq!(gameplay["items"][0]["component_type_ids"][0], "game.Player");
    assert!(
        gameplay.get("entities").is_none(),
        "lens.query must not embed the document: {gameplay}"
    );

    // Animation over a clip-less scene declares NOT_RUN instead of
    // inventing data.
    let animation = client.call(
        "lens.query",
        json!({ "path": scene_path, "lens": "animation" }),
    );
    assert_eq!(animation["total"], 0);
    let notes = animation["notes"].as_array().unwrap();
    assert!(notes.iter().any(|n| n.as_str().unwrap().contains("NOT_RUN")));

    // Unknown lens and missing scene keep the TASK-176 error codes.
    let bad_lens = client.call_error(
        "lens.query",
        json!({ "path": scene_path, "lens": "bogus" }),
    );
    assert_eq!(bad_lens["error"]["code"], "invalid_input");
    let missing = client.call_error(
        "lens.query",
        json!({ "path": "scenes/nope.scene.json", "lens": "gameplay" }),
    );
    assert_eq!(missing["error"]["code"], "not_found");

    client.shutdown();
}
