//! TASK-805 — one screen-flow case (retarget the settings-over-
//! pause `escape` edge of the default TASK-630/778 flow to
//! `playing`/`pop_to_root`) executed end to end through every
//! applicable channel on the same reproducible inputs, with an
//! independent posterior read of the stored effect (the written
//! config file parsed back and driven through a fresh
//! `ScreenStack`) per channel.
//!
//! The operation under test is the pure validation gate
//! `editor_model::screen_flow::validate_config` (TASK-630 core,
//! hosted in `editor-model` since TASK-805) driven headlessly by
//! the `screen-flow-set-transition` verb (TASK-805), inventoried
//! as `screen_flow.set_transition` — no new domain operation. One
//! batch request retargets one declared edge under the seed
//! file's SHA-256 revision; one posterior read (parse the stored
//! config, drive escape → focus → activate → escape) resolves
//! the destination back to the root instead of the pause screen
//! (AC1). The same case is compared across:
//!
//! - Rust service: direct `ScreenFlowSession` edit + save (the
//!   TASK-778 editing lifecycle) plus an independent stack drive
//!   — PASS here.
//! - CLI (`editor-scene-cli` binary): envelope + config
//!   read-back — PASS here.
//! - SDK server (`editor-sdk-server`, Rust consumer over the
//!   persistent NDJSON transport, shared args dispatch): PASS
//!   here.
//! - MCP (`editor-mcp-server` stdio generic op
//!   `screen_flow.set_transition`): PASS here; a `--read-only`
//!   server denies the same call with `permission_denied` (AC3).
//! - Code Mode (`editor-code-mode`): the `--plan` data lane
//!   executes the case for real through the bridge (allowlist
//!   denial without `--allow-tool`, apply with it) — PASS here.
//!   The isolated `--program` lane stays fail-closed without a
//!   provider (asserted `provider_unavailable`, never counted as
//!   success); the provider-backed lane is owned by the
//!   `#[ignore]`d provider tests and a real-provider smoke
//!   recorded on the task ficha when run.
//! - WebMCP: host delivery. The verb requires a host file, so
//!   the passport declares no `WebMcp` surface and the derived
//!   WebMCP tool list excludes `screen_flow.set_transition`
//!   (asserted here): the browser gains no filesystem capability
//!   and the native host channels above execute the case.
//!   Real-browser CDP execution is NOT_RUN in this environment
//!   (no Chromium); nothing browser-side is credited by this
//!   file. DSL dispatch likewise does not exist (NOT_RUN).
//!
//! AC3 negative lanes (Rust session + CLI + MCP): a dangling
//! destination, an unknown edge, an unknown `--kind` spelling, a
//! malformed config file and a stale expected revision are
//! rejected with equivalent codes (`invalid_input` / `not_found`
//! / `revision_conflict`) and write nothing (the seed config
//! file stays byte-identical; both read back independently).

use std::io::{BufRead, BufReader, Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use editor_bevy::{ScreenFlowSession, ScreenStack};
use editor_model::screen_flow::{NavKind, ScreenFlowConfig, default_config, validate_config};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[path = "support/mod.rs"]
mod support;

use support::SdkClient;

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Unique temp directory, removed on drop (honors `$TMPDIR`).
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-screenflow805-{tag}-{}-{n}-{nanos}",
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
/// build prelude must have built `editor-bevy` bins; the
/// `editor-code-mode` bin belongs to this crate).
fn sibling_binary(name: &str) -> PathBuf {
    if let Some(p) = option_env!("CARGO_BIN_EXE_editor-code-mode")
        && name == "editor-code-mode"
    {
        return PathBuf::from(p);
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

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

// ── The reproducible case ─────────────────────────────────────────

const CASE_FROM: &str = "settings";
const CASE_EVENT: &str = "escape";
const CASE_TO: &str = "playing";
const CASE_KIND: &str = "pop_to_root";

fn seed_config_text() -> String {
    serde_json::to_string_pretty(&default_config()).expect("seed config serializes")
}

fn write_seed(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, seed_config_text()).unwrap();
    path
}

fn kind_wire(kind: &NavKind) -> &'static str {
    match kind {
        NavKind::Push => "push",
        NavKind::Pop => "pop",
        NavKind::PopToRoot => "pop_to_root",
        NavKind::Replace => "replace",
    }
}

/// Canonical comparison view of one channel's outcome: document
/// order, per-screen items, every transition destination, and
/// the resolved drive (escape → focus_next → activate → escape)
/// over a fresh stack built from the read-back config.
#[derive(Debug, PartialEq)]
struct CanonScreen {
    id: String,
    phase: String,
    items: Vec<(String, String)>,
}

#[derive(Debug, PartialEq)]
struct Canon {
    root: String,
    screens: Vec<CanonScreen>,
    destinations: Vec<(String, String, String, String)>,
    drive_stack: Vec<String>,
    drive_phase: String,
    drive_focused: Option<String>,
}

fn drive(config: &ScreenFlowConfig) -> (Vec<String>, String, Option<String>) {
    let mut stack = ScreenStack::new(config.clone()).expect("read-back config builds a stack");
    stack.escape().expect("escape opens pause");
    stack.move_focus(1);
    stack.activate_focused().expect("activate opens settings");
    stack.escape().expect("escape leaves settings");
    (
        stack.screen_ids().iter().map(|s| s.to_string()).collect(),
        stack.phase().name().to_string(),
        stack.focused_item().map(str::to_string),
    )
}

fn canon_of_config(config: &ScreenFlowConfig) -> Canon {
    validate_config(config).expect("read-back config validates");
    let (drive_stack, drive_phase, drive_focused) = drive(config);
    Canon {
        root: config.root.clone(),
        screens: config
            .screens
            .iter()
            .map(|s| CanonScreen {
                id: s.id.clone(),
                phase: s.phase.clone(),
                items: s
                    .items
                    .iter()
                    .map(|i| (i.id.clone(), i.action.clone()))
                    .collect(),
            })
            .collect(),
        destinations: config
            .transitions
            .iter()
            .map(|t| {
                (
                    t.from.clone(),
                    t.event.clone(),
                    t.to.clone(),
                    kind_wire(&t.kind).to_string(),
                )
            })
            .collect(),
        drive_stack,
        drive_phase,
        drive_focused,
    }
}

/// Hand-written expected outcome (independent oracle: the seed
/// document with exactly the settings/escape edge retargeted,
/// and the drive that edge resolves to — straight back to the
/// playing root, not to pause).
fn expected_canon() -> Canon {
    let item = |id: &str, action: &str| (id.to_string(), action.to_string());
    Canon {
        root: "playing".to_string(),
        screens: vec![
            CanonScreen {
                id: "playing".to_string(),
                phase: "Playing".to_string(),
                items: vec![],
            },
            CanonScreen {
                id: "pause".to_string(),
                phase: "Paused".to_string(),
                items: vec![
                    item("resume", "pop_to_root"),
                    item("settings", "push:settings"),
                    item("quit", "host:quit"),
                ],
            },
            CanonScreen {
                id: "settings".to_string(),
                phase: "Settings".to_string(),
                items: vec![item("back", "pop"), item("volume", "host:setting:volume")],
            },
        ],
        destinations: vec![
            (
                "playing".to_string(),
                "escape".to_string(),
                "pause".to_string(),
                "push".to_string(),
            ),
            (
                "pause".to_string(),
                "escape".to_string(),
                "playing".to_string(),
                "pop_to_root".to_string(),
            ),
            (
                "settings".to_string(),
                "escape".to_string(),
                "playing".to_string(),
                "pop_to_root".to_string(),
            ),
        ],
        drive_stack: vec!["playing".to_string()],
        drive_phase: "Playing".to_string(),
        drive_focused: None,
    }
}

fn read_back_canon(config_path: &Path) -> Canon {
    let bytes = std::fs::read(config_path)
        .unwrap_or_else(|e| panic!("read {}: {e}", config_path.display()));
    let config: ScreenFlowConfig = serde_json::from_slice(&bytes).expect("stored config parses");
    canon_of_config(&config)
}

fn assert_same_case(channel: &str, got: &Canon, expected: &Canon) {
    assert_eq!(got.root, expected.root, "{channel} root");
    assert_eq!(got.screens, expected.screens, "{channel} screens/items");
    assert_eq!(
        got.destinations, expected.destinations,
        "{channel} transition destinations"
    );
    assert_eq!(
        got.drive_stack, expected.drive_stack,
        "{channel} resolved drive stack"
    );
    assert_eq!(
        got.drive_phase, expected.drive_phase,
        "{channel} resolved drive phase"
    );
    assert_eq!(
        got.drive_focused, expected.drive_focused,
        "{channel} resolved drive focus"
    );
}

// ── CLI channel helpers ───────────────────────────────────────────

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
    serde_json::from_slice(&out.stdout).expect("stdout is JSON")
}

fn cli_err_envelope(args: &[&str]) -> (i32, Value) {
    let out = run_cli(args);
    let code = out.status.code().expect("exit code");
    assert_ne!(code, 0, "expected CLI failure for {args:?}");
    assert!(out.stdout.is_empty(), "failure writes nothing to stdout");
    let envelope: Value = serde_json::from_slice(&out.stderr).expect("stderr is JSON");
    assert_eq!(envelope["ok"], json!(false));
    (code, envelope)
}

fn set_cli_args(
    config: &Path,
    from: &str,
    event: &str,
    to: &str,
    kind: &str,
    expected_revision: Option<&str>,
) -> Vec<String> {
    let mut args = vec![
        "screen-flow-set-transition".to_string(),
        "--config".to_string(),
        config.display().to_string(),
        "--from".to_string(),
        from.to_string(),
        "--event".to_string(),
        event.to_string(),
        "--to".to_string(),
        to.to_string(),
        "--kind".to_string(),
        kind.to_string(),
    ];
    if let Some(revision) = expected_revision {
        args.push("--expected-revision".to_string());
        args.push(revision.to_string());
    }
    args
}

fn case_cli_args(config: &Path) -> Vec<String> {
    let seed_sha = sha256_hex(&std::fs::read(config).expect("seed readable"));
    set_cli_args(
        config,
        CASE_FROM,
        CASE_EVENT,
        CASE_TO,
        CASE_KIND,
        Some(&seed_sha),
    )
}

fn assert_set_envelope(envelope: &Value, config: &Path) {
    assert_eq!(envelope["ok"], json!(true));
    assert_eq!(envelope["command"], json!("screen-flow-set-transition"));
    assert_eq!(envelope["from"], json!(CASE_FROM));
    assert_eq!(envelope["event"], json!(CASE_EVENT));
    assert_eq!(envelope["to"], json!(CASE_TO));
    assert_eq!(envelope["kind"], json!(CASE_KIND));
    assert_eq!(envelope["resolved_phase"], json!("Playing"));
    assert_eq!(envelope["screens"], json!(3));
    assert_eq!(envelope["transitions"], json!(3));
    let written = std::fs::read(config).expect("written config readable");
    assert_eq!(
        envelope["revision"],
        json!(sha256_hex(&written)),
        "reported revision must be the written bytes digest: {envelope}"
    );
}

// ── MCP channel helpers (patterned on capability_channels_793) ────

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
                "clientInfo": { "name": "task805-screen-flow", "version": "0.1.0" }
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

// ── AC1 + AC2: Rust service, CLI and discovery ────────────────────

#[test]
fn rust_service_cli_and_discovery_agree_on_the_case() {
    let dir = TempDir::new("service-cli");
    let expected = expected_canon();

    // Seed contrast (independent oracle sanity): the same drive
    // over the untouched default flow lands back on pause.
    let (seed_stack, seed_phase, seed_focused) = drive(&default_config());
    assert_eq!(seed_stack, ["playing", "pause"]);
    assert_eq!(seed_phase, "Paused");
    assert_eq!(seed_focused.as_deref(), Some("settings"));

    // Rust service channel: one session edit + save (the TASK-778
    // lifecycle over the pure contract), then one read of the
    // saved config — no GUI anywhere in the path.
    let mut session = ScreenFlowSession::new();
    session
        .set_transition(CASE_FROM, CASE_EVENT, CASE_TO, NavKind::PopToRoot)
        .expect("declared edge exists");
    session.save().expect("valid draft saves");
    assert_same_case("rust-service", &canon_of_config(session.saved()), &expected);

    // CLI channel: the real binary over the same inputs.
    let cli_config = write_seed(dir.path(), "cli-flow.json");
    let args = case_cli_args(&cli_config);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let envelope = cli_ok(&arg_refs);
    assert_set_envelope(&envelope, &cli_config);
    let cli_readback = read_back_canon(&cli_config);
    assert_same_case("cli", &cli_readback, &expected);

    // AC1 discovery: the passport names the input entry point,
    // effect, permission and surfaces; the real `capabilities`
    // discovery payload carries the same contract.
    let passports = editor_protocol::passports();
    let passport = editor_protocol::passport_by_id(&passports, "screen_flow.set_transition")
        .expect("screen_flow.set_transition passport exists");
    assert_eq!(
        passport.contract,
        "editor-scene-cli screen-flow-set-transition"
    );
    assert_eq!(
        passport.effect,
        editor_protocol::CapabilityEffect::ExternalWrite
    );
    assert_eq!(passport.required_permission, "project.external-write");
    assert!(passport.implemented && passport.authorized && passport.verified);
    assert_eq!(passport.evidence, editor_protocol::EvidenceStatus::Pass);
    for surface in [
        editor_protocol::CapabilitySurface::Cli,
        editor_protocol::CapabilitySurface::Sdk,
        editor_protocol::CapabilitySurface::Mcp,
        editor_protocol::CapabilitySurface::CodeMode,
    ] {
        assert!(
            passport.surfaces.contains(&surface),
            "screen_flow.set_transition must declare surface {surface:?}"
        );
    }
    let discovery = cli_ok(&["capabilities"]);
    let entry = discovery["capabilities"]
        .as_array()
        .expect("capabilities array")
        .iter()
        .find(|c| c["id"] == json!("screen_flow.set_transition"))
        .expect("screen_flow.set_transition in discovered capabilities");
    assert_eq!(
        entry["contract"],
        json!("editor-scene-cli screen-flow-set-transition")
    );
    assert_eq!(entry["effect"], json!("external-write"));
    let discovered_passport = discovery["passports"]
        .as_array()
        .expect("passports array")
        .iter()
        .find(|p| p["id"] == json!("screen_flow.set_transition"))
        .expect("screen_flow.set_transition in discovered passports");
    assert_eq!(
        discovered_passport["required_permission"],
        json!("project.external-write")
    );
}

// ── AC2: SDK server and MCP channels ──────────────────────────────

#[test]
fn sdk_server_and_mcp_agree_then_mcp_readonly_denies() {
    let dir = TempDir::new("sdk-mcp");
    let expected = expected_canon();

    // SDK server channel: Rust server binary, shared args
    // dispatch, consumed by the Rust SdkClient.
    let sdk_config = write_seed(dir.path(), "sdk-flow.json");
    let mut sdk = SdkClient::spawn(dir.path());
    let envelope = sdk.args_ok(case_cli_args(&sdk_config));
    assert_set_envelope(&envelope, &sdk_config);
    let sdk_readback = read_back_canon(&sdk_config);
    assert_same_case("sdk-server", &sdk_readback, &expected);
    let close = sdk.call(json!({ "method": "session.close", "params": {} }));
    assert_eq!(close["ok"], json!(true));
    std::thread::sleep(Duration::from_millis(300));
    let status = sdk
        .try_wait()
        .expect("poll child after close")
        .expect("child exits after session.close");
    assert!(status.success(), "clean SDK shutdown, got {status}");

    // MCP channel: generic op over the same shared dispatch.
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let mcp_config = write_seed(dir.path(), "mcp-flow.json");
    let mcp_seed_sha = sha256_hex(&std::fs::read(&mcp_config).unwrap());
    let mut mcp = McpClient::spawn(&project, &[]);
    mcp.handshake();
    let listed = mcp.request("tools/list", json!({}));
    let discovered: Vec<String> = listed["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .map(|t| t["name"].as_str().expect("tool name").to_string())
        .collect();
    assert!(
        discovered.iter().any(|n| n == "screen_flow.set_transition"),
        "tools/list must announce screen_flow.set_transition: {discovered:?}"
    );
    let result = mcp.call(
        "screen_flow.set_transition",
        json!({
            "config_path": mcp_config.display().to_string(),
            "from": CASE_FROM,
            "event": CASE_EVENT,
            "to": CASE_TO,
            "kind": CASE_KIND,
            "expected_revision": mcp_seed_sha,
        }),
    );
    assert_eq!(result["to"], json!(CASE_TO));
    assert_eq!(result["kind"], json!(CASE_KIND));
    assert_eq!(result["resolved_phase"], json!("Playing"));
    let mcp_readback = read_back_canon(&mcp_config);
    assert_same_case("mcp", &mcp_readback, &expected);
    mcp.shutdown();

    // AC3 permission lane: a --read-only MCP server denies the
    // external-write edit before dispatch; nothing is written.
    let denied_config = write_seed(dir.path(), "denied-flow.json");
    let denied_before = std::fs::read(&denied_config).unwrap();
    let mut readonly = McpClient::spawn(&project, &["--read-only"]);
    readonly.handshake();
    let denied = readonly.call_error(
        "screen_flow.set_transition",
        json!({
            "config_path": denied_config.display().to_string(),
            "from": CASE_FROM,
            "event": CASE_EVENT,
            "to": CASE_TO,
            "kind": CASE_KIND,
        }),
    );
    assert_eq!(
        denied["error"]["code"],
        json!("permission_denied"),
        "read-only denial: {denied}"
    );
    readonly.shutdown();
    assert_eq!(
        std::fs::read(&denied_config).expect("config survives denial"),
        denied_before,
        "denied call must write nothing (independent read-back)"
    );
}

// ── AC3: invalid input / stale revision rejected, nothing written ──

fn assert_config_unchanged(config: &Path, before: &[u8]) {
    assert_eq!(
        std::fs::read(config).expect("config survives rejection"),
        before,
        "rejection must leave the config byte-identical (independent read-back)"
    );
}

#[test]
fn rust_and_cli_rejections_write_nothing() {
    // Rust lane: a dangling destination lands in the draft but
    // `save` blocks it; the saved config stays the default flow.
    let mut session = ScreenFlowSession::new();
    session
        .set_transition(CASE_FROM, CASE_EVENT, "ghost", NavKind::Replace)
        .expect("declared edge exists (draft may dangle)");
    assert!(
        session.save().is_err(),
        "dangling destination must block save"
    );
    assert_eq!(
        session.saved(),
        &default_config(),
        "blocked save leaves the saved flow untouched"
    );

    let dir = TempDir::new("reject-cli");
    let config = write_seed(dir.path(), "flow.json");
    let before = std::fs::read(&config).unwrap();
    let seed_sha = sha256_hex(&before);

    // Dangling destination: validation rejects, nothing written.
    let args = set_cli_args(&config, CASE_FROM, CASE_EVENT, "ghost", "replace", None);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (code, envelope) = cli_err_envelope(&arg_refs);
    assert_eq!(code, 5, "invalid input exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    assert_config_unchanged(&config, &before);

    // Unknown edge (no such declared transition).
    let args = set_cli_args(&config, "playing", "open_settings", "pause", "push", None);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (code, envelope) = cli_err_envelope(&arg_refs);
    assert_eq!(code, 3, "not found exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("not_found"));
    assert_config_unchanged(&config, &before);

    // Unknown --kind spelling.
    let args = set_cli_args(&config, CASE_FROM, CASE_EVENT, CASE_TO, "teleport", None);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (code, envelope) = cli_err_envelope(&arg_refs);
    assert_eq!(code, 5, "invalid kind exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    assert_config_unchanged(&config, &before);

    // Stale expected revision: refuses before applying.
    let stale = "0".repeat(64);
    let args = set_cli_args(
        &config,
        CASE_FROM,
        CASE_EVENT,
        CASE_TO,
        CASE_KIND,
        Some(&stale),
    );
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (code, envelope) = cli_err_envelope(&arg_refs);
    assert_eq!(code, 4, "revision conflict exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("revision_conflict"));
    assert_eq!(envelope["error"]["expected_revision"], json!(stale));
    assert_eq!(envelope["error"]["actual_revision"], json!(seed_sha));
    assert_config_unchanged(&config, &before);

    // Malformed config file: parse rejects, bytes untouched.
    let bad = dir.path().join("bad-flow.json");
    std::fs::write(&bad, "this is not a screen flow").unwrap();
    let bad_before = std::fs::read(&bad).unwrap();
    let args = set_cli_args(&bad, CASE_FROM, CASE_EVENT, CASE_TO, CASE_KIND, None);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (code, envelope) = cli_err_envelope(&arg_refs);
    assert_eq!(code, 5, "malformed config exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    assert_config_unchanged(&bad, &bad_before);
}

#[test]
fn mcp_rejections_match_cli_and_write_nothing() {
    let dir = TempDir::new("reject-mcp");
    let config = write_seed(dir.path(), "flow.json");
    let before = std::fs::read(&config).unwrap();
    let seed_sha = sha256_hex(&before);

    // The CLI envelope for the same dangling input (the
    // equivalence the MCP lane must match by construction).
    let args = set_cli_args(&config, CASE_FROM, CASE_EVENT, "ghost", "replace", None);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (cli_code, cli_envelope) = cli_err_envelope(&arg_refs);
    assert_eq!(cli_code, 5);
    assert_eq!(cli_envelope["error"]["code"], json!("invalid_input"));

    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let mut mcp = McpClient::spawn(&project, &[]);
    mcp.handshake();
    let denied = mcp.call_error(
        "screen_flow.set_transition",
        json!({
            "config_path": config.display().to_string(),
            "from": CASE_FROM,
            "event": CASE_EVENT,
            "to": "ghost",
            "kind": "replace",
        }),
    );
    assert_eq!(
        denied["error"]["code"], cli_envelope["error"]["code"],
        "MCP rejection code must equal the CLI code: {denied}"
    );
    assert_config_unchanged(&config, &before);

    // Stale revision equivalence (same case, real destination).
    let stale = "0".repeat(64);
    let stale_result = mcp.call_error(
        "screen_flow.set_transition",
        json!({
            "config_path": config.display().to_string(),
            "from": CASE_FROM,
            "event": CASE_EVENT,
            "to": CASE_TO,
            "kind": CASE_KIND,
            "expected_revision": stale,
        }),
    );
    mcp.shutdown();
    assert_eq!(
        stale_result["error"]["code"],
        json!("revision_conflict"),
        "{stale_result}"
    );
    assert_eq!(stale_result["error"]["expected_revision"], json!(stale));
    assert_eq!(stale_result["error"]["actual_revision"], json!(seed_sha));
    assert_config_unchanged(&config, &before);
}

// ── AC2: Code Mode (--plan execution + discovery) and WebMCP ──────

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn read_child_stdout(child: &mut ChildGuard, deadline_secs: u64, what: &str) -> Value {
    let stdout = child.0.stdout.take().expect("child stdout");
    let (tx, rx) = channel::<String>();
    std::thread::spawn(move || {
        let mut text = String::new();
        let mut reader = BufReader::new(stdout);
        let _ = reader.read_to_string(&mut text);
        let _ = tx.send(text);
    });
    let deadline = Instant::now() + Duration::from_secs(deadline_secs);
    loop {
        if child.0.try_wait().expect("wait editor-code-mode").is_some() {
            let text = rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
            return serde_json::from_str(text.trim()).expect("envelope is one JSON object");
        }
        assert!(
            Instant::now() < deadline,
            "{what} did not finish within {deadline_secs}s"
        );
    }
}

/// `--program` lane with the provider env scrubbed: must fail
/// closed and report the derived allowlist (799 pattern).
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
    let mut child = ChildGuard(cmd.spawn().expect("spawn editor-code-mode"));
    read_child_stdout(&mut child, 60, "editor-code-mode")
}

/// `--plan` data lane with the provider env scrubbed: data steps
/// never consult a provider (TASK-625).
fn run_code_mode_plan(project: &Path, plan: &Path, extra_args: &[&str]) -> Value {
    let mut cmd = Command::new(sibling_binary("editor-code-mode"));
    cmd.arg("--project-dir")
        .arg(project)
        .arg("--plan")
        .arg(plan)
        .args(extra_args)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .env_remove("EDITOR_CODEMODE_OPENSANDBOX_URL")
        .env_remove("EDITOR_CODEMODE_OPENSANDBOX_API_KEY")
        .env_remove("EDITOR_CODEMODE_OPENSANDBOX_IMAGE");
    let mut child = ChildGuard(cmd.spawn().expect("spawn editor-code-mode --plan"));
    read_child_stdout(&mut child, 60, "editor-code-mode --plan")
}

fn write_plan(dir: &Path, config: &Path) -> PathBuf {
    let plan = json!({
        "version": 1,
        "steps": [
            { "id": "retarget", "tool": "screen_flow.set_transition", "args": {
                "config_path": config.display().to_string(),
                "from": CASE_FROM,
                "event": CASE_EVENT,
                "to": CASE_TO,
                "kind": CASE_KIND } },
        ]
    });
    let path = dir.join("retarget-plan.json");
    std::fs::write(&path, serde_json::to_string_pretty(&plan).unwrap()).unwrap();
    path
}

#[test]
fn codemode_plan_execution_and_webmcp_host_delivery() {
    // Derived Code Mode surface contains screen_flow.set_transition
    // (Mcp + CodeMode surfaces, full external-write derivation).
    let derived: Vec<String> = editor_protocol::derived_codemode_tools()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    assert!(
        derived.iter().any(|n| n == "screen_flow.set_transition"),
        "derived Code Mode surface must contain screen_flow.set_transition: {derived:?}"
    );

    let dir = TempDir::new("codemode");
    let project = dir.path().join("project");

    // Default fail-closed allowlist excludes it (external-write);
    // --allow-external-write restores it. The --program lane
    // without a provider stays NOT_RUN (provider_unavailable is
    // asserted, never success).
    let envelope = run_code_mode_failclosed(&project, &[]);
    assert_eq!(
        envelope["outcome"],
        json!("provider_unavailable"),
        "without a provider the run must fail closed: {envelope}"
    );
    let allowlist: Vec<String> = envelope["allowlist"]
        .as_array()
        .expect("allowlist array")
        .iter()
        .map(|v| v.as_str().expect("allowlist entry").to_string())
        .collect();
    assert!(
        !allowlist.iter().any(|n| n == "screen_flow.set_transition"),
        "default allowlist must exclude external-write screen_flow.set_transition"
    );
    let envelope = run_code_mode_failclosed(&project, &["--allow-external-write"]);
    assert_eq!(envelope["outcome"], json!("provider_unavailable"));
    let allowlist: Vec<String> = envelope["allowlist"]
        .as_array()
        .expect("allowlist array")
        .iter()
        .map(|v| v.as_str().expect("allowlist entry").to_string())
        .collect();
    assert!(
        allowlist.iter().any(|n| n == "screen_flow.set_transition"),
        "--allow-external-write must restore screen_flow.set_transition discovery"
    );

    // --plan lane: without naming the tool the bridge denies the
    // step and nothing is written.
    let config = write_seed(dir.path(), "codemode-flow.json");
    let before = std::fs::read(&config).unwrap();
    let plan = write_plan(dir.path(), &config);
    let denied = run_code_mode_plan(&project, &plan, &[]);
    assert_eq!(denied["ok"], json!(false), "denied plan: {denied}");
    assert_eq!(denied["outcome"], json!("program_error"));
    assert_eq!(denied["denied_calls"], json!(1));
    assert_eq!(denied["steps"][0]["ok"], json!(false));
    assert_eq!(denied["steps"][0]["error"]["code"], json!("denied"));
    assert_config_unchanged(&config, &before);

    // --plan lane with the tool named: the case executes for real
    // through the bridge; the posterior config read must match
    // the same canonical case as every other channel.
    let envelope = run_code_mode_plan(
        &project,
        &plan,
        &["--allow-tool", "screen_flow.set_transition"],
    );
    assert_eq!(envelope["outcome"], json!("completed"), "{envelope}");
    assert_eq!(envelope["ok"], json!(true));
    assert_eq!(envelope["mode"], json!("data-plan"));
    assert_eq!(envelope["denied_calls"], json!(0));
    assert_eq!(envelope["steps"][0]["ok"], json!(true));
    assert_eq!(envelope["steps"][0]["result"]["to"], json!(CASE_TO));
    assert_eq!(
        envelope["steps"][0]["result"]["resolved_phase"],
        json!("Playing")
    );
    let readback = read_back_canon(&config);
    assert_same_case("code-mode-plan", &readback, &expected_canon());

    // WebMCP host delivery: no WebMcp surface, no derived
    // browser tool, absence reads not-on-surface — the case is
    // delivered to the native host and the browser gains no
    // filesystem capability.
    let passports = editor_protocol::passports();
    let passport = editor_protocol::passport_by_id(&passports, "screen_flow.set_transition")
        .expect("screen_flow.set_transition passport exists");
    assert!(
        !passport
            .surfaces
            .contains(&editor_protocol::CapabilitySurface::WebMcp),
        "screen_flow.set_transition requires a host file: no WebMcp surface"
    );
    let webmcp_tools: Vec<String> = editor_protocol::derived_webmcp_tools()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    assert!(
        !webmcp_tools
            .iter()
            .any(|n| n == "screen_flow.set_transition"),
        "screen_flow.set_transition must not derive a WebMCP tool"
    );
    assert_eq!(
        editor_protocol::capability_absence(
            Some(passport),
            Some(editor_protocol::CapabilitySurface::WebMcp),
        ),
        Some(editor_protocol::CapabilityAbsence::NotOnSurface),
        "WebMCP absence must read as not-on-surface (host delivery)"
    );
    let view = editor_protocol::channel_view(
        passport,
        Some(editor_protocol::CapabilitySurface::WebMcp),
        false,
        None,
    );
    assert_eq!(
        view.last_effect_outcome(),
        editor_protocol::CheckedOutcome::NotRun,
        "no browser session effect may be claimed for screen_flow.set_transition"
    );
}
