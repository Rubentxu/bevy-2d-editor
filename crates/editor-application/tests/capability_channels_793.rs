//! TASK-793 AC2: derived passports contrasted with *real*
//! discovery on each channel, plus read / mutation / denial
//! exercised on one rig case and one component case through the
//! real binaries — never through inventory presence alone.
//!
//! Channels exercised here against their actual processes:
//! - CLI (`editor-scene-cli`): `capabilities` discovery prints the
//!   inventory JSON; component and rig effects are read back from
//!   the stored document, and stale-revision writes are denied.
//! - MCP (`editor-mcp-server` stdio): `tools/list` must equal the
//!   derived MCP surface; rig/component mutations read back by
//!   revision, and a `--read-only` server denies the mutation.
//!   Handler wiring for the whole derived surface is pinned
//!   in-binary by the catalog test in `editor-mcp-server`.
//! - SDK server (`editor-sdk-server` NDJSON): the Rust server
//!   binary over its persistent transport, consumed by the Rust
//!   `SdkClient` test support — the retired TypeScript SDK is not
//!   involved on either side (TASK-629, AC4). Discovery is the
//!   same args dispatch as the CLI; effects and the stale-revision
//!   denial are read back through it, then `session.close` must
//!   shut the server down cleanly.
//! - Code Mode (`editor-code-mode`): the fail-closed envelope's
//!   allowlist is real discovery from the compiled binary and must
//!   equal the derived Code Mode surface minus external-write.
//!   Executing a composed program needs the local OpenSandbox
//!   provider, which is absent in this environment: that lane is
//!   NOT_RUN here (the `#[ignore]`d provider tests in
//!   `tests/code_mode.rs` own it) and the `provider_unavailable`
//!   outcome is asserted as *not* a success.
//!
//! WebMCP real-browser discovery/execution lives in the frontend
//! (node proof + focal Playwright spec); this file owns the
//! native-process channels. An operation that cannot be reached
//! from a channel is never counted as covered by it.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

#[path = "support/mod.rs"]
mod support;

use support::SdkClient;

static COUNTER: AtomicU64 = AtomicU64::new(0);
const SCENE: &str = "scenes/main.scene.json";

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
            "bevy2d-channels793-{tag}-{}-{n}-{nanos}",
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

/// Sibling-binary lookup shared by every channel binary (the
/// contracts prelude builds `editor-bevy` first so siblings are
/// fresh; `editor-code-mode` belongs to this crate).
fn sibling_binary(name: &str) -> PathBuf {
    if let Some(p) = option_env!("CARGO_BIN_EXE_editor-code-mode") {
        if name == "editor-code-mode" {
            return PathBuf::from(p);
        }
    }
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

fn cli_ok(args: &[&str]) -> Value {
    let out = run_cli(args);
    assert_eq!(
        out.status.code(),
        Some(0),
        "expected CLI success for {args:?}, stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let value: Value = serde_json::from_slice(&out.stdout).expect("stdout is JSON");
    assert!(
        value.as_object().is_some_and(|o| !o.is_empty()),
        "CLI success for {args:?} must be a non-empty payload, got {value}"
    );
    value
}

fn cli_err(args: &[&str]) -> (i32, Value) {
    let out = run_cli(args);
    let code = out.status.code().expect("exit code");
    assert_ne!(code, 0, "expected CLI failure for {args:?}");
    assert!(out.stdout.is_empty(), "failure writes nothing to stdout");
    let envelope: Value = serde_json::from_slice(&out.stderr).expect("stderr is JSON");
    assert_eq!(envelope["ok"], json!(false));
    (code, envelope)
}

fn cli_create_scene(pd: &str) -> Value {
    cli_ok(&[
        "create",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--scene-id",
        "main",
        "--name",
        "Main",
    ])
}

fn cli_entity_transform_x(pd: &str, entity: &str) -> f64 {
    let got = cli_ok(&[
        "entity-get",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--id",
        entity,
    ]);
    let components = got["entity"]["components"]
        .as_array()
        .expect("entity components");
    let transform = components
        .iter()
        .find(|c| c["type_id"] == json!("editor.Transform2D"))
        .unwrap_or_else(|| components.first().expect("a component"));
    transform["values"]["translation"]["x"]
        .as_f64()
        .expect("translation.x number")
}

fn cli_rig_get(pd: &str) -> Value {
    cli_ok(&["rig-get", "--project-dir", pd, "--path", SCENE])["rig"].clone()
}

/// Contrast a real `capabilities` discovery payload (CLI stdout or
/// the SDK server's args dispatch — the same shared dispatch)
/// against the derived inventory: same version, same ids in the
/// same order, one passport per entry in the same order.
fn assert_discovery_matches_inventory(payload: &Value) {
    assert_eq!(
        payload["version"],
        json!(editor_protocol::INVENTORY_VERSION),
        "discovery envelope version"
    );
    let caps = payload["capabilities"]
        .as_array()
        .expect("capabilities array");
    assert_eq!(caps.len(), editor_protocol::CAPABILITIES.len());
    for (real, entry) in caps.iter().zip(editor_protocol::CAPABILITIES.iter()) {
        assert_eq!(real["id"], json!(entry.id), "discovery id order");
        assert_eq!(real["status"].as_str().is_some(), true, "status present");
    }
    let passports = payload["passports"].as_array().expect("passports array");
    assert_eq!(passports.len(), caps.len());
    let derived = editor_protocol::passports();
    for (real, passport) in passports.iter().zip(derived.iter()) {
        assert_eq!(real["id"], json!(passport.id), "passport id order");
        assert_eq!(
            real["required_permission"],
            json!(passport.required_permission),
            "{} permission must match the derived passport",
            passport.id
        );
        assert_eq!(
            real["evidence"].as_str(),
            Some(passport.evidence.wire_name()),
            "{} evidence must match the derived passport",
            passport.id
        );
    }
    // Published CLI surface (derived) vs discovered CLI surface
    // (real): the two sets must coincide exactly.
    let published: Vec<String> = derived
        .iter()
        .filter(|p| {
            p.surfaces
                .contains(&editor_protocol::CapabilitySurface::Cli)
        })
        .map(|p| p.id.to_string())
        .collect();
    let discovered: Vec<String> = payload["capabilities"]
        .as_array()
        .expect("capabilities array")
        .iter()
        .filter(|c| {
            c["surfaces"]
                .as_array()
                .is_some_and(|s| s.iter().any(|v| v == &json!("cli")))
        })
        .map(|c| c["id"].as_str().expect("id").to_string())
        .collect();
    let errors = editor_protocol::channel_coverage_errors(&published, &discovered, &published, &[]);
    assert!(
        errors.is_empty(),
        "CLI discovery must equal the derived CLI surface: {errors:?}"
    );
}

#[test]
fn cli_discovery_component_and_rig_effects_with_denials() {
    let dir = TempDir::new("cli");
    let pd = dir.path().to_str().unwrap().to_string();

    // Discovery: real CLI output vs the derived inventory (the
    // `capabilities` subcommand prints it verbatim, no flags).
    let discovery = cli_ok(&["capabilities"]);
    assert_discovery_matches_inventory(&discovery);

    // Component case: create → entity → set-field → read-back.
    let created = cli_create_scene(&pd);
    let rev0 = created["revision"]
        .as_str()
        .expect("create revision")
        .to_string();
    cli_ok(&[
        "entity-create",
        "--project-dir",
        &pd,
        "--path",
        SCENE,
        "--id",
        "hero",
        "--name",
        "Hero",
        "--components",
        "[{\"type_id\":\"editor.Transform2D\",\"values\":{}}]",
    ]);
    let set = cli_ok(&[
        "component-set-field",
        "--project-dir",
        &pd,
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
    ]);
    assert_eq!(set["old_value"], json!(0.0));
    assert_eq!(
        cli_entity_transform_x(&pd, "hero"),
        42.0,
        "mutation read back"
    );

    // Denial: a stale expected revision refuses the write
    // (revision_conflict) and the stored value is unchanged.
    let (code, envelope) = cli_err(&[
        "component-set-field",
        "--project-dir",
        &pd,
        "--path",
        SCENE,
        "--entity-id",
        "hero",
        "--type-id",
        "editor.Transform2D",
        "--field-path",
        "translation.x",
        "--value",
        "7",
        "--expected-revision",
        &rev0,
    ]);
    assert_eq!(code, 4);
    assert_eq!(envelope["error"]["code"], json!("revision_conflict"));
    assert_eq!(
        cli_entity_transform_x(&pd, "hero"),
        42.0,
        "denied write changed nothing"
    );

    // Rig case: structured empty read, create, pose, read-back.
    let empty = cli_rig_get(&pd);
    assert_eq!(empty["rig_revision"], Value::Null);
    assert_eq!(empty["bone_count"], json!(0));
    let created_rig = cli_ok(&[
        "rig-create",
        "--project-dir",
        &pd,
        "--path",
        SCENE,
        "--slug",
        "biped",
        "--size",
        "180",
        "--expected-revision",
        "",
    ]);
    let rig_rev1 = created_rig["rig_revision"]
        .as_str()
        .expect("rig revision")
        .to_string();
    assert_eq!(rig_rev1.len(), 64);
    let posed = cli_ok(&[
        "rig-set-bone-rotation",
        "--project-dir",
        &pd,
        "--path",
        SCENE,
        "--bone",
        "forearm_left",
        "--rotation-rad",
        "0.3",
        "--expected-revision",
        &rig_rev1,
    ]);
    let rig_rev2 = posed["rig_revision"]
        .as_str()
        .expect("posed revision")
        .to_string();
    assert_ne!(rig_rev2, rig_rev1);
    let read_back = cli_rig_get(&pd);
    assert_eq!(
        read_back["rig_revision"],
        json!(rig_rev2),
        "rig mutation read back"
    );
    assert!(read_back["bone_count"].as_u64().unwrap() > 10);

    // Denial: stale rig revision conflicts and writes nothing.
    let (code, envelope) = cli_err(&[
        "rig-set-bone-rotation",
        "--project-dir",
        &pd,
        "--path",
        SCENE,
        "--bone",
        "forearm_left",
        "--rotation-rad",
        "0.9",
        "--expected-revision",
        &rig_rev1,
    ]);
    assert_eq!(code, 4);
    assert_eq!(envelope["error"]["code"], json!("revision_conflict"));
    assert_eq!(cli_rig_get(&pd)["rig_revision"], json!(rig_rev2));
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
                "clientInfo": { "name": "task793-channels", "version": "0.1.0" }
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

#[test]
fn mcp_discovery_rig_and_component_effects_with_readonly_denial() {
    let dir = TempDir::new("mcp");
    let project = dir.path().join("project");
    let mut client = McpClient::spawn(&project, &[]);
    client.handshake();

    // Discovery: tools/list is exactly the derived MCP surface,
    // in derivation order — contrasted through the coverage
    // validator (handler wiring for the full surface is pinned by
    // the in-binary catalog test; the exercised subset below is
    // proven by real calls with non-empty read-back payloads).
    let listed = client.request("tools/list", json!({}));
    let discovered: Vec<String> = listed["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .map(|t| t["name"].as_str().expect("tool name").to_string())
        .collect();
    let published: Vec<String> = editor_protocol::derived_mcp_tools()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    assert_eq!(
        discovered, published,
        "tools/list must equal the derived MCP surface in order"
    );
    let errors = editor_protocol::channel_coverage_errors(&published, &discovered, &published, &[]);
    assert!(errors.is_empty(), "MCP discovery contrast: {errors:?}");

    // Rig case over MCP.
    client.call(
        "scene.create",
        json!({ "path": SCENE, "scene_id": "main", "name": "Main" }),
    );
    let created = client.call(
        "rig.create",
        json!({ "path": SCENE, "slug": "biped", "size": 180.0, "expected_revision": "" }),
    );
    let rig_rev1 = created["rig_revision"]
        .as_str()
        .expect("rig revision")
        .to_string();
    assert_eq!(rig_rev1.len(), 64);
    let posed = client.call(
        "rig.set_bone_rotation",
        json!({
            "path": SCENE, "bone": "forearm_left", "rotation_rad": 0.3,
            "expected_revision": rig_rev1
        }),
    );
    let rig_rev2 = posed["rig_revision"]
        .as_str()
        .expect("posed revision")
        .to_string();
    assert_ne!(rig_rev2, rig_rev1);
    let got = client.call("rig.get", json!({ "path": SCENE }));
    assert_eq!(
        got["rig"]["rig_revision"],
        json!(rig_rev2),
        "MCP rig read back"
    );
    assert!(got["rig"]["bone_count"].as_u64().expect("bone_count") > 10);

    // Component case over MCP (generic ops over the shared dispatch).
    client.call(
        "entity.create",
        json!({
            "path": SCENE, "id": "hero", "name": "Hero",
            "components": [{ "type_id": "editor.Transform2D", "values": {} }]
        }),
    );
    let set = client.call(
        "component.set_field",
        json!({
            "path": SCENE, "entity_id": "hero", "type_id": "editor.Transform2D",
            "field_path": "translation.x", "value": 42
        }),
    );
    assert_eq!(set["old_value"], json!(0.0));
    let entity = client.call("entity.get", json!({ "path": SCENE, "id": "hero" }));
    let components = entity["entity"]["components"]
        .as_array()
        .expect("components");
    let transform = components
        .iter()
        .find(|c| c["type_id"] == json!("editor.Transform2D"))
        .expect("Transform2D component");
    assert_eq!(
        transform["values"]["translation"]["x"].as_f64(),
        Some(42.0),
        "MCP component mutation read back"
    );

    // Exercised subset: every called tool returned a non-empty
    // payload (asserted inside `call`), so coverage over the
    // exercised set records no empty success.
    let exercised: Vec<(String, bool)> = [
        "scene.create",
        "rig.create",
        "rig.set_bone_rotation",
        "rig.get",
        "entity.create",
        "component.set_field",
        "entity.get",
    ]
    .iter()
    .map(|name| (name.to_string(), true))
    .collect();
    let errors =
        editor_protocol::channel_coverage_errors(&published, &discovered, &published, &exercised);
    assert!(errors.is_empty(), "exercised MCP effects: {errors:?}");
    client.shutdown();

    // Denial: a --read-only server refuses the rig mutation with
    // permission_denied before anything runs; reads still work and
    // the stored rig revision is unchanged.
    let mut readonly = McpClient::spawn(&project, &["--read-only"]);
    readonly.handshake();
    let denied = readonly.call_error(
        "rig.set_bone_rotation",
        json!({
            "path": SCENE, "bone": "forearm_left", "rotation_rad": 0.9,
            "expected_revision": rig_rev2
        }),
    );
    assert_eq!(
        denied["error"]["code"],
        json!("permission_denied"),
        "denial: {denied}"
    );
    let got = readonly.call("rig.get", json!({ "path": SCENE }));
    assert_eq!(
        got["rig"]["rig_revision"],
        json!(rig_rev2),
        "denied mutation must write nothing"
    );
    readonly.shutdown();
}

// ── SDK-server channel (Rust server, Rust consumer) ───────────────

fn sdk_args(client: &mut SdkClient, pd: &str, tail: &[&str]) -> (i64, Value) {
    // argv shape: `<subcommand> --project-dir <pd> <tail...>`.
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

#[test]
fn sdk_server_discovery_component_effects_and_clean_close() {
    let dir = TempDir::new("sdk");
    let pd = dir.path().to_str().unwrap().to_string();
    let mut client = SdkClient::spawn(dir.path());

    // Discovery over the persistent transport: the args dispatch
    // is the shared scene-CLI core on the Rust SDK server.
    let payload = client.args_ok(vec!["capabilities".to_string()]);
    assert_discovery_matches_inventory(&payload);

    // Component case through the SDK server, read back through it.
    let (code, created) = sdk_args(
        &mut client,
        &pd,
        &[
            "create",
            "--path",
            SCENE,
            "--scene-id",
            "main",
            "--name",
            "Main",
        ],
    );
    assert_eq!(code, 0, "sdk create: {created}");
    let rev0 = created["revision"]
        .as_str()
        .expect("create revision")
        .to_string();
    let (code, _) = sdk_args(
        &mut client,
        &pd,
        &[
            "entity-create",
            "--path",
            SCENE,
            "--id",
            "hero",
            "--name",
            "Hero",
            "--components",
            "[{\"type_id\":\"editor.Transform2D\",\"values\":{}}]",
        ],
    );
    assert_eq!(code, 0);
    let (code, set) = sdk_args(
        &mut client,
        &pd,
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
        ],
    );
    assert_eq!(code, 0, "sdk set-field: {set}");
    assert_eq!(set["old_value"], json!(0.0));
    let (code, got) = sdk_args(
        &mut client,
        &pd,
        &["entity-get", "--path", SCENE, "--id", "hero"],
    );
    assert_eq!(code, 0, "sdk entity-get: {got}");
    let components = got["entity"]["components"].as_array().expect("components");
    let transform = components
        .iter()
        .find(|c| c["type_id"] == json!("editor.Transform2D"))
        .expect("Transform2D component");
    assert_eq!(
        transform["values"]["translation"]["x"].as_f64(),
        Some(42.0),
        "SDK-server component mutation read back"
    );

    // Rig case over the same SDK transport: structured empty
    // read, create, pose, read-back revision.
    let (code, empty) = sdk_args(&mut client, &pd, &["rig-get", "--path", SCENE]);
    assert_eq!(code, 0, "sdk rig-get empty: {empty}");
    assert_eq!(empty["rig"]["rig_revision"], Value::Null);
    assert_eq!(empty["rig"]["bone_count"], json!(0));
    let (code, created_rig) = sdk_args(
        &mut client,
        &pd,
        &[
            "rig-create",
            "--path",
            SCENE,
            "--slug",
            "biped",
            "--size",
            "180",
            "--expected-revision",
            "",
        ],
    );
    assert_eq!(code, 0, "sdk rig-create: {created_rig}");
    let rig_rev1 = created_rig["rig_revision"]
        .as_str()
        .expect("sdk rig revision")
        .to_string();
    assert_eq!(rig_rev1.len(), 64);
    let (code, posed) = sdk_args(
        &mut client,
        &pd,
        &[
            "rig-set-bone-rotation",
            "--path",
            SCENE,
            "--bone",
            "forearm_left",
            "--rotation-rad",
            "0.3",
            "--expected-revision",
            &rig_rev1,
        ],
    );
    assert_eq!(code, 0, "sdk rig-set-bone-rotation: {posed}");
    let rig_rev2 = posed["rig_revision"]
        .as_str()
        .expect("sdk posed revision")
        .to_string();
    assert_ne!(rig_rev2, rig_rev1);
    let (code, got_rig) = sdk_args(&mut client, &pd, &["rig-get", "--path", SCENE]);
    assert_eq!(code, 0, "sdk rig-get read-back: {got_rig}");
    assert_eq!(got_rig["rig"]["rig_revision"], json!(rig_rev2));

    // Denial: stale expected revision over the SDK transport.
    let (code, envelope) = sdk_args(
        &mut client,
        &pd,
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
            "7",
            "--expected-revision",
            &rev0,
        ],
    );
    assert_eq!(code, 4, "sdk denial exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("revision_conflict"));

    // Clean shutdown over the NDJSON protocol (session.close).
    let response = client.call(json!({ "method": "session.close", "params": {} }));
    assert_eq!(response["ok"], json!(true));
    std::thread::sleep(Duration::from_millis(300));
    let status = client
        .try_wait()
        .expect("poll child after close")
        .expect("child exits after session.close");
    assert!(status.success(), "clean shutdown, got {status}");
}

// ── Code Mode channel (discovery via fail-closed envelope) ────────

fn run_code_mode_failclosed(project: &Path, extra_args: &[&str]) -> Value {
    std::fs::create_dir_all(project).expect("create project dir");
    let program = project.join("noop.js");
    std::fs::write(&program, "console.log('noop');\n").expect("write program");
    let mut cmd = Command::new(sibling_binary("editor-code-mode"));
    cmd.arg("--project-dir")
        .arg(project)
        .arg("--program")
        .arg(program)
        .args(extra_args)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .env_remove("EDITOR_CODEMODE_OPENSANDBOX_URL")
        .env_remove("EDITOR_CODEMODE_OPENSANDBOX_API_KEY")
        .env_remove("EDITOR_CODEMODE_OPENSANDBOX_IMAGE");
    let mut child = cmd.spawn().expect("spawn editor-code-mode");
    let stdout = child.stdout.take().expect("child stdout");
    let (tx, rx) = channel::<String>();
    std::thread::spawn(move || {
        let mut text = String::new();
        let mut reader = BufReader::new(stdout);
        let _ = reader.read_to_string(&mut text);
        let _ = tx.send(text);
    });
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if child.try_wait().expect("wait editor-code-mode").is_some() {
            let text = rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
            return serde_json::from_str(text.trim()).expect("envelope is one JSON object");
        }
        assert!(
            Instant::now() < deadline,
            "editor-code-mode did not finish within 60s"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn codemode_allowlist_matches_derived_surface_failclosed() {
    let dir = TempDir::new("codemode");
    let project = dir.path().join("project");
    let passports = editor_protocol::passports();
    let effect_of = |id: &str| {
        passports
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.effect)
            .expect("passport")
    };
    let derived_all: Vec<String> = editor_protocol::derived_codemode_tools()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();

    // Default envelope: derived surface minus external-write.
    let envelope = run_code_mode_failclosed(&project, &[]);
    assert_eq!(
        envelope["outcome"],
        json!("provider_unavailable"),
        "without a provider the run must fail closed, never succeed: {envelope}"
    );
    let allowlist: Vec<String> = envelope["allowlist"]
        .as_array()
        .expect("allowlist array")
        .iter()
        .map(|v| v.as_str().expect("allowlist entry").to_string())
        .collect();
    for (name, passport_id) in editor_protocol::derived_codemode_tools() {
        let external = effect_of(passport_id) == editor_protocol::CapabilityEffect::ExternalWrite;
        assert_eq!(
            allowlist.contains(&name),
            !external,
            "{name} default-allowlist membership must follow its passport effect"
        );
    }
    assert!(allowlist.iter().any(|n| n == "rig.get"));
    assert!(
        !allowlist.iter().any(|n| n == "component.set_field"),
        "external-write component.set_field stays out of the default allowlist"
    );
    let derived_pairs = editor_protocol::derived_codemode_tools();
    let expected_default: Vec<String> = derived_pairs
        .iter()
        .filter(|(_, passport_id)| {
            effect_of(passport_id) != editor_protocol::CapabilityEffect::ExternalWrite
        })
        .map(|(name, _)| name.clone())
        .collect();
    let errors = editor_protocol::channel_coverage_errors(
        &expected_default,
        &allowlist,
        &expected_default,
        &[],
    );
    assert!(
        errors.is_empty(),
        "CodeMode envelope discovery must equal the derived default surface: {errors:?}"
    );

    // Explicit opt-in restores the full derived surface.
    let envelope = run_code_mode_failclosed(&project, &["--allow-external-write"]);
    assert_eq!(envelope["outcome"], json!("provider_unavailable"));
    let allowlist: Vec<String> = envelope["allowlist"]
        .as_array()
        .expect("allowlist array")
        .iter()
        .map(|v| v.as_str().expect("allowlist entry").to_string())
        .collect();
    let mut sorted_allowlist = allowlist.clone();
    sorted_allowlist.sort();
    let mut sorted_derived = derived_all.clone();
    sorted_derived.sort();
    assert_eq!(
        sorted_allowlist, sorted_derived,
        "--allow-external-write must restore the full derived Code Mode surface"
    );
    // Execution inside the sandbox remains NOT_RUN without the
    // provider (see module doc); nothing above credits it.
}
