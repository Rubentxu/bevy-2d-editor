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

use editor_bevy::adapter_impls::playtest_app::BevyDocumentPlayback;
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
        Self::spawn_with(project_dir, &[])
    }

    fn spawn_with(project_dir: &Path, extra_args: &[&str]) -> Self {
        let mut child = Command::new(binary())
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
                type_id: editor_model::schema::ComponentTypeId::new("editor.Transform2D"),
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
    // 7 native tools + 7 TASK-628 runtime-session tools.
    assert_eq!(page["total"], 14);
    assert_eq!(page["items"].as_array().unwrap().len(), 3);
    let cursor = page["next_cursor"]
        .as_str()
        .expect("next_cursor on partial page")
        .to_string();
    let rest = client.call(
        "discover",
        json!({ "api": "editor-mcp", "limit": 100, "cursor": cursor }),
    );
    assert_eq!(rest["items"].as_array().unwrap().len(), 11);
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
                        type_id: editor_model::schema::ComponentTypeId::new("game.Player"),
                        values: json!({ "speed": 240.0 }),
                    },
                    ComponentInstance {
                        type_id: editor_model::schema::ComponentTypeId::new("editor.Transform2D"),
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
                    type_id: editor_model::schema::ComponentTypeId::new("editor.Sprite2D"),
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
        assert!(
            names.contains(&expected),
            "tools/list missing {expected}: {names:?}"
        );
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
        vec![
            "gameplay",
            "animation",
            "level",
            "visual",
            "debug",
            "testing",
            "delivery"
        ]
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
    assert!(
        notes
            .iter()
            .any(|n| n.as_str().unwrap().contains("NOT_RUN"))
    );

    // Unknown lens and missing scene keep the TASK-176 error codes.
    let bad_lens = client.call_error("lens.query", json!({ "path": scene_path, "lens": "bogus" }));
    assert_eq!(bad_lens["error"]["code"], "invalid_input");
    let missing = client.call_error(
        "lens.query",
        json!({ "path": "scenes/nope.scene.json", "lens": "gameplay" }),
    );
    assert_eq!(missing["error"]["code"], "not_found");

    client.shutdown();
}

/// TASK-195: expected MCP tool set re-derived INDEPENDENTLY from
/// the catalog passports (implemented + Mcp surface + no
/// MCP-not-applicable exception, names via the shared naming
/// rule, deduplicated by first occurrence).
fn expected_derived_tools() -> Vec<String> {
    use editor_protocol::{
        CapabilitySurface, mcp_tool_name_for, passport_mcp_not_applicable, passports,
    };
    let mut out: Vec<String> = Vec::new();
    for (entry, passport) in editor_protocol::CAPABILITIES.iter().zip(passports().iter()) {
        if !passport.implemented
            || !passport.surfaces.contains(&CapabilitySurface::Mcp)
            || passport_mcp_not_applicable(passport)
        {
            continue;
        }
        if let Some(tool) = mcp_tool_name_for(entry) {
            if !out.contains(&tool) {
                out.push(tool);
            }
        }
    }
    out
}

fn handshake(client: &mut McpClient) {
    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "task195-test", "version": "0.1.0" }
        }),
    );
    assert_eq!(init["serverInfo"]["name"], "editor-mcp-server");
    client.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
}

/// TASK-195 parity: `tools/list` is exactly the catalog-derived
/// set (no extras, no silent absences, no duplicates), every tool
/// declares its passport effect/permission, and read-only
/// annotations agree with the passport effects.
#[test]
fn mcp_stdio_catalog_derived_surface() {
    let tmp = TempDir::new("derived");
    let project = tmp.path().join("project");
    let mut client = McpClient::spawn(&project);
    handshake(&mut client);

    let listed = client.request("tools/list", json!({}));
    let tools = listed["tools"].as_array().expect("tools array");
    let names: Vec<String> = tools
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    let mut deduped = names.clone();
    deduped.sort();
    deduped.dedup();
    assert_eq!(names.len(), deduped.len(), "duplicate tools: {names:?}");

    let expected = expected_derived_tools();
    let mut sorted_names = names.clone();
    sorted_names.sort();
    let mut sorted_expected = expected.clone();
    sorted_expected.sort();
    assert_eq!(
        sorted_names, sorted_expected,
        "tools/list must equal the catalog-derived MCP set"
    );
    // Spot-check the previously hand-listed divergences are gone:
    // TASK-192/193 ops are present, declared exceptions are not.
    for present in [
        "entity.create",
        "logic.create",
        "anim.assign",
        "capabilities.list",
    ] {
        assert!(
            names.iter().any(|n| n == present),
            "missing derived tool {present}"
        );
    }
    assert!(
        !names.iter().any(|n| n == "scene.open"),
        "scene.open is a declared MCP exception and must not be served"
    );

    // Every description declares effect + permission; annotations
    // mirror the passport read effect.
    for tool in tools {
        let description = tool["description"].as_str().unwrap_or_default();
        assert!(
            description.contains("effect:") && description.contains("permission:"),
            "tool {} must declare effect/permission: {description}",
            tool["name"]
        );
    }
    let scene_get = tools.iter().find(|t| t["name"] == "scene.get").unwrap();
    assert_eq!(scene_get["annotations"]["readOnlyHint"], Value::Bool(true));
    let entity_create = tools.iter().find(|t| t["name"] == "entity.create").unwrap();
    assert_eq!(
        entity_create["annotations"]["readOnlyHint"],
        Value::Bool(false)
    );
    assert_eq!(
        entity_create["annotations"]["openWorldHint"],
        Value::Bool(false)
    );

    // describe exposes the passport and the declared exception.
    let described = client.call("describe", json!({ "id": "entity.create" }));
    assert_eq!(described["mcp_tool"], "entity.create");
    assert_eq!(described["effect"], "external-write");
    assert_eq!(described["required_permission"], "project.external-write");
    let open = client.call("describe", json!({ "id": "scene.open" }));
    assert!(
        open["mcp_tool"].is_null(),
        "scene.open has no MCP tool: {open}"
    );
    assert!(
        open["exception"]
            .as_str()
            .unwrap_or_default()
            .starts_with("MCP/CodeMode not applicable:"),
        "scene.open exception must declare MCP non-applicability: {open}"
    );

    client.shutdown();
}

/// TASK-195: TASK-192/193 operations invoked through real MCP
/// stdio against a temp store, with CLI-equivalent structured
/// errors (same codes the scene CLI produces for the same work).
#[test]
fn mcp_stdio_authoring_and_logic_ops() {
    let tmp = TempDir::new("authoring");
    let project = tmp.path().join("project");
    let mut client = McpClient::spawn(&project);
    handshake(&mut client);

    let scene_path = "scenes/main.scene.json";
    client.call(
        "scene.create",
        json!({ "path": scene_path, "scene_id": "scene-main", "name": "Main" }),
    );

    // B06: entity.create with a component (defaults materialize).
    let created = client.call(
        "entity.create",
        json!({
            "path": scene_path,
            "id": "hero",
            "name": "Hero",
            "components": [{
                "type_id": "editor.Transform2D",
                "values": { "translation": { "x": 1.0, "y": 2.0 } }
            }]
        }),
    );
    assert_eq!(created["entity_count"], 1);
    let got = client.call("entity.get", json!({ "path": scene_path, "id": "hero" }));
    assert_eq!(got["entity"]["name"], "Hero");
    let values = &got["entity"]["components"][0]["values"];
    assert_eq!(values["translation"]["x"], json!(1.0));

    // B06 edit through the same dispatch the CLI runs.
    client.call(
        "component.set_field",
        json!({
            "path": scene_path,
            "entity_id": "hero",
            "type_id": "editor.Transform2D",
            "field_path": "translation.x",
            "value": 42
        }),
    );
    let got = client.call("entity.get", json!({ "path": scene_path, "id": "hero" }));
    assert_eq!(
        got["entity"]["components"][0]["values"]["translation"]["x"],
        json!(42)
    );

    // B07: logic graph create/add/connect/validate/bind via MCP.
    let graph = client.call("logic.create", json!({ "logical_path": "logic/jump" }));
    assert_eq!(graph["logical_path"], "logic/jump");
    client.call(
        "logic.add_node",
        json!({
            "logical_path": "logic/jump",
            "node_id": "key",
            "node_type_id": "sensor.key_pressed",
            "field_values": { "key": "Space" }
        }),
    );
    client.call(
        "logic.add_node",
        json!({
            "logical_path": "logic/jump",
            "node_id": "impulse",
            "node_type_id": "actuator.apply_impulse",
            "field_values": { "direction": "up", "force": 3 }
        }),
    );
    client.call(
        "logic.connect",
        json!({
            "logical_path": "logic/jump",
            "from_node": "key",
            "from_port": "pressed",
            "to_node": "impulse",
            "to_port": "activate"
        }),
    );
    let validation = client.call("logic.validate", json!({ "logical_path": "logic/jump" }));
    assert_eq!(validation["valid"], Value::Bool(true));
    client.call(
        "logic.bind",
        json!({ "path": scene_path, "entity_id": "hero", "logical_path": "logic/jump" }),
    );

    // The store on disk carries both results (CLI format).
    let scene_doc: Value =
        serde_json::from_slice(&std::fs::read(project.join(scene_path)).unwrap()).unwrap();
    assert_eq!(scene_doc["entities"][0]["name"], "Hero");
    assert_eq!(
        scene_doc["entities"][0]["components"][0]["values"]["translation"]["x"],
        json!(42)
    );
    let logic_doc: Value = serde_json::from_slice(
        &std::fs::read(project.join("logic_graphs/logic/jump.logic.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(logic_doc["nodes"].as_array().unwrap().len(), 2);
    assert_eq!(logic_doc["edges"][0]["to_port"], "activate");

    // Structured-error equivalence with the CLI dispatch.
    let missing_scene = client.call_error(
        "entity.create",
        json!({ "path": "scenes/nope.scene.json", "id": "x", "name": "X" }),
    );
    assert_eq!(missing_scene["error"]["code"], "not_found");
    let bogus_node = client.call_error(
        "logic.add_node",
        json!({
            "logical_path": "logic/jump",
            "node_id": "bogus",
            "node_type_id": "sensor.nope"
        }),
    );
    assert_eq!(bogus_node["error"]["code"], "invalid_input");
    let unknown_tool = client.call_error("bogus.tool", json!({}));
    assert_eq!(unknown_tool["error"]["code"], "invalid_input");
    let unknown_arg = client.call_error(
        "entity.get",
        json!({ "path": scene_path, "id": "hero", "bogus": 1 }),
    );
    assert_eq!(unknown_arg["error"]["code"], "invalid_input");

    client.shutdown();
}

/// TASK-195: `--read-only` makes the declared permissions
/// effective: writes are refused with `permission_denied` before
/// execution; reads keep working on the same store.
#[test]
fn mcp_stdio_read_only_refuses_writes() {
    let tmp = TempDir::new("readonly");
    let project = tmp.path().join("project");
    let scene_path = "scenes/main.scene.json";
    {
        let mut writer = McpClient::spawn(&project);
        handshake(&mut writer);
        writer.call(
            "scene.create",
            json!({ "path": scene_path, "scene_id": "scene-main", "name": "Main" }),
        );
        writer.shutdown();
    }
    let mut client = McpClient::spawn_with(&project, &["--read-only"]);
    handshake(&mut client);

    let got = client.call("scene.get", json!({ "path": scene_path }));
    assert_eq!(got["entity_count"], 0);
    let refused = client.call_error(
        "entity.create",
        json!({ "path": scene_path, "id": "hero", "name": "Hero" }),
    );
    assert_eq!(refused["error"]["code"], "permission_denied");
    let refused_scene = client.call_error(
        "scene.create",
        json!({ "path": "scenes/other.scene.json", "scene_id": "other" }),
    );
    assert_eq!(refused_scene["error"]["code"], "permission_denied");

    client.shutdown();
}

/// TASK-302: the `--read-only` gate is fail-closed. A tool with
/// no passport in the catalog derivation must be refused with
/// `permission_denied` before dispatch (a catalog regression
/// that dropped a write tool's passport must not reopen writes
/// under `--read-only`); tools whose passport effect is `read`
/// keep working on the same server.
#[test]
fn mcp_stdio_read_only_refuses_tool_without_passport() {
    let tmp = TempDir::new("readonly-nopassport");
    let project = tmp.path().join("project");
    let scene_path = "scenes/main.scene.json";
    {
        let mut writer = McpClient::spawn(&project);
        handshake(&mut writer);
        writer.call(
            "scene.create",
            json!({ "path": scene_path, "scene_id": "scene-main", "name": "Main" }),
        );
        writer.shutdown();
    }

    // The regression name must really have no passport: it stays
    // outside the independently re-derived catalog tool set.
    let no_passport_tool = "write.without_passport";
    assert!(
        !expected_derived_tools()
            .iter()
            .any(|t| t == no_passport_tool),
        "{no_passport_tool} must stay outside the derived catalog set"
    );

    let mut client = McpClient::spawn_with(&project, &["--read-only"]);
    handshake(&mut client);

    let refused = client.call_error(no_passport_tool, json!({ "path": scene_path }));
    assert_eq!(refused["error"]["code"], "permission_denied", "{refused}");
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("no catalog passport"),
        "fail-closed refusal must name the missing passport: {refused}"
    );

    // Read-passport tools keep working under `--read-only`.
    let got = client.call("scene.get", json!({ "path": scene_path }));
    assert_eq!(got["entity_count"], 0);
    let page = client.call("discover", json!({ "api": "editor-mcp", "limit": 1 }));
    assert_eq!(page["items"].as_array().unwrap().len(), 1);

    client.shutdown();
}

/// TASK-254: `playtest.*` MCP tools over the shared replay core.
/// Read tools pass under `--read-only`; the correction tool
/// stages a proposal but requires write permission — and even
/// then never applies it.
#[test]
fn mcp_stdio_playtest_tools() {
    use gameplay_runtime::{
        REFERENCE_LAB_FINGERPRINT, ReplayRecorder, TickInput, build_reference_lab_app,
        reference_tick_dt,
    };
    let mut app = build_reference_lab_app();
    let mut recorder = ReplayRecorder::new(REFERENCE_LAB_FINGERPRINT, reference_tick_dt());
    for input in [TickInput::NONE, TickInput::RIGHT, TickInput::NONE] {
        recorder.record_tick(&mut app, input);
    }
    let replay = recorder.finish_with_app(&app).expect("recording finishes");
    let intact_text = replay.to_json();
    let mut tampered = replay.clone();
    tampered.ticks[1].input = TickInput::LEFT;
    let tampered_text = tampered.to_json();

    let tmp = TempDir::new("playtest");
    let project = tmp.path().join("project");
    let mut client = McpClient::spawn(&project);
    handshake(&mut client);

    let verified = client.call("playtest.verify", json!({ "replay": intact_text }));
    assert_eq!(verified["outcome"], "verified", "{verified}");
    assert_eq!(verified["tool"], "playtest.verify");

    let diverged = client.call(
        "playtest.verify",
        json!({ "replay": tampered_text.clone() }),
    );
    assert_eq!(diverged["outcome"], "diverged", "{diverged}");
    assert_eq!(diverged["first_divergent_tick"], 1);

    let inspected = client.call(
        "playtest.inspect",
        json!({ "replay": tampered_text.clone(), "tick": 1 }),
    );
    assert_eq!(inspected["recorded_tick"]["tick"], 1, "{inspected}");

    let document = json!({
        "version": "0.1",
        "scene_id": "scene-playtest",
        "name": "Playtest",
        "entities": [{
            "id": "ent-player",
            "name": "Player",
            "components": [{
                "type_id": "editor.Transform2D",
                "values": { "translation": { "x": 0.0, "y": 26.0 } }
            }]
        }]
    });
    let proposed = client.call(
        "playtest.propose_correction",
        json!({ "replay": tampered_text, "document": document, "submitted_at_ms": 1700000000000u64 }),
    );
    assert_eq!(proposed["applied"], false, "{proposed}");
    // TASK-268: tamper after a verified prefix refuses typed.
    assert_eq!(proposed["correction"]["status"], "refused", "{proposed}");
    assert_eq!(
        proposed["correction"]["code"], "insufficient_evidence",
        "{proposed}"
    );
    assert_eq!(
        proposed["diagnosis"]["observation"]["entity_id"], "ent-player",
        "{proposed}"
    );

    let bad = client.call_error("playtest.verify", json!({ "replay": "{not json" }));
    assert!(
        bad["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("invalid_format")),
        "typed code rides in the message: {bad}"
    );

    client.shutdown();

    // Under --read-only the read tools still work; the
    // (write-effect) correction tool is refused by permission.
    let mut reader = McpClient::spawn_with(&project, &["--read-only"]);
    handshake(&mut reader);
    let verified_ro = reader.call("playtest.verify", json!({ "replay": intact_text }));
    assert_eq!(verified_ro["outcome"], "verified");
    let refused = reader.call_error(
        "playtest.propose_correction",
        json!({ "replay": intact_text, "document": { "version": "0.1", "scene_id": "s", "name": "S", "entities": [] } }),
    );
    assert_eq!(refused["error"]["code"], "permission_denied", "{refused}");
    reader.shutdown();
}

/// TASK-267: `playtest.verify`/`inspect` over a real user
/// project (the committed Composition Lab scene + WIN script):
/// with the `document` argument the recording verifies with
/// its document-derived fingerprint; without it, the same
/// recording is foreign to the reference Lab world and fails
/// typed — never an empty PASS.
#[test]
fn mcp_stdio_playtest_tools_verify_document_project() {
    use gameplay_runtime::TickInput;
    let root =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/composition-lab");
    let scene_text = std::fs::read_to_string(root.join("scenes/composition-lab.scene.json"))
        .expect("committed scene readable");
    let document: Value = serde_json::from_str(&scene_text).expect("scene JSON parses");
    let doc: editor_model::SceneDocument =
        serde_json::from_value(document.clone()).expect("scene parses as a document");
    let script_text =
        std::fs::read_to_string(root.join("scripts/win.txt")).expect("win script readable");
    let inputs: Vec<TickInput> = script_text
        .split_whitespace()
        .map(|tok| match tok {
            "L" => TickInput::LEFT,
            "R" => TickInput::RIGHT,
            "RJ" => TickInput {
                left: false,
                right: true,
                jump: true,
            },
            other => panic!("unexpected win script token {other}"),
        })
        .collect();
    let replay =
        editor_application::playtest::record_document_replay(&doc, &inputs, &BevyDocumentPlayback)
            .expect("document recording finishes");
    let replay_text = replay.to_json();

    let tmp = TempDir::new("playtest-doc");
    let project = tmp.path().join("project");
    let mut client = McpClient::spawn(&project);
    handshake(&mut client);

    let verified = client.call(
        "playtest.verify",
        json!({ "replay": replay_text, "document": document }),
    );
    assert_eq!(verified["outcome"], "verified", "{verified}");
    assert_eq!(verified["tool"], "playtest.verify");
    assert_eq!(verified["world"]["kind"], "document", "{verified}");
    assert_eq!(
        verified["world"]["fingerprint"], replay.header.world_fingerprint,
        "{verified}"
    );
    assert_eq!(verified["ticks_verified"], 19, "{verified}");

    let inspected = client.call(
        "playtest.inspect",
        json!({ "replay": replay_text, "document": document, "tick": 3 }),
    );
    assert_eq!(inspected["playback"]["status"], "verified", "{inspected}");
    assert_eq!(inspected["world"]["kind"], "document", "{inspected}");

    // Without the document the recording is foreign to the
    // default reference Lab world: typed refusal, not a PASS.
    let foreign = client.call_error("playtest.verify", json!({ "replay": replay_text }));
    assert!(
        foreign["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("world_mismatch")),
        "typed world_mismatch: {foreign}"
    );

    client.shutdown();
}

/// TASK-330: canonical payload caps (`editor_model::limits`)
/// with the exact error shape the SDK server must mirror.
/// Same generated fixtures as the SDK parity test
/// (`sdk_persistent_server::playtest_payload_caps_match_mcp`):
/// a replay one byte over 8 MiB and a document whose encoded
/// form exceeds 1 MiB — identical `invalid_input` code and
/// byte-identical message expected on both servers.
#[test]
fn mcp_stdio_playtest_payload_caps() {
    let oversized_replay = "a".repeat(editor_model::MAX_REPLAY_BYTES + 1);
    let oversized_document = json!({
        "version": "0.1",
        "scene_id": "scene-oversized",
        "name": "x".repeat(editor_model::MAX_DOCUMENT_BYTES),
        "entities": [],
    });
    let document_bytes = serde_json::to_vec(&oversized_document).unwrap().len();
    assert!(document_bytes > editor_model::MAX_DOCUMENT_BYTES);

    let tmp = TempDir::new("payload-caps");
    let project = tmp.path().join("project");
    let mut client = McpClient::spawn(&project);
    handshake(&mut client);

    let replay = client.call_error("playtest.verify", json!({ "replay": oversized_replay }));
    assert_eq!(replay["error"]["code"], "invalid_input", "{replay}");
    assert_eq!(
        replay["error"]["message"],
        format!(
            "replay is {} bytes, over the {} byte limit",
            editor_model::MAX_REPLAY_BYTES + 1,
            editor_model::MAX_REPLAY_BYTES
        ),
        "{replay}"
    );

    let document = client.call_error(
        "playtest.verify",
        json!({ "replay": "{}", "document": oversized_document }),
    );
    assert_eq!(document["error"]["code"], "invalid_input", "{document}");
    assert_eq!(
        document["error"]["message"],
        format!(
            "scene document is {document_bytes} bytes, over the {} byte limit",
            editor_model::MAX_DOCUMENT_BYTES
        ),
        "{document}"
    );

    client.shutdown();
}

/// TASK-419: `anim.assign` forwards `auto_play` to the CLI
/// (`--auto-play <bool>`) and `anim.clip_remove` cascades, through
/// real MCP stdio — the same envelopes the CLI/SDK produce.
#[test]
fn mcp_stdio_anim_assign_autoplay_and_clip_remove_cascade() {
    let tmp = TempDir::new("anim419");
    let project = tmp.path().join("project");
    let mut client = McpClient::spawn(&project);
    handshake(&mut client);

    let scene_path = "scenes/main.scene.json";
    client.call(
        "scene.create",
        json!({ "path": scene_path, "scene_id": "scene-main", "name": "Main" }),
    );
    client.call(
        "entity.create",
        json!({
            "path": scene_path,
            "id": "hero",
            "name": "Hero",
            "components": [{
                "type_id": "editor.Sprite2D",
                "values": { "asset": "hero.png" }
            }]
        }),
    );
    client.call(
        "anim.clip_upsert",
        json!({
            "path": scene_path,
            "clip": {
                "name": "walk",
                "frames": [{ "x": 0, "y": 0, "w": 64, "h": 64 }],
                "frame_duration_ms": 200,
                "loop": true
            }
        }),
    );

    // auto_play=false must reach the CLI as `--auto-play false`
    // (BoolValue rendering), not as an omitted bare flag.
    let assigned = client.call(
        "anim.assign",
        json!({
            "path": scene_path,
            "entity_id": "hero",
            "clip_name": "walk",
            "auto_play": false
        }),
    );
    assert_eq!(assigned["clip"], json!("walk"));
    assert_eq!(assigned["clip_auto_play"], json!(false));
    assert_eq!(assigned["previous_clip_auto_play"], Value::Null);

    let scene_doc: Value =
        serde_json::from_slice(&std::fs::read(project.join(scene_path)).unwrap()).unwrap();
    let sprite = &scene_doc["entities"][0]["components"][0]["values"];
    assert_eq!(sprite["clip"], json!("walk"));
    assert_eq!(sprite["clip_auto_play"], json!(false));

    // A non-boolean auto_play is rejected by the MCP layer itself.
    let bad = client.call_error(
        "anim.assign",
        json!({
            "path": scene_path,
            "entity_id": "hero",
            "clip_name": "walk",
            "auto_play": "yes"
        }),
    );
    assert_eq!(bad["error"]["code"], "invalid_input", "{bad}");

    // Remove cascades through MCP exactly like the CLI.
    let removed = client.call(
        "anim.clip_remove",
        json!({ "path": scene_path, "name": "walk" }),
    );
    assert_eq!(removed["linked_entities"], json!(["hero"]));
    assert_eq!(removed["previous_autoplays"], json!({ "hero": false }));
    let scene_doc: Value =
        serde_json::from_slice(&std::fs::read(project.join(scene_path)).unwrap()).unwrap();
    let sprite = &scene_doc["entities"][0]["components"][0]["values"];
    assert!(sprite.get("clip").is_none(), "clip key removed: {sprite}");
    assert!(
        sprite.get("clip_auto_play").is_none(),
        "clip_auto_play key removed: {sprite}"
    );

    client.shutdown();
}

// ─── TASK-588: typed game operations over real MCP stdio ───────
//
// The catalog-derived `game.*` tools delegate to the same
// `game_build_cli::execute` core as CLI/SDK (TASK-587): receipts
// (plan fingerprint, build_id) must match the direct CLI dispatch
// for the same project, mutating verbs need separate startup
// permissions, and the authorized project is fixed at startup.

const GAME_ALL_FLAGS: &[&str] = &[
    "--allow-game-build",
    "--allow-game-play",
    "--allow-game-stop",
    "--allow-game-cancel",
    "--allow-game-export",
];

/// Buildable project fixture (plan-clean scene + in-project
/// sleep-script player template answering `--help` as
/// play-window, the TASK-587 test pattern).
fn write_game_project(root: &Path, name: &str) -> PathBuf {
    let project = root.join("project");
    std::fs::create_dir_all(project.join("scenes")).unwrap();
    std::fs::create_dir_all(project.join("resources")).unwrap();
    std::fs::create_dir_all(project.join("tpl")).unwrap();
    std::fs::write(
        project.join("project.json"),
        format!(
            "{{\"version\":\"0.1\",\"name\":\"{name}\",\"scenes\":[\"main\"],\"active_scene\":\"main\"}}"
        ),
    )
    .unwrap();
    std::fs::write(
        project.join("scenes/main.scene.json"),
        b"{\"version\":\"0.1\",\"scene_id\":\"main\",\"name\":\"Main\",\"entities\":[{\"id\":\"p\",\"local_id\":\"p\",\"name\":\"Player\",\"components\":[{\"type_id\":\"editor.Transform2D\",\"values\":{\"x\":0,\"y\":0}},{\"type_id\":\"editor.Sprite2D\",\"values\":{\"asset\":\"hero.png\"}}]}]}\n",
    )
    .unwrap();
    std::fs::write(project.join("resources/hero.png"), b"png-bytes").unwrap();
    let template = project.join("tpl/player");
    std::fs::write(
        &template,
        "#!/bin/sh\nif [ \"$1\" = \"--help\" ]; then echo \"play-window fake\"; exit 0; fi\nexec sleep 30\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&template, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    project
}

fn pid_alive(pid: u64) -> bool {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return false;
    };
    let Some(close) = stat.rfind(')') else {
        return true;
    };
    stat[close + 2..].split_whitespace().next() != Some("Z")
}

fn wait_pid_dead(pid: u64) {
    for _ in 0..60 {
        if !pid_alive(pid) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("pid {pid} still alive (orphan played process)");
}

/// Kills the played pid on drop so a panicking test never leaves
/// a `sleep 30` orphan behind.
struct PidGuard(u64);

impl Drop for PidGuard {
    fn drop(&mut self) {
        let _ = Command::new("kill").arg(self.0.to_string()).status();
    }
}

fn game_cli(args: &[&str]) -> (i32, Value) {
    let result = editor_application::doctor::game_build_cli::execute(
        args.iter().map(|s| s.to_string()).collect(),
    );
    // TASK-605: a blocked plan exits 1 on stdout (successful
    // envelope); prefer whichever stream carries the JSON.
    let text = if !result.stdout.trim().is_empty() {
        &result.stdout
    } else {
        &result.stderr
    };
    (
        result.exit_code,
        serde_json::from_str(text.trim()).unwrap_or(Value::Null),
    )
}

/// TASK-588 AC#2/#3 evidence over real stdio, two projects:
/// plan -> build -> retry (same build_id, no duplicate build)
/// -> export -> verify, receipts equal to the direct CLI
/// dispatch, wrong-project and absolute-path refusals.
#[test]
fn mcp_stdio_game_ops_plan_build_export_verify_two_projects() {
    let tmp = TempDir::new("game588");
    let root_a = tmp.path().join("a");
    let root_b = tmp.path().join("b");
    let project_a = write_game_project(&root_a, "Alpha Game");
    let project_b = write_game_project(&root_b, "Beta Game");

    let mut client_a = McpClient::spawn_with(&project_a, GAME_ALL_FLAGS);
    handshake(&mut client_a);

    let plan = client_a.call("game.plan", json!({ "template": "tpl/player" }));
    assert_eq!(plan["ok"], true, "{plan}");
    assert_eq!(plan["operation"], "plan");
    assert_eq!(plan["phase"], "planned", "{plan}");
    let fingerprint_a = plan["identity"]["revision"].as_str().unwrap().to_string();
    assert_eq!(plan["fingerprint"], fingerprint_a);

    let build_args = json!({
        "out_dir": "dist-game",
        "template": "tpl/player",
        "expected_revision": fingerprint_a,
        "ops_dir": "ops",
    });
    let built = client_a.call("game.build", build_args.clone());
    assert_eq!(built["phase"], "built", "{built}");
    let build_id_a = built["identity"]["build_id"].as_str().unwrap().to_string();
    assert_eq!(built["build_info_sha256"], build_id_a);
    let build_info_path = root_a.join("dist-game/BUILD-INFO.json");
    let build_info_before = std::fs::read(&build_info_path).unwrap();

    // Retry of the same managed build: identical receipt, the
    // existing build folder is not duplicated or re-identified.
    let rebuilt = client_a.call("game.build", build_args);
    assert_eq!(rebuilt["identity"]["build_id"], build_id_a, "{rebuilt}");
    assert_eq!(
        std::fs::read(&build_info_path).unwrap(),
        build_info_before,
        "retry must reproduce the same BUILD-INFO, not a second build"
    );

    let exported = client_a.call(
        "game.export",
        json!({ "build_dir": "dist-game", "out": "game.tar.gz", "id": build_id_a }),
    );
    assert_eq!(exported["phase"], "exported", "{exported}");
    assert_eq!(exported["identity"]["build_id"], build_id_a);

    let verified = client_a.call("game.verify", json!({ "tar": "game.tar.gz" }));
    assert_eq!(verified["status"], "verified_on_this_host", "{verified}");
    assert_eq!(verified["identity"]["build_id"], build_id_a);

    // Same receipts through the direct CLI/SDK core.
    let (code, cli_plan) = game_cli(&[
        "plan",
        "--project-dir",
        project_a.to_str().unwrap(),
        "--template",
        project_a.join("tpl/player").to_str().unwrap(),
    ]);
    assert_eq!(code, 0);
    assert_eq!(cli_plan["identity"]["revision"], fingerprint_a);
    let (code, cli_verify) = game_cli(&[
        "verify",
        "--tar",
        root_a.join("game.tar.gz").to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "{cli_verify}");
    assert_eq!(cli_verify["identity"]["build_id"], build_id_a);

    // Wrong project: this server is authorized for A only.
    let wrong = client_a.call_error(
        "game.plan",
        json!({ "template": "tpl/player", "project_dir": project_b.to_str().unwrap() }),
    );
    assert_eq!(wrong["error"]["code"], "invalid_input", "{wrong}");
    assert!(
        wrong["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("different project"),
        "{wrong}"
    );

    // Absolute output paths are refused on the MCP surface.
    let absolute = client_a.call_error(
        "game.build",
        json!({ "out_dir": "/tmp/evil-out", "template": "tpl/player" }),
    );
    assert_eq!(absolute["error"]["code"], "invalid_input", "{absolute}");
    assert!(
        absolute["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("relative"),
        "{absolute}"
    );
    client_a.shutdown();

    // Second real project over its own stdio server: distinct
    // fingerprint and build_id, same composed flow.
    let mut client_b = McpClient::spawn_with(&project_b, GAME_ALL_FLAGS);
    handshake(&mut client_b);
    let plan_b = client_b.call("game.plan", json!({ "template": "tpl/player" }));
    let fingerprint_b = plan_b["identity"]["revision"].as_str().unwrap().to_string();
    assert_ne!(fingerprint_b, fingerprint_a);
    let built_b = client_b.call(
        "game.build",
        json!({
            "out_dir": "dist-game",
            "template": "tpl/player",
            "expected_revision": fingerprint_b,
            "ops_dir": "ops",
        }),
    );
    let build_id_b = built_b["identity"]["build_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(build_id_b, build_id_a);
    // B has no tar yet: an integrity error from the shared core,
    // not a permission refusal — reads need no game flag, and the
    // project stayed buildable above.
    let no_tar = client_b.call_error("game.verify", json!({ "tar": "game.tar.gz" }));
    assert_ne!(no_tar["error"]["code"], "permission_denied", "{no_tar}");
    client_b.shutdown();
}

/// TASK-588 AC#1: mutating game verbs need SEPARATE startup
/// permissions; denial carries `next_action`. Reads
/// (plan/status/verify) work with no game flag. Discovery by
/// intention reports effective capacity per operation.
#[test]
fn mcp_stdio_game_permissions_are_separate() {
    let tmp = TempDir::new("game588-perm");
    let root = tmp.path().join("a");
    let project = write_game_project(&root, "Perm Game");

    // A tar built by the direct CLI core, for the read path.
    let out = root.join("dist-game");
    let (code, built) = game_cli(&[
        "build",
        "--project-dir",
        project.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--template",
        project.join("tpl/player").to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "{built}");
    let (code, _) = game_cli(&[
        "export",
        "--build-dir",
        out.to_str().unwrap(),
        "--out",
        root.join("game.tar.gz").to_str().unwrap(),
    ]);
    assert_eq!(code, 0);

    let mut client = McpClient::spawn(&project);
    handshake(&mut client);

    // Reads need no flag.
    let plan = client.call("game.plan", json!({ "template": "tpl/player" }));
    assert_eq!(plan["phase"], "planned", "{plan}");
    let status = client.call("game.status", json!({}));
    assert_eq!(status["phase"], "not_running", "{status}");
    let verified = client.call("game.verify", json!({ "tar": "game.tar.gz" }));
    assert_eq!(verified["status"], "verified_on_this_host", "{verified}");

    // Each mutating verb denied with its OWN permission + flag.
    for (tool, args, permission, flag) in [
        (
            "game.build",
            json!({ "out_dir": "dist-2", "template": "tpl/player" }),
            "project.game.build",
            "--allow-game-build",
        ),
        (
            "game.play",
            json!({ "build_dir": "dist-game" }),
            "project.game.play",
            "--allow-game-play",
        ),
        (
            "game.stop",
            json!({}),
            "project.game.stop",
            "--allow-game-stop",
        ),
        (
            "game.cancel",
            json!({}),
            "project.game.cancel",
            "--allow-game-cancel",
        ),
        (
            "game.export",
            json!({ "build_dir": "dist-game", "out": "x.tar.gz" }),
            "project.game.export",
            "--allow-game-export",
        ),
    ] {
        let refused = client.call_error(tool, args);
        assert_eq!(
            refused["error"]["code"], "permission_denied",
            "{tool}: {refused}"
        );
        assert_eq!(
            refused["error"]["required_permission"], permission,
            "{tool}"
        );
        assert!(
            refused["error"]["next_action"]
                .as_str()
                .unwrap_or_default()
                .contains(flag),
            "{tool} denial must name its flag: {refused}"
        );
    }
    assert!(!root.join("dist-2").exists(), "denied build wrote nothing");

    // Discovery by intention: compact game subset + effective
    // capacity under this server (build not granted, plan is).
    let discovered = client.call("discover", json!({ "intent": "build-game", "limit": 10 }));
    let items = discovered["items"].as_array().unwrap();
    assert_eq!(items.len(), 5, "{discovered}");
    assert!(
        items
            .iter()
            .all(|i| i["id"].as_str().unwrap().starts_with("game."))
    );
    let build_item = items.iter().find(|i| i["id"] == "game.build").unwrap();
    assert_eq!(build_item["effective"], false);
    assert_eq!(build_item["required_permission"], "project.game.build");
    assert!(
        build_item["next_action"]
            .as_str()
            .unwrap_or_default()
            .contains("--allow-game-build"),
        "{build_item}"
    );
    let plan_item = items.iter().find(|i| i["id"] == "game.plan").unwrap();
    assert_eq!(plan_item["effective"], true);
    client.shutdown();

    // Granting build alone does not unlock export (separate).
    let mut client = McpClient::spawn_with(&project, &["--allow-game-build"]);
    handshake(&mut client);
    let built = client.call(
        "game.build",
        json!({ "out_dir": "dist-2", "template": "tpl/player" }),
    );
    assert_eq!(built["phase"], "built", "{built}");
    let refused = client.call_error(
        "game.export",
        json!({ "build_dir": "dist-2", "out": "x.tar.gz" }),
    );
    assert_eq!(refused["error"]["code"], "permission_denied", "{refused}");
    assert_eq!(
        refused["error"]["required_permission"],
        "project.game.export"
    );
    client.shutdown();
}

/// TASK-605 AC#1+#3 over real stdio: the same blocked plan
/// (incomplete project: active scene `ghost` is not among the
/// declared scenes) keeps its causes and identity on MCP
/// exactly as the CLI core reports them — a successful tool
/// result with `phase: "blocked"`, never a bare store error —
/// while an infrastructure failure stays a tool error. Under
/// `--read-only` the blocked plan still answers (and leaves no
/// build) and `game.build` is refused without effects.
#[test]
fn mcp_stdio_blocked_plan_preserves_diagnosis_and_readonly_refuses_build() {
    let tmp = TempDir::new("game605-blocked");
    let root = tmp.path().join("a");
    let project = write_game_project(&root, "Blocked Game");
    std::fs::write(
        project.join("project.json"),
        "{\"version\":\"0.1\",\"name\":\"Blocked Game\",\"scenes\":[\"main\"],\"active_scene\":\"ghost\"}",
    )
    .unwrap();

    // CLI core receipt for the same project/template.
    let (code, cli_plan) = game_cli(&[
        "plan",
        "--project-dir",
        project.to_str().unwrap(),
        "--template",
        project.join("tpl/player").to_str().unwrap(),
    ]);
    assert_eq!(code, 1, "blocked CLI plan exits 1: {cli_plan}");
    assert_eq!(cli_plan["phase"], "blocked", "{cli_plan}");
    let cli_revision = cli_plan["identity"]["revision"]
        .as_str()
        .unwrap()
        .to_string();
    let cli_codes: Vec<String> = cli_plan["plan"]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap().to_string())
        .collect();
    assert!(cli_codes.iter().any(|c| c == "invalid_start_scene"));

    let mut client = McpClient::spawn_with(&project, GAME_ALL_FLAGS);
    handshake(&mut client);
    let plan = client.call("game.plan", json!({ "template": "tpl/player" }));
    assert_eq!(plan["ok"], true, "{plan}");
    assert_eq!(plan["tool"], "game.plan", "{plan}");
    assert_eq!(plan["phase"], "blocked", "{plan}");
    assert_eq!(plan["blocked"], true, "{plan}");
    assert_eq!(plan["next_action"], "fix_plan", "{plan}");
    assert_eq!(plan["identity"]["revision"], cli_revision, "{plan}");
    assert_eq!(plan["fingerprint"], cli_revision, "{plan}");
    let mcp_codes: Vec<String> = plan["plan"]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(mcp_codes, cli_codes, "MCP causes must equal CLI causes");

    // Infrastructure/input failure stays an error, distinguishable
    // from the blocked outcome above.
    let infra = client.call_error("game.plan", json!({ "template": "tpl/nope" }));
    assert_eq!(infra["error"]["code"], "invalid_input", "{infra}");
    client.shutdown();
    assert!(
        !root.join("dist-game").exists(),
        "blocked plan must not leave a build"
    );

    // No write authorization (--read-only): plan still diagnoses,
    // build is refused and leaves nothing behind.
    let mut readonly = McpClient::spawn_with(&project, &["--read-only"]);
    handshake(&mut readonly);
    let ro_plan = readonly.call("game.plan", json!({ "template": "tpl/player" }));
    assert_eq!(ro_plan["phase"], "blocked", "{ro_plan}");
    assert_eq!(ro_plan["identity"]["revision"], cli_revision, "{ro_plan}");
    let refused = readonly.call_error(
        "game.build",
        json!({ "out_dir": "dist-game", "template": "tpl/player" }),
    );
    assert_eq!(refused["error"]["code"], "permission_denied", "{refused}");
    readonly.shutdown();
    assert!(
        !root.join("dist-game").exists(),
        "refused build must have no effects (no output folder)"
    );
}

/// TASK-588 play/stop/cancel over MCP: idempotent play retry,
/// cancel denied without its own flag (session untouched),
/// cancel with the flag ends exactly that managed operation.
#[test]
fn mcp_stdio_game_play_stop_cancel() {
    let tmp = TempDir::new("game588-play");
    let root = tmp.path().join("a");
    let project = write_game_project(&root, "Play Game");
    let out = root.join("dist-game");
    let (code, built) = game_cli(&[
        "build",
        "--project-dir",
        project.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--template",
        project.join("tpl/player").to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "{built}");

    let mut client = McpClient::spawn_with(&project, &["--allow-game-play"]);
    handshake(&mut client);
    let played = client.call(
        "game.play",
        json!({ "build_dir": "dist-game", "ops_dir": "ops" }),
    );
    assert_eq!(played["phase"], "running", "{played}");
    let pid = played["identity"]["pid"].as_u64().unwrap();
    let operation_id = played["identity"]["operation_id"]
        .as_str()
        .unwrap()
        .to_string();
    let _guard = PidGuard(pid);
    assert!(pid_alive(pid));

    // Retry without duplicating the managed session.
    let again = client.call(
        "game.play",
        json!({ "build_dir": "dist-game", "ops_dir": "ops" }),
    );
    assert_eq!(again["idempotent"], true, "{again}");
    assert_eq!(again["identity"]["operation_id"], operation_id);
    assert_eq!(again["identity"]["pid"], pid);

    let status = client.call("game.status", json!({ "ops_dir": "ops" }));
    assert_eq!(status["phase"], "running", "{status}");

    // Cancel is a separate permission: denied, nothing ends.
    let refused = client.call_error(
        "game.cancel",
        json!({ "operation_id": operation_id, "ops_dir": "ops" }),
    );
    assert_eq!(refused["error"]["code"], "permission_denied", "{refused}");
    assert!(
        refused["error"]["next_action"]
            .as_str()
            .unwrap_or_default()
            .contains("--allow-game-cancel"),
        "{refused}"
    );
    assert!(pid_alive(pid), "denied cancel must signal nothing");
    client.shutdown();

    // With its own flag, cancel ends exactly that operation.
    let mut client = McpClient::spawn_with(&project, &["--allow-game-cancel"]);
    handshake(&mut client);
    let cancelled = client.call(
        "game.cancel",
        json!({ "operation_id": operation_id, "ops_dir": "ops" }),
    );
    assert_eq!(cancelled["phase"], "cancelled", "{cancelled}");
    wait_pid_dead(pid);
    let status = client.call("game.status", json!({ "ops_dir": "ops" }));
    assert_eq!(status["phase"], "cancelled", "{status}");
    client.shutdown();
}

/// TASK-628 (AF-03): the lectura → acción → espera → cancelación
/// recorrido over MCP stdio on the shared RuntimeService
/// contract — same receipts/revisions as the SDK transport.
/// The scene file is written straight into the project store
/// (the MCP server opens the project per operation).
fn write_runtime_scene(project: &std::path::Path) {
    let scenes = project.join("scenes");
    std::fs::create_dir_all(&scenes).unwrap();
    let doc = json!({
        "version": "0.1",
        "scene_id": "a628",
        "name": "A628",
        "entities": [
            {"id": "player", "name": "Player", "components": [
                {"type_id": "editor.Name", "values": {"name": "Player"}},
                {"type_id": "editor.Transform2D", "values": {
                    "translation": {"x": 0.0, "y": 0.0},
                    "rotation": 0.0,
                    "scale": {"x": 1.0, "y": 1.0}
                }},
                {"type_id": "game.PlayerController", "values": {"speed": 200.0, "jump_force": 400.0}}
            ]}
        ]
    });
    std::fs::write(scenes.join("a.scene.json"), format!("{doc}\n")).unwrap();
}

#[test]
fn mcp_runtime_session_recorrido() {
    let tmp = TempDir::new("runtime628");
    let project = tmp.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    write_runtime_scene(&project);
    let mut client = McpClient::spawn(&project);
    handshake(&mut client);

    // The session surface is announced (exact-set parity is the
    // catalog-derived test above).
    let listed = client.request("tools/list", json!({}));
    let names: Vec<&str> = listed["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for expected in [
        "runtime.launch",
        "runtime.inspect",
        "runtime.step",
        "runtime.tape",
        "runtime.batch",
        "runtime.cancel",
        "runtime.close",
    ] {
        assert!(names.contains(&expected), "tools/list missing {expected}");
    }

    // Lectura inicial: launch + inspect (shared snapshot shape).
    let launched = client.call("runtime.launch", json!({ "path": "scenes/a.scene.json" }));
    assert_eq!(launched["tool"], json!("runtime.launch"), "{launched}");
    assert_eq!(launched["revision"], json!(0), "{launched}");
    assert_eq!(launched["session_kind"], json!("headless"), "{launched}");
    let session_id = launched["session_id"].as_str().unwrap().to_string();

    let inspected = client.call("runtime.inspect", json!({ "session_id": session_id }));
    assert_eq!(inspected["focus_entity"], json!("Player"), "{inspected}");
    assert_eq!(inspected["tick_count"], json!(0), "{inspected}");
    assert!(
        inspected["valid_actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a == &json!("runtime.batch")),
        "{inspected}"
    );

    // Acción: keyed step confirms once; repeat replays.
    let step_args = json!({
        "session_id": session_id, "ticks": 2, "input": { "right": true },
        "idempotency_key": "mcp-k1", "expected_revision": 0
    });
    let stepped = client.call("runtime.step", step_args.clone());
    assert_eq!(
        stepped["receipt"]["action"],
        json!("runtime.step"),
        "{stepped}"
    );
    assert_eq!(stepped["receipt"]["revision"], json!(1), "{stepped}");
    let replayed = client.call("runtime.step", step_args);
    assert_eq!(
        replayed["receipt"]["idempotent_replay"],
        json!(true),
        "{replayed}"
    );
    assert_eq!(
        replayed["snapshot"]["tick_count"],
        json!(2),
        "no double mutation: {replayed}"
    );

    // Espera acotada: tape waits for the first input_applied.
    let waited = client.call(
        "runtime.tape",
        json!({
            "session_id": session_id,
            "tape": [{ "right": true }, { "right": true }],
            "wait_for_kind": "input_applied",
            "expected_revision": 1
        }),
    );
    assert_eq!(waited["event_found"], json!(true), "{waited}");
    assert_eq!(waited["timed_out"], json!(false), "{waited}");

    // Lote validado en Rust: one call, per-op records + cost.
    let batched = client.call(
        "runtime.batch",
        json!({
            "session_id": session_id,
            "ops": [
                { "method": "runtime.inspect" },
                { "method": "runtime.step", "params": { "ticks": 1 } }
            ]
        }),
    );
    assert_eq!(batched["ops_executed"], json!(2), "{batched}");
    assert_eq!(batched["cost"]["calls"], json!(2), "{batched}");
    assert_eq!(
        batched["receipt"]["action"],
        json!("runtime.batch"),
        "{batched}"
    );

    // Cancelación: flag raised; session stays inspectable with
    // revision and focus intact (user recovers focus).
    let cancelled = client.call("runtime.cancel", json!({ "session_id": session_id }));
    assert_eq!(cancelled["cancel_requested"], json!(true), "{cancelled}");
    let after = client.call("runtime.inspect", json!({ "session_id": session_id }));
    assert_eq!(after["focus_entity"], json!("Player"), "{after}");
    assert_eq!(after["revision"], json!(3), "step+tape+batch: {after}");
    assert_eq!(after["call_cost"]["ticks_executed"], json!(4), "{after}");

    let closed = client.call("runtime.close", json!({ "session_id": session_id }));
    assert_eq!(closed["closed"], json!(true), "{closed}");
    let gone = client.call_error("runtime.inspect", json!({ "session_id": session_id }));
    assert_eq!(gone["error"]["code"], json!("not_found"), "{gone}");
    client.shutdown();
}

#[test]
fn mcp_runtime_read_only_refuses_session_writes() {
    let tmp = TempDir::new("runtime628ro");
    let project = tmp.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    write_runtime_scene(&project);
    let mut client = McpClient::spawn_with(&project, &["--read-only"]);
    handshake(&mut client);

    // Write verbs fail closed at the passport gate, before any
    // session exists or mutates.
    let refused = client.call_error("runtime.launch", json!({ "path": "scenes/a.scene.json" }));
    assert_eq!(
        refused["error"]["code"],
        json!("permission_denied"),
        "{refused}"
    );
    let refused_step = client.call_error(
        "runtime.step",
        json!({ "session_id": "runtime-1", "ticks": 1 }),
    );
    assert_eq!(
        refused_step["error"]["code"],
        json!("permission_denied"),
        "{refused_step}"
    );
    client.shutdown();
}

// TASK-798: the composed sprite case over the MCP channel —
// tools/list discovery (contract/effect/permission annotation),
// the same batch+export result as the Rust-service oracle, stale
// revision and invalid input denials, and the --read-only
// permission denial, all with zero writes on rejection.

fn sprite798_doc() -> editor_model::sprite::SpriteDocument {
    use editor_model::sprite::{SpriteDocument, SpriteFrame, SpriteLayer};
    let mut doc = SpriteDocument::new(4, 2, 10);
    doc.frames[0].duration_ms = 100;
    doc.frames[0].layers[0].pixels[0] = [255, 0, 0, 255];
    doc.frames[0].layers[0].pixels[7] = [0, 0, 255, 255];
    let mut frame1 = SpriteFrame::new(250, 4, 2);
    frame1.layers[0].pixels[0] = [0, 255, 0, 255];
    frame1.layers[0].pixels[1] = [0, 0, 255, 255];
    let mut fx = SpriteLayer::new("fx", 4, 2);
    fx.pixels[1] = [255, 0, 0, 128];
    fx.pixels[6] = [255, 255, 255, 255];
    frame1.layers.push(fx);
    doc.frames.push(frame1);
    doc
}

#[test]
fn mcp_sprite_compose_export_parity_denials_and_read_only() {
    use editor_application::sprite_cli::{
        apply_batch_op, load_sprite_sidecar, save_sprite_sidecar,
    };
    use editor_model::sprite::{BatchTransform, batch_transform_op, sprite_revision};

    let tmp = TempDir::new("sprite798");
    let project = tmp.path().join("project");
    let sprites = project.join("sprites");
    std::fs::create_dir_all(&sprites).unwrap();
    let doc = sprite798_doc();
    let sidecar = sprites.join("hero.sprite.json");
    save_sprite_sidecar(&doc, &sidecar).expect("seed sidecar");
    let revision = sprite_revision(&doc);

    // Independent oracle for the same case.
    let mut expected_doc = doc.clone();
    apply_batch_op(
        &mut expected_doc,
        &batch_transform_op(&[0, 1], BatchTransform::FlipH),
    )
    .expect("oracle batch");
    let flat = expected_doc.flatten_frame(1).unwrap();
    let mut expected_bytes = Vec::new();
    for px in &flat {
        expected_bytes.extend_from_slice(px);
    }
    let expected_hash = editor_model::revision::revision_of_bytes(&expected_bytes);

    let args = |expected_revision: &str, export_frame: u64| {
        json!({
            "sprite": "sprites/hero.sprite.json",
            "op": "flip-h",
            "all": true,
            "export_frame": export_frame,
            "expected_revision": expected_revision,
            "png_out": "sprites/hero-frame1.png",
        })
    };

    let mut client = McpClient::spawn(&project);
    handshake(&mut client);

    // Discovery: the derived tool carries its passport annotation.
    let listed = client.request("tools/list", json!({}));
    let tool = listed["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .find(|t| t["name"] == "sprite.compose_export")
        .expect("sprite.compose_export is listed");
    let description = tool["description"].as_str().unwrap();
    assert!(
        description.contains(
            "[catalog: sprite.compose_export; effect: external-write; \
             permission: project.external-write]"
        ),
        "discovery annotation: {description}"
    );
    for required in ["sprite", "op", "export_frame", "png_out"] {
        let req = tool["inputSchema"]["required"].as_array().unwrap();
        assert!(
            req.iter().any(|r| r == required),
            "inputSchema must require {required}: {tool}"
        );
    }

    // Happy path: same pixels/durations/revisions as the oracle.
    let result = client.call("sprite.compose_export", args(&revision, 1));
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["tool"], "sprite.compose_export");
    assert_eq!(result["reference"], "sprites/hero.sprite.json");
    assert_eq!(result["revision_before"], revision);
    assert_eq!(result["revision_after"], sprite_revision(&expected_doc));
    assert_eq!(result["frames_transformed"], 2);
    assert_eq!(result["durations_ms"], json!([100, 250]));
    assert_eq!(result["pixels_hash"], expected_hash);
    let png_path = project.join("sprites/hero-frame1.png");
    let decoded = image::open(&png_path).expect("png opens").to_rgba8();
    assert_eq!(decoded.as_raw().as_slice(), expected_bytes.as_slice());
    assert_eq!(load_sprite_sidecar(&sidecar).unwrap(), expected_doc);
    let good_sidecar = std::fs::read(&sidecar).unwrap();
    let good_png = std::fs::read(&png_path).unwrap();

    // Stale revision + invalid export frame: equivalent codes,
    // zero writes, independent re-read unchanged.
    let stale = client.call_error("sprite.compose_export", args(&"0".repeat(64), 1));
    assert_eq!(stale["error"]["code"], "revision_conflict", "{stale}");
    let invalid = client.call_error(
        "sprite.compose_export",
        args(&sprite_revision(&expected_doc), 9),
    );
    assert_eq!(invalid["error"]["code"], "invalid_input", "{invalid}");
    assert_eq!(std::fs::read(&sidecar).unwrap(), good_sidecar);
    assert_eq!(std::fs::read(&png_path).unwrap(), good_png);
    client.shutdown();

    // Insufficient permission: a --read-only server refuses the
    // external-write tool before dispatch, naming its permission.
    let mut ro = McpClient::spawn_with(&project, &["--read-only"]);
    handshake(&mut ro);
    let denied = ro.call_error("sprite.compose_export", args(&revision, 1));
    assert_eq!(denied["error"]["code"], "permission_denied", "{denied}");
    let message = denied["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("--read-only"),
        "denial names the gate: {message}"
    );
    assert!(
        message.contains("project.external-write"),
        "denial names the permission: {message}"
    );
    assert_eq!(std::fs::read(&sidecar).unwrap(), good_sidecar);
    assert_eq!(std::fs::read(&png_path).unwrap(), good_png);
    ro.shutdown();
}

// TASK-800: the collision-contour case over the MCP channel —
// tools/list discovery (contract/effect/permission annotation),
// the same simplify+rebake footprint as the Rust-service oracle,
// stale revision / invalid tolerance denials with zero writes,
// and the --read-only permission denial.

fn physics800_state() -> editor_model::physics::PhysicsStudioState {
    use editor_model::geometry::{FillRule, Silhouette};
    use editor_model::physics::{
        AuthoredCollider, BakeOptions, ColliderRole, ColliderSource, CollisionFilter, LAYER_PLAYER,
        PhysicsMaterial, PhysicsStudioState,
    };
    let v = editor_model::document::Vec2::new;
    let pts = vec![
        v(0.0, 0.0),
        v(1.0, 0.0),
        v(2.0, 0.0),
        v(3.0, 0.0),
        v(4.0, 0.0),
        v(4.0, 1.0),
        v(4.0, 2.0),
        v(3.0, 2.0),
        v(2.0, 2.0),
        v(2.0, 3.0),
        v(2.0, 4.0),
        v(1.0, 4.0),
        v(0.0, 4.0),
        v(0.0, 2.0),
    ];
    let sil = Silhouette {
        contours: vec![pts],
        fill_rule: FillRule::NonZero,
    };
    let collider = AuthoredCollider::bake(
        StableId::new("hero-collider"),
        None,
        ColliderRole::Solid,
        PhysicsMaterial::default(),
        CollisionFilter::permissive(LAYER_PLAYER).unwrap(),
        ColliderSource::Silhouette(sil),
        BakeOptions {
            simplify_tolerance: None,
            decompose_convex: true,
        },
    )
    .unwrap();
    let mut state = PhysicsStudioState::default();
    state.add_collider(collider).unwrap();
    state
}

fn physics800_seed(project: &Path) -> String {
    use editor_application::scene_cli::execute;
    use editor_bevy::operation_log::ProcessorApply;
    let pd = project.to_str().unwrap();
    let run = |args: &[&str]| -> Value {
        let out = execute(args.iter().map(|x| x.to_string()).collect(), ProcessorApply);
        assert_eq!(out.exit_code, 0, "{args:?}: {}", out.stderr);
        serde_json::from_str(&out.stdout).unwrap()
    };
    run(&[
        "create",
        "--project-dir",
        pd,
        "--path",
        "scenes/main.scene.json",
        "--scene-id",
        "main",
        "--name",
        "Main",
    ]);
    let set = run(&[
        "physics-set",
        "--project-dir",
        pd,
        "--path",
        "scenes/main.scene.json",
        "--state",
        &serde_json::to_string(&physics800_state()).unwrap(),
    ]);
    set["revision"].as_str().unwrap().to_string()
}

#[test]
fn mcp_physics_simplify_rebake_parity_denials_and_read_only() {
    let tmp = TempDir::new("physics800");
    let project = tmp.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let revision = physics800_seed(&project);
    let scene_file = project.join("scenes/main.scene.json");

    // Independent Rust-service oracle for the same case.
    let mut oracle_state = physics800_state();
    let oracle_fp = oracle_state
        .simplify_and_rebake(&StableId::new("hero-collider"), 0.1)
        .unwrap();

    let args = |expected_revision: &str, tolerance: f64| {
        json!({
            "path": "scenes/main.scene.json",
            "collider": "hero-collider",
            "tolerance": tolerance,
            "expected_revision": expected_revision,
        })
    };

    let mut client = McpClient::spawn(&project);
    handshake(&mut client);

    // Discovery: derived tool carries its passport annotation.
    let listed = client.request("tools/list", json!({}));
    let tool = listed["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .find(|t| t["name"] == "physics.simplify_rebake")
        .expect("physics.simplify_rebake is listed");
    let description = tool["description"].as_str().unwrap();
    assert!(
        description.contains(
            "[catalog: physics.simplify_rebake; effect: external-write; \
             permission: project.external-write]"
        ),
        "discovery annotation: {description}"
    );
    let required = tool["inputSchema"]["required"].as_array().unwrap();
    for name in ["path", "collider", "tolerance"] {
        assert!(
            required.iter().any(|r| r == &json!(name)),
            "inputSchema must require {name}: {tool}"
        );
    }

    // Happy path: same footprint as the oracle.
    let result = client.call("physics.simplify_rebake", args(&revision, 0.1));
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["command"], "physics-simplify-rebake");
    assert_eq!(
        result["footprint"]["bake_hash"], oracle_fp.bake_hash,
        "{result}"
    );
    assert_eq!(
        result["footprint"]["total_area"].as_f64().unwrap(),
        f64::from(oracle_fp.total_area)
    );
    assert_eq!(
        result["footprint"]["vertex_count"].as_u64().unwrap(),
        oracle_fp.vertex_count as u64
    );
    let good_bytes = std::fs::read(&scene_file).unwrap();

    // Denials: stale revision and invalid tolerance refuse with
    // equivalent codes and zero writes.
    let stale = client.call_error("physics.simplify_rebake", args(&"0".repeat(64), 0.1));
    assert_eq!(stale["error"]["code"], "revision_conflict", "{stale}");
    let invalid = client.call_error("physics.simplify_rebake", args(&revision, -1.0));
    assert_eq!(invalid["error"]["code"], "invalid_input", "{invalid}");
    let ghost = client.call_error(
        "physics.simplify_rebake",
        json!({
            "path": "scenes/main.scene.json",
            "collider": "ghost",
            "tolerance": 0.1,
            "expected_revision": revision,
        }),
    );
    assert!(
        !ghost["error"]["code"].as_str().unwrap().is_empty(),
        "unknown collider refused: {ghost}"
    );
    assert_eq!(
        std::fs::read(&scene_file).unwrap(),
        good_bytes,
        "denials write nothing"
    );
    client.shutdown();

    // Independent read-back (separate in-process lane): the stored
    // state equals the Rust-service oracle state exactly.
    {
        use editor_application::scene_cli::execute;
        use editor_bevy::operation_log::ProcessorApply;
        let pd = project.to_str().unwrap();
        let out = execute(
            vec![
                "physics-get".to_string(),
                "--project-dir".to_string(),
                pd.to_string(),
                "--path".to_string(),
                "scenes/main.scene.json".to_string(),
            ],
            ProcessorApply,
        );
        assert_eq!(out.exit_code, 0, "{}", out.stderr);
        let envelope: Value = serde_json::from_str(&out.stdout).unwrap();
        let stored: editor_model::physics::PhysicsStudioState =
            serde_json::from_value(envelope["state"].clone()).unwrap();
        assert_eq!(stored, oracle_state, "MCP effect == oracle state");
    }

    // Permission denial: a --read-only server refuses the write
    // before anything runs; the scene stays byte-identical.
    let mut readonly = McpClient::spawn_with(&project, &["--read-only"]);
    handshake(&mut readonly);
    let denied = readonly.call_error("physics.simplify_rebake", args(&revision, 0.1));
    assert_eq!(denied["error"]["code"], "permission_denied", "{denied}");
    assert_eq!(
        std::fs::read(&scene_file).unwrap(),
        good_bytes,
        "read-only denial writes nothing"
    );
}
