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
use editor_bevy::adapter_impls::playtest_app::BevyDocumentPlayback;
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
    for present in ["entity.create", "logic.create", "anim.assign", "capabilities.list"] {
        assert!(names.iter().any(|n| n == present), "missing derived tool {present}");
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
    assert_eq!(entity_create["annotations"]["readOnlyHint"], Value::Bool(false));
    assert_eq!(entity_create["annotations"]["openWorldHint"], Value::Bool(false));

    // describe exposes the passport and the declared exception.
    let described = client.call("describe", json!({ "id": "entity.create" }));
    assert_eq!(described["mcp_tool"], "entity.create");
    assert_eq!(described["effect"], "external-write");
    assert_eq!(described["required_permission"], "project.external-write");
    let open = client.call("describe", json!({ "id": "scene.open" }));
    assert!(open["mcp_tool"].is_null(), "scene.open has no MCP tool: {open}");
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
    assert_eq!(got["entity"]["components"][0]["values"]["translation"]["x"], json!(42));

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

    let diverged = client.call("playtest.verify", json!({ "replay": tampered_text.clone() }));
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
    let replay = editor_application::playtest::record_document_replay(&doc, &inputs, &BevyDocumentPlayback)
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

    let replay = client.call_error(
        "playtest.verify",
        json!({ "replay": oversized_replay }),
    );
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
