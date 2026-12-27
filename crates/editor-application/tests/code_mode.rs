//! TASK-177 integration tests against the real
//! `editor-code-mode` binary, reworked for TASK-189: the agent
//! program now runs INSIDE an OpenSandbox sandbox (Docker
//! runtime + execd) — never on the host — and reaches the MCP
//! tools only through the host-enforced file bridge.
//!
//! Two groups:
//! - Always-run (no provider needed): the fail-closed gate.
//!   Without a configured provider, or with an unreachable one,
//!   the binary must reject with `provider_unavailable` and
//!   execute nothing anywhere.
//! - Provider tests (`#[ignore]`): they need the local
//!   OpenSandbox server documented in
//!   `docs/code-mode-opensandbox.md` (loopback, local images
//!   only). Run them with:
//!   `bld rust cargo test -p editor-application --test code_mode -- --ignored`
//!   They cover: the composed example program (fixture) creating
//!   and validating a real scene in one execution;
//!   composed-vs-direct measurement with the same work;
//!   allowlist denial; bridge path denial; host-secret and
//!   provider-key absence inside the sandbox; egress denial;
//!   cgroup resource limits; timeout/output/call budget cuts;
//!   and sandbox deletion after every run. No test in this file
//!   executes untrusted code on the host.
//!
//! The provider tests were executed against the documented
//! local server on 2026-12-23 (TASK-189 evidence); the
//! measurement prints `MEASURE` lines — run with `--nocapture`
//! to see them. LLM tokens are NOT_RUN (no LLM in this loop):
//! `payload_bytes` is a declared byte proxy, never relabelled.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use editor_model::SceneDocument;
use serde_json::{Value, json};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Default provider endpoint of the documented local deployment
/// (override with `TASK189_TEST_OPENSANDBOX_URL`).
fn test_provider_url() -> String {
    std::env::var("TASK189_TEST_OPENSANDBOX_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:18089".to_string())
}

/// Default synthetic API key of the documented local deployment
/// (override with `TASK189_TEST_OPENSANDBOX_API_KEY`). It is a
/// throwaway loopback-only credential, never a real secret.
fn test_provider_key() -> String {
    std::env::var("TASK189_TEST_OPENSANDBOX_API_KEY")
        .unwrap_or_else(|_| "task189-local-probe-key".to_string())
}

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
            "bevy2d-codemode-{tag}-{}-{n}-{nanos}",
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

/// Owning guard for a spawned child: kill + wait on drop.
struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn code_mode_binary() -> PathBuf {
    if let Some(p) = option_env!("CARGO_BIN_EXE_editor-code-mode") {
        return PathBuf::from(p);
    }
    let exe = std::env::current_exe().expect("test exe path");
    let candidate = exe
        .parent()
        .and_then(|deps| deps.parent())
        .map(|profile| profile.join("editor-code-mode"))
        .expect("binary sibling of the test target dir");
    assert!(
        candidate.exists(),
        "editor-code-mode binary at {}",
        candidate.display()
    );
    candidate
}

fn mcp_binary() -> PathBuf {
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
        "editor-mcp-server binary at {}",
        candidate.display()
    );
    candidate
}

fn fixture_program() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/code_mode_compose.js")
}

/// Write an inline probe program into `dir` and return its path.
fn write_program(dir: &Path, name: &str, source: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, source).unwrap();
    path
}

/// One completed `editor-code-mode` invocation.
struct CodeModeRun {
    envelope: Value,
    exit_code: i32,
    /// Wall time of the whole binary invocation (spawn to exit).
    wall: Duration,
}

/// Run the host binary against `program` in `project`. Provider
/// configuration is ALWAYS scrubbed from the child environment
/// first (the test process env must never configure the binary
/// by accident); when `provider` is `Some((url, key))` it is set
/// explicitly through the documented env vars. Panics if the
/// binary does not finish within 60 s (and kills it first).
fn run_code_mode(
    project: &Path,
    program: &Path,
    extra_args: &[&str],
    host_env: &[(&str, &str)],
    provider: Option<(&str, &str)>,
) -> CodeModeRun {
    let mut cmd = Command::new(code_mode_binary());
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
    if let Some((url, key)) = provider {
        cmd.env("EDITOR_CODEMODE_OPENSANDBOX_URL", url)
            .env("EDITOR_CODEMODE_OPENSANDBOX_API_KEY", key);
    }
    for (key, value) in host_env {
        cmd.env(key, value);
    }
    let started = Instant::now();
    let mut child = ChildGuard(cmd.spawn().expect("spawn editor-code-mode"));
    let stdout = child.0.stdout.take().expect("child stdout");
    let (tx, rx) = channel::<String>();
    std::thread::spawn(move || {
        let mut text = String::new();
        let mut reader = BufReader::new(stdout);
        let _ = reader.read_to_string(&mut text);
        let _ = tx.send(text);
    });
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(status) = child.0.try_wait().expect("wait editor-code-mode") {
            let text = rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
            let envelope: Value =
                serde_json::from_str(text.trim()).expect("envelope is one JSON object");
            return CodeModeRun {
                envelope,
                exit_code: status.code().unwrap_or(-1),
                wall: started.elapsed(),
            };
        }
        assert!(
            Instant::now() < deadline,
            "editor-code-mode did not finish within 60s"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Run against the documented local provider (see file header).
fn run_with_provider(
    project: &Path,
    program: &Path,
    extra_args: &[&str],
    host_env: &[(&str, &str)],
) -> CodeModeRun {
    run_code_mode(
        project,
        program,
        extra_args,
        host_env,
        Some((&test_provider_url(), &test_provider_key())),
    )
}

/// A loopback port that is closed right now (bind :0, take the
/// port, drop the listener) — the unreachable-provider target.
fn closed_loopback_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    let port = listener.local_addr().expect("local addr").port();
    drop(listener);
    port
}

/// Minimal raw HTTP GET status probe against the local control
/// plane (tests carry no HTTP client dependency).
fn control_get_status(url: &str, path: &str, api_key: &str) -> Option<u16> {
    let authority = url
        .strip_prefix("http://")
        .unwrap_or(url)
        .split('/')
        .next()
        .unwrap_or("");
    let mut stream = std::net::TcpStream::connect(authority).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {authority}\r\nOPEN-SANDBOX-API-KEY: {api_key}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).ok()?;
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line).ok()?;
    status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
}

/// Assert the run's sandbox is gone from the control plane
/// (404), polling briefly because deletion completes async.
fn assert_sandbox_deleted(envelope: &Value) {
    let sandbox_id = envelope["sandbox_id"]
        .as_str()
        .expect("envelope carries sandbox_id")
        .to_string();
    let path = format!("/sandboxes/{sandbox_id}");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if control_get_status(&test_provider_url(), &path, &test_provider_key()) == Some(404) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "sandbox {sandbox_id} still exists 10s after the run"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Minimal direct MCP client (pattern of the TASK-176 test) used
/// for the composed-vs-direct measurement. Counts the JSON-RPC
/// request+response line bytes of `tools/call` traffic after
/// `take_payload()` is called post-handshake.
struct DirectClient {
    _child: ChildGuard,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: u64,
    payload_bytes: u64,
}

impl DirectClient {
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
            _child: ChildGuard(child),
            stdin: Some(stdin),
            lines: rx,
            next_id: 0,
            payload_bytes: 0,
        }
    }

    fn send(&mut self, value: &Value) {
        let mut line = serde_json::to_string(value).unwrap();
        line.push('\n');
        self.payload_bytes += line.len() as u64;
        let stdin = self.stdin.as_mut().expect("stdin open");
        stdin.write_all(line.as_bytes()).expect("write to server");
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
                Err(RecvTimeoutError::Timeout) => panic!("timeout waiting for {method}"),
                Err(RecvTimeoutError::Disconnected) => panic!("server closed during {method}"),
            };
            self.payload_bytes += line.len() as u64 + 1;
            let msg: Value = serde_json::from_str(&line).expect("server line is JSON");
            if msg.get("id").and_then(Value::as_u64) == Some(id) {
                assert!(msg.get("error").is_none(), "wire error for {method}: {msg}");
                return msg.get("result").cloned().expect("result present");
            }
        }
    }

    fn handshake(&mut self) {
        self.request(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "task189-direct", "version": "0.1.0" }
            }),
        );
        self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        // Measurement counts only the tools/call sequence below.
        self.payload_bytes = 0;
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
        result["structuredContent"].clone()
    }
}

/// The same document the fixture program saves, built in Rust so
/// the direct measurement performs exactly the composed work.
fn composed_document() -> Value {
    json!({
        "version": "0.1",
        "scene_id": "scene-composed",
        "name": "Composed",
        "entities": [
            { "id": "ent_player", "name": "Player", "components": [
                { "type_id": "editor.Transform2D",
                  "values": { "translation": { "x": 10, "y": 20 } } } ] },
            { "id": "ent_coin", "name": "Coin", "components": [
                { "type_id": "editor.Transform2D",
                  "values": { "translation": { "x": 30, "y": 5 } } } ] },
        ],
    })
}

#[test]
fn fail_closed_without_provider_configured() {
    let tmp = TempDir::new("nocfg");
    let project = tmp.path().join("project");
    let program = write_program(
        tmp.path(),
        "would-write.js",
        r#"
await mcp.sceneCreate({ path: "scenes/blocked.scene.json", scene_id: "x", name: "X" });
console.log("EXECUTED_ON_HOST");
"#,
    );

    // No provider env, no flags: the run must be rejected before
    // anything executes (TASK-189 fail-closed gate).
    let run = run_code_mode(&project, &program, &[], &[], None);
    assert_eq!(run.exit_code, 9, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "provider_unavailable");
    assert_eq!(run.envelope["ok"], false);
    assert_eq!(run.envelope["mcp_calls"], 0);
    assert_eq!(run.envelope["sandbox_id"], Value::Null);
    let error = run.envelope["error"].as_str().unwrap_or_default();
    assert!(
        error.contains("no OpenSandbox provider configured"),
        "error: {error:?}"
    );
    assert!(
        !project.join("scenes/blocked.scene.json").exists(),
        "rejected run must not write through MCP"
    );
}

#[test]
fn fail_closed_with_unreachable_provider() {
    let tmp = TempDir::new("unreachable");
    let project = tmp.path().join("project");
    let program = write_program(
        tmp.path(),
        "would-write.js",
        r#"
await mcp.sceneCreate({ path: "scenes/blocked.scene.json", scene_id: "x", name: "X" });
console.log("EXECUTED_ON_HOST");
"#,
    );
    let url = format!("http://127.0.0.1:{}", closed_loopback_port());
    let url_arg = format!("--opensandbox-url={url}");

    let run = run_code_mode(
        &project,
        &program,
        &[&url_arg, "--timeout-ms=5000"],
        &[],
        None,
    );
    assert_eq!(run.exit_code, 9, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "provider_unavailable");
    assert_eq!(run.envelope["mcp_calls"], 0);
    assert_eq!(run.envelope["sandbox_id"], Value::Null);
    let error = run.envelope["error"].as_str().unwrap_or_default();
    assert!(
        error.contains("provider unavailable") && error.contains("nothing was executed"),
        "error: {error:?}"
    );
    assert!(
        !project.join("scenes/blocked.scene.json").exists(),
        "rejected run must not write through MCP"
    );
}

/// TASK-305 helpers: the catalog-derived Code Mode tool sets,
/// split by passport effect. Expected sets are always derived
/// from the passports, never hand-listed.
fn derived_codemode_all() -> Vec<String> {
    let mut tools: Vec<String> = editor_protocol::derived_codemode_tools()
        .into_iter()
        .map(|(tool, _)| tool)
        .collect();
    tools.sort();
    tools
}

fn derived_codemode_external_write() -> Vec<String> {
    let effects: std::collections::HashMap<&str, editor_protocol::CapabilityEffect> =
        editor_protocol::passports()
            .into_iter()
            .map(|p| (p.id, p.effect))
            .collect();
    let mut tools: Vec<String> = editor_protocol::derived_codemode_tools()
        .into_iter()
        .filter(|(_, passport_id)| {
            effects.get(passport_id) == Some(&editor_protocol::CapabilityEffect::ExternalWrite)
        })
        .map(|(tool, _)| tool)
        .collect();
    tools.sort();
    tools
}

fn envelope_allowlist(run: &CodeModeRun) -> Vec<String> {
    run.envelope["allowlist"]
        .as_array()
        .expect("allowlist array")
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect()
}

/// TASK-195 + TASK-305: the default Code Mode allowlist (visible
/// in every envelope, even fail-closed ones) is exactly the
/// catalog-derived MCP+CodeMode set MINUS the
/// `external-write`-effect tools — no hand-listed surface can
/// diverge again, and an untrusted program's default surface
/// cannot write through the bridge.
#[test]
fn derived_allowlist_matches_catalog() {
    let tmp = TempDir::new("derived-allowlist");
    let project = tmp.path().join("project");
    let program = write_program(tmp.path(), "noop.js", "console.log('noop');\n");
    let run = run_code_mode(&project, &program, &[], &[], None);
    assert_eq!(run.envelope["outcome"], "provider_unavailable");
    assert_eq!(run.envelope["allow_external_write"], false);

    let external_write = derived_codemode_external_write();
    assert!(
        !external_write.is_empty(),
        "catalog must classify some Code Mode tools external-write"
    );
    let mut expected: Vec<String> = derived_codemode_all()
        .into_iter()
        .filter(|tool| !external_write.contains(tool))
        .collect();
    expected.sort();
    let actual = envelope_allowlist(&run);
    assert_eq!(
        actual, expected,
        "default allowlist must be the catalog-derived set without external-write"
    );
    for present in ["lens.query", "capabilities.list"] {
        assert!(expected.iter().any(|t| t == present), "missing {present}");
    }
    for absent in &external_write {
        assert!(
            !actual.iter().any(|t| t == absent),
            "external-write tool {absent} must not be in the default allowlist"
        );
    }
    for absent in ["scene.create", "entity.create", "logic.create"] {
        assert!(
            !actual.iter().any(|t| t == absent),
            "{absent} is external-write and must be excluded by default"
        );
    }
    assert!(
        !expected.iter().any(|t| t == "scene.open"),
        "scene.open is a declared MCP/CodeMode exception"
    );
}

/// TASK-305: `--allow-external-write` is the explicit opt-in that
/// restores the full catalog-derived default allowlist for
/// trusted programs.
#[test]
fn allow_external_write_opt_in_restores_full_default() {
    let tmp = TempDir::new("derived-allowlist-optin");
    let project = tmp.path().join("project");
    let program = write_program(tmp.path(), "noop.js", "console.log('noop');\n");
    let run = run_code_mode(&project, &program, &["--allow-external-write"], &[], None);
    assert_eq!(run.envelope["outcome"], "provider_unavailable");
    assert_eq!(run.envelope["allow_external_write"], true);
    assert_eq!(
        envelope_allowlist(&run),
        derived_codemode_all(),
        "opt-in allowlist must be the full catalog-derived set"
    );
}

/// TASK-305: naming a tool with `--allow-tool` remains the
/// pre-existing explicit per-tool opt-in — it replaces the
/// default entirely, external-write tools included, without the
/// flag.
#[test]
fn explicit_allow_tool_names_external_write_without_flag() {
    let tmp = TempDir::new("derived-allowlist-explicit");
    let project = tmp.path().join("project");
    let program = write_program(tmp.path(), "noop.js", "console.log('noop');\n");
    let run = run_code_mode(
        &project,
        &program,
        &["--allow-tool", "scene.create"],
        &[],
        None,
    );
    assert_eq!(run.envelope["outcome"], "provider_unavailable");
    assert_eq!(run.envelope["allow_external_write"], false);
    assert_eq!(
        envelope_allowlist(&run),
        vec!["scene.create".to_string()],
        "explicit --allow-tool replaces the default, external-write included"
    );
}

#[test]
#[ignore = "requires local OpenSandbox server (docs/code-mode-opensandbox.md)"]
fn composed_program_creates_and_validates_scene() {
    let tmp = TempDir::new("composed");
    let project = tmp.path().join("project");

    // TASK-305: the fixture writes scenes, so this trusted
    // program opts into external-write tools explicitly.
    let run = run_with_provider(
        &project,
        &fixture_program(),
        &["--allow-external-write"],
        &[],
    );
    assert_eq!(run.exit_code, 0, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["ok"], true);
    assert_eq!(run.envelope["outcome"], "completed");
    assert_eq!(run.envelope["provider"], "opensandbox");
    assert!(run.envelope["sandbox_id"].is_string());
    assert!(run.envelope["execution_id"].is_string());
    assert_eq!(run.envelope["program_pid"], Value::Null);
    // discover + describe + create + save + inspect + get, all in
    // the single sandbox execution.
    assert_eq!(run.envelope["mcp_calls"], 6);
    assert_eq!(run.envelope["denied_calls"], 0);
    let tail = run.envelope["stdout_tail"].as_str().unwrap();
    assert!(
        tail.contains("COMPOSED_VALIDATED entities=2"),
        "program validation marker missing: {tail:?}"
    );

    // The stored scene is real editor JSON in the temp project
    // (written by the host-side MCP server through the bridge).
    let stored: SceneDocument =
        serde_json::from_slice(&std::fs::read(project.join("scenes/composed.scene.json")).unwrap())
            .expect("stored scene parses as SceneDocument");
    let mut names: Vec<&str> = stored.entities.iter().map(|e| e.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["Coin", "Player"]);

    assert_sandbox_deleted(&run.envelope);
}

#[test]
#[ignore = "requires local OpenSandbox server (docs/code-mode-opensandbox.md)"]
fn composed_vs_direct_mcp_measurement() {
    let tmp = TempDir::new("measure");
    let composed_project = tmp.path().join("project-composed");
    let direct_project = tmp.path().join("project-direct");

    // Composed: the fixture program does the whole job in one run.
    // TASK-305: the fixture writes scenes; opt in explicitly.
    let composed = run_with_provider(
        &composed_project,
        &fixture_program(),
        &["--allow-external-write"],
        &[],
    );
    assert_eq!(
        composed.envelope["outcome"], "completed",
        "{}",
        composed.envelope
    );
    let composed_calls = composed.envelope["mcp_calls"].as_u64().unwrap();
    let composed_ms = composed.envelope["duration_ms"].as_u64().unwrap();
    let composed_payload = composed.envelope["payload_bytes"].as_u64().unwrap();

    // Direct: the identical six operations as sequential
    // tools/call round-trips against a fresh MCP server.
    let mut direct = DirectClient::spawn(&direct_project);
    direct.handshake();
    let started = Instant::now();
    let discovered = direct.call("discover", json!({ "api": "editor-mcp", "limit": 100 }));
    assert!(
        discovered["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == "editor-mcp.scene.save")
    );
    let described = direct.call("describe", json!({ "id": "editor-mcp.scene.create" }));
    assert_eq!(described["mcp_tool"], "scene.create");
    let path = "scenes/composed.scene.json";
    let created = direct.call(
        "scene.create",
        json!({ "path": path, "scene_id": "scene-composed", "name": "Composed" }),
    );
    let saved = direct.call(
        "scene.save",
        json!({ "path": path, "document": composed_document(),
                "expected_revision": created["revision"] }),
    );
    let inspected = direct.call("inspect", json!({ "path": path, "limit": 100 }));
    assert_eq!(inspected["entity_count"], 2);
    let got = direct.call("scene.get", json!({ "path": path }));
    assert_eq!(got["revision"], saved["revision"]);
    let direct_ms = started.elapsed().as_millis() as u64;
    let direct_payload = direct.payload_bytes;
    let direct_calls: u64 = 6;

    // Same work both ways; the composed shape needs one execution
    // instead of six agent round-trips. (Composed duration now
    // includes sandbox create/upload/launch — the scope note in
    // the MEASURE lines says so; the call/payload comparison is
    // the like-for-like part.)
    assert_eq!(composed_calls, direct_calls, "same six operations");
    eprintln!(
        "MEASURE composed calls={composed_calls} duration_ms={composed_ms} \
         (scope=program execution incl. sandbox setup) payload_bytes={composed_payload} round_trips=1"
    );
    eprintln!(
        "MEASURE direct calls={direct_calls} duration_ms={direct_ms} \
         (scope=tools/call sequence) payload_bytes={direct_payload} round_trips={direct_calls}"
    );
    eprintln!("MEASURE tokens=NOT_RUN (no LLM in this loop; payload_bytes is a byte proxy)");

    // Both stores hold the equivalent scene.
    for project in [&composed_project, &direct_project] {
        let stored: SceneDocument = serde_json::from_slice(
            &std::fs::read(project.join("scenes/composed.scene.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(stored.entities.len(), 2);
    }
}

#[test]
#[ignore = "requires local OpenSandbox server (docs/code-mode-opensandbox.md)"]
fn allowlist_denial_blocks_tool_and_writes_nothing() {
    let tmp = TempDir::new("denied");
    let project = tmp.path().join("project");
    let program = write_program(
        tmp.path(),
        "denied.js",
        r#"
try {
  await mcp.sceneCreate({ path: "scenes/denied.scene.json", scene_id: "x", name: "X" });
  console.log("NOT_DENIED");
} catch (error) {
  console.log("DENIED_CODE=" + error.code);
}
try {
  await mcp.discover({ api: "editor-mcp", limit: 1 });
  console.log("DISCOVER_OK");
} catch {
  console.log("DISCOVER_FAIL");
}
"#,
    );

    let run = run_with_provider(
        &project,
        &program,
        &["--allow-tool", "discover", "--allow-tool", "inspect"],
        &[],
    );
    assert_eq!(run.exit_code, 0, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "completed");
    let tail = run.envelope["stdout_tail"].as_str().unwrap();
    assert!(tail.contains("DENIED_CODE=denied"), "tail: {tail:?}");
    assert!(tail.contains("DISCOVER_OK"), "tail: {tail:?}");
    assert_eq!(run.envelope["denied_calls"], 1);
    assert_eq!(run.envelope["mcp_calls"], 1, "only discover forwarded");
    assert!(
        !project.join("scenes/denied.scene.json").exists(),
        "denied call must not write"
    );
    assert_sandbox_deleted(&run.envelope);
}

#[test]
#[ignore = "requires local OpenSandbox server (docs/code-mode-opensandbox.md)"]
fn path_escape_denied_at_bridge() {
    let tmp = TempDir::new("pathdenied");
    let project = tmp.path().join("project");
    let program = write_program(
        tmp.path(),
        "escape.js",
        r#"
for (const bad of ["../escape.scene.json", "/tmp/task189-abs-escape.scene.json"]) {
  try {
    await mcp.sceneCreate({ path: bad, scene_id: "x", name: "X" });
    console.log("NOT_DENIED " + bad);
  } catch (error) {
    console.log("DENIED_PATH=" + error.code);
  }
}
const ok = await mcp.sceneCreate({
  path: "scenes/ok.scene.json", scene_id: "ok", name: "Ok",
});
console.log("LEGIT_OK " + ok.entity_count);
"#,
    );

    // TASK-305: the legit sceneCreate below needs the explicit
    // external-write opt-in; the escaping paths must still be
    // denied by the bridge path check, not by the allowlist.
    let run = run_with_provider(&project, &program, &["--allow-external-write"], &[]);
    assert_eq!(run.envelope["outcome"], "completed", "{}", run.envelope);
    let tail = run.envelope["stdout_tail"].as_str().unwrap();
    assert_eq!(
        tail.matches("DENIED_PATH=denied_path").count(),
        2,
        "tail: {tail:?}"
    );
    assert!(tail.contains("LEGIT_OK 0"), "tail: {tail:?}");
    assert_eq!(run.envelope["denied_calls"], 2);
    assert!(
        !tmp.path().join("escape.scene.json").exists(),
        "no escape write"
    );
    assert!(!Path::new("/tmp/task189-abs-escape.scene.json").exists());
    assert!(project.join("scenes/ok.scene.json").exists());
    assert_sandbox_deleted(&run.envelope);
}

#[test]
#[ignore = "requires local OpenSandbox server (docs/code-mode-opensandbox.md)"]
fn host_secrets_and_provider_key_absent_in_sandbox() {
    let tmp = TempDir::new("secret");
    let project = tmp.path().join("project");
    let program = write_program(
        tmp.path(),
        "env.js",
        r#"
import { writeFileSync } from "node:fs";
console.log("SENTINEL_PRESENT=" + (process.env.TASK189_HOST_SENTINEL !== undefined));
console.log("PROVIDER_KEY_PRESENT=" + (process.env.EDITOR_CODEMODE_OPENSANDBOX_API_KEY !== undefined));
console.log("PROVIDER_URL_PRESENT=" + (process.env.EDITOR_CODEMODE_OPENSANDBOX_URL !== undefined));
console.log("CWD=" + process.cwd());
writeFileSync("marker.txt", "confined\n");
console.log("WROTE_MARKER");
"#,
    );

    let run = run_with_provider(
        &project,
        &program,
        &[],
        &[("TASK189_HOST_SENTINEL", "hunter2-do-not-leak-189")],
    );
    assert_eq!(run.envelope["outcome"], "completed", "{}", run.envelope);
    let tail = run.envelope["stdout_tail"].as_str().unwrap();
    assert!(tail.contains("SENTINEL_PRESENT=false"), "tail: {tail:?}");
    assert!(
        tail.contains("PROVIDER_KEY_PRESENT=false"),
        "tail: {tail:?}"
    );
    assert!(
        tail.contains("PROVIDER_URL_PRESENT=false"),
        "tail: {tail:?}"
    );
    assert!(tail.contains("WROTE_MARKER"), "tail: {tail:?}");
    // Neither the host sentinel nor the provider credential may
    // appear anywhere in the reported run.
    let envelope_text = serde_json::to_string(&run.envelope).unwrap();
    assert!(
        !envelope_text.contains("hunter2-do-not-leak-189"),
        "host secret leaked into the envelope"
    );
    assert!(
        !envelope_text.contains(&test_provider_key()),
        "provider key leaked into the envelope"
    );
    // cwd is the sandbox work dir, not any host path.
    let cwd_line = tail
        .lines()
        .find(|line| line.starts_with("CWD="))
        .expect("CWD line printed");
    assert_eq!(&cwd_line["CWD=".len()..], "/work");
    assert_sandbox_deleted(&run.envelope);
}

#[test]
#[ignore = "requires local OpenSandbox server (docs/code-mode-opensandbox.md)"]
fn egress_denied_inside_sandbox() {
    let tmp = TempDir::new("egress");
    let project = tmp.path().join("project");
    // Defensive probe with synthetic targets only: resolution of
    // example.com must fail under the deny-all egress policy
    // (probed on this machine: curl exit 6, DNS blocked). No
    // external service is contacted beyond the attempt itself.
    let program = write_program(
        tmp.path(),
        "egress.js",
        r#"
try {
  const res = await fetch("https://example.com/", {
    signal: AbortSignal.timeout(4000),
  });
  console.log("EGRESS_ALLOWED status=" + res.status);
} catch (error) {
  console.log("EGRESS_BLOCKED " + (error.cause?.code ?? error.name));
}
"#,
    );

    let run = run_with_provider(&project, &program, &["--timeout-ms", "20000"], &[]);
    assert_eq!(run.envelope["outcome"], "completed", "{}", run.envelope);
    let tail = run.envelope["stdout_tail"].as_str().unwrap();
    assert!(
        tail.contains("EGRESS_BLOCKED"),
        "egress attempt was not blocked: {tail:?}"
    );
    assert!(!tail.contains("EGRESS_ALLOWED"), "tail: {tail:?}");
    assert_sandbox_deleted(&run.envelope);
}

#[test]
#[ignore = "requires local OpenSandbox server (docs/code-mode-opensandbox.md)"]
fn sandbox_resource_limits_enforced() {
    let tmp = TempDir::new("limits");
    let project = tmp.path().join("project");
    // Defaults from the binary: cpu 500m, memory 512Mi. Read the
    // cgroup v2 files the Docker runtime wrote for this sandbox;
    // that is the kernel-enforced value, not a self-report.
    let program = write_program(
        tmp.path(),
        "limits.js",
        r#"
import { readFileSync } from "node:fs";
const read = (p) => { try { return readFileSync(p, "utf8").trim(); } catch { return "ABSENT"; } };
console.log("MEM_MAX=" + read("/sys/fs/cgroup/memory.max"));
console.log("CPU_MAX=" + read("/sys/fs/cgroup/cpu.max"));
"#,
    );

    let run = run_with_provider(&project, &program, &[], &[]);
    assert_eq!(run.envelope["outcome"], "completed", "{}", run.envelope);
    assert_eq!(run.envelope["limits"]["sandbox_memory"], "512Mi");
    assert_eq!(run.envelope["limits"]["sandbox_cpu"], "500m");
    let tail = run.envelope["stdout_tail"].as_str().unwrap();
    // 512Mi = 536870912 bytes, kernel-enforced in memory.max.
    assert!(
        tail.contains("MEM_MAX=536870912"),
        "memory limit not kernel-enforced at 512Mi: {tail:?}"
    );
    // 500m of cpu.max with the default 100ms period: quota 50000.
    assert!(
        tail.contains("CPU_MAX=50000 100000"),
        "cpu limit not kernel-enforced at 500m: {tail:?}"
    );
    assert_sandbox_deleted(&run.envelope);
}

#[test]
#[ignore = "requires local OpenSandbox server (docs/code-mode-opensandbox.md)"]
fn timeout_kills_looping_program_in_sandbox() {
    let tmp = TempDir::new("timeout");
    let project = tmp.path().join("project");
    let program = write_program(
        tmp.path(),
        "loop.js",
        r#"
import { writeSync } from "node:fs";
// Synchronous write: the tight loop below would never flush an
// async-buffered console.log before the budget interrupt lands.
writeSync(1, "LOOP_STARTED\n");
while (true) {}
"#,
    );

    let run = run_with_provider(&project, &program, &["--timeout-ms", "1500"], &[]);
    assert_eq!(run.envelope["outcome"], "timeout", "{}", run.envelope);
    assert_eq!(run.exit_code, 5);
    let duration_ms = run.envelope["duration_ms"].as_u64().unwrap();
    assert!(
        (1400..8000).contains(&duration_ms),
        "duration {duration_ms}ms should hug the 1500ms budget (sandbox setup counts in)"
    );
    let tail = run.envelope["stdout_tail"].as_str().unwrap();
    assert!(tail.contains("LOOP_STARTED"), "tail: {tail:?}");
    // Cancellation evidence: the sandbox (and with it the looping
    // process) is gone from the control plane.
    assert_sandbox_deleted(&run.envelope);
}

#[test]
#[ignore = "requires local OpenSandbox server (docs/code-mode-opensandbox.md)"]
fn output_limit_cuts_abusive_program() {
    let tmp = TempDir::new("output");
    let project = tmp.path().join("project");
    let program = write_program(
        tmp.path(),
        "loud.js",
        r#"
import { writeSync } from "node:fs";
const chunk = "x".repeat(8192);
for (let i = 0; i < 200; i++) writeSync(1, chunk);
"#,
    );

    let run = run_with_provider(
        &project,
        &program,
        &["--max-output-bytes", "4096", "--timeout-ms", "20000"],
        &[],
    );
    assert_eq!(run.envelope["outcome"], "output_limit", "{}", run.envelope);
    assert_eq!(run.exit_code, 6);
    assert!(
        run.envelope["stdout_bytes"].as_u64().unwrap() > 4096,
        "cap must have been passed before the cut: {}",
        run.envelope
    );
    assert_eq!(run.envelope["stdout_truncated"], true);
    assert!(
        run.wall < Duration::from_secs(15),
        "output cut took too long: {:?}",
        run.wall
    );
    assert_sandbox_deleted(&run.envelope);
}

#[test]
#[ignore = "requires local OpenSandbox server (docs/code-mode-opensandbox.md)"]
fn call_limit_cuts_program() {
    let tmp = TempDir::new("calllimit");
    let project = tmp.path().join("project");
    let program = write_program(
        tmp.path(),
        "chatty.js",
        r#"
for (;;) {
  try {
    await mcp.discover({ api: "editor-mcp", limit: 1 });
  } catch {
    // Keep asking: the host budget cut, not the program, ends this.
  }
}
"#,
    );

    let run = run_with_provider(
        &project,
        &program,
        &["--max-calls", "5", "--timeout-ms", "20000"],
        &[],
    );
    assert_eq!(run.envelope["outcome"], "call_limit", "{}", run.envelope);
    assert_eq!(run.exit_code, 7);
    assert_eq!(run.envelope["mcp_calls"], 5, "budget forwards exactly 5");
    assert_eq!(run.envelope["denied_calls"], 0);
    assert_sandbox_deleted(&run.envelope);
}

/// TASK-195: the IDENTICAL compiled TS SDK program
/// (`frontend/src/sdk/mcp-codemode-roundtrip.ts`) that runs
/// outside via the direct MCP transport also runs inside
/// OpenSandbox via `--bundle-dir`, producing the same store
/// result (scene + logic graph; the service-generated logic
/// `asset_id` is the only run-varying field, pre-existing).
/// Requires the compiled bundle (runbook in
/// docs/code-mode-opensandbox.md, TASK-195 section):
///   TASK195_SDK_BUNDLE_DIR=<tsc output dir> \
///     cargo test -p editor-application --test code_mode -- --ignored
#[test]
#[ignore = "requires local OpenSandbox server + TASK195_SDK_BUNDLE_DIR (docs/code-mode-opensandbox.md)"]
fn sdk_bundle_program_runs_inside_sandbox() {
    let bundle_dir = PathBuf::from(std::env::var("TASK195_SDK_BUNDLE_DIR").expect(
        "TASK195_SDK_BUNDLE_DIR must point at the compiled TS SDK \
             (see docs/code-mode-opensandbox.md TASK-195 section)",
    ));
    let program = bundle_dir.join("mcp-codemode-roundtrip.js");
    assert!(
        program.exists(),
        "compiled program at {}",
        program.display()
    );
    let bundle_arg = bundle_dir.to_string_lossy().into_owned();

    let tmp = TempDir::new("sdkbundle");
    let project = tmp.path().join("project");
    // TASK-305: the roundtrip program writes scenes/logic; the
    // trusted harness opts into external-write tools explicitly.
    let run = run_with_provider(
        &project,
        &program,
        &[
            "--bundle-dir",
            &bundle_arg,
            "--timeout-ms",
            "60000",
            "--allow-external-write",
        ],
        &[],
    );
    assert_eq!(run.exit_code, 0, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "completed");
    assert_eq!(
        run.envelope["mcp_calls"], 12,
        "identical program, identical calls"
    );
    let stdout_tail = run.envelope["stdout_tail"].as_str().unwrap_or_default();
    assert!(
        stdout_tail.contains("MCP CODEMODE ROUNDTRIP PASS"),
        "program must complete its assertions: {stdout_tail}"
    );
    assert!(
        stdout_tail.contains("mode=sandbox-bridge"),
        "program must report its bridge mode: {stdout_tail}"
    );

    // Same store result as the outside direct-MCP run.
    let scene: Value = serde_json::from_slice(
        &std::fs::read(project.join("scenes/main.scene.json")).expect("scene in store"),
    )
    .unwrap();
    assert_eq!(scene["entities"][0]["name"], "Hero");
    assert_eq!(
        scene["entities"][0]["components"][0]["values"]["translation"]["x"],
        json!(42)
    );
    let logic: Value = serde_json::from_slice(
        &std::fs::read(project.join("logic_graphs/logic/jump.logic.json"))
            .expect("logic graph in store"),
    )
    .unwrap();
    let node_ids: Vec<&str> = logic["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["node_id"].as_str().unwrap())
        .collect();
    assert_eq!(node_ids, vec!["key", "impulse"]);
    assert_eq!(logic["edges"][0]["to_port"], "activate");
    assert_sandbox_deleted(&run.envelope);
}

/// TASK-330: the legacy `--opensandbox-api-key` flag was
/// removed — the binary fails immediately, pointing at the
/// `EDITOR_CODEMODE_OPENSANDBOX_API_KEY` environment variable,
/// and never echoes the flag value back.
#[test]
fn legacy_opensandbox_api_key_flag_fails_pointing_at_env() {
    let out = Command::new(code_mode_binary())
        .arg("--project-dir")
        .arg("/tmp")
        .arg("--program")
        .arg("/tmp/program.js")
        .arg("--opensandbox-api-key=probe-secret-do-not-echo")
        .env_remove("EDITOR_CODEMODE_OPENSANDBOX_API_KEY")
        .output()
        .expect("run editor-code-mode with the legacy flag");
    assert!(
        !out.status.success(),
        "legacy flag must fail: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("EDITOR_CODEMODE_OPENSANDBOX_API_KEY"),
        "failure must point at the env var: {stderr}"
    );
    assert!(
        !stderr.contains("probe-secret-do-not-echo"),
        "flag value must never be echoed: {stderr}"
    );
    assert!(
        out.stdout.is_empty(),
        "no envelope on the legacy-flag path: {}",
        String::from_utf8_lossy(&out.stdout)
    );
}

/// TASK-588 game compose fixture (plan+build+export+verify).
fn fixture_game_program() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/code_mode_game_compose.js")
}

/// Buildable project fixture for the game compose program
/// (sleep-script template inside the project, TASK-587 pattern).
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

/// TASK-588 AC#2: one authorized Code Mode execution inside
/// OpenSandbox composes plan+build+export+verify via MCP tools.
/// The program runs in the sandbox; build artifacts stay on the
/// host side of the bridge (only references cross). Without the
/// per-verb allowlist entries the same program is denied at the
/// bridge and builds nothing.
#[test]
#[ignore = "requires local OpenSandbox server (docs/code-mode-opensandbox.md)"]
fn game_compose_plan_build_verify_inside_sandbox() {
    let tmp = TempDir::new("game-compose");
    let root = tmp.path().join("a");
    let project = write_game_project(&root, "Compose Game");
    let program = fixture_game_program();

    // Unauthorized composition: plan is allowed, build is not.
    let denied = run_with_provider(
        &project,
        &program,
        &["--allow-tool", "game.plan"],
        &[],
    );
    assert_eq!(denied.envelope["outcome"], "program_error", "{}", denied.envelope);
    assert!(
        denied.envelope["denied_calls"].as_u64().unwrap_or(0) >= 1,
        "bridge must deny game.build: {}",
        denied.envelope
    );
    assert!(
        !root.join("game-build").exists(),
        "denied composition must build nothing"
    );
    assert_sandbox_deleted(&denied.envelope);

    // Authorized composition: separate per-verb permissions.
    let run = run_with_provider(
        &project,
        &program,
        &[
            "--allow-tool", "game.plan",
            "--allow-tool", "game.build",
            "--allow-tool", "game.export",
            "--allow-tool", "game.verify",
        ],
        &[],
    );
    assert_eq!(run.envelope["outcome"], "completed", "{}", run.envelope);
    assert_eq!(run.envelope["ok"], true);
    assert_eq!(run.envelope["mcp_calls"], 4, "{}", run.envelope);
    assert_eq!(run.envelope["denied_calls"], 0);
    let tools_used: Vec<&str> = run.envelope["tools_used"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap())
        .collect();
    for expected in ["game.plan", "game.build", "game.export", "game.verify"] {
        assert!(tools_used.contains(&expected), "tools_used {tools_used:?}");
    }
    let tail = run.envelope["stdout_tail"].as_str().unwrap();
    assert!(tail.contains("GAME_COMPOSED build_id="), "marker missing: {tail:?}");
    let build_id = tail
        .split("build_id=")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .to_string();
    assert_eq!(build_id.len(), 64, "build_id is a sha256 reference: {build_id}");
    // No binary/template bytes cross into the program context:
    // the summary line carries references only.
    assert!(
        !tail.contains("exec sleep") && !tail.contains("play-window fake"),
        "template bytes leaked into stdout: {tail:?}"
    );
    assert!(
        run.envelope["stdout_bytes"].as_u64().unwrap() < 4096,
        "bounded summary only: {}",
        run.envelope
    );

    // Host-side receipt comparison: the direct typed core verifies
    // the produced tar under the same build_id the sandboxed
    // program reported.
    let tar = root.join("game.tar.gz");
    assert!(tar.is_file(), "export landed beside the project");
    let result = editor_application::doctor::game_build_cli::execute(vec![
        "verify".into(),
        "--tar".into(),
        tar.display().to_string(),
    ]);
    assert_eq!(result.exit_code, 0, "{}", result.stderr);
    let report: Value = serde_json::from_str(result.stdout.trim()).unwrap();
    assert_eq!(report["identity"]["build_id"], build_id);

    eprintln!(
        "MEASURE game-compose calls={} denied={} payload_bytes={} duration_ms={} wall_ms={}",
        run.envelope["mcp_calls"],
        run.envelope["denied_calls"],
        run.envelope["payload_bytes"],
        run.envelope["duration_ms"],
        run.wall.as_millis()
    );
    assert_sandbox_deleted(&run.envelope);
}
