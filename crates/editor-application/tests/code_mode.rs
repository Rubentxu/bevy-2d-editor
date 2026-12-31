//! TASK-177 integration tests against the real
//! `editor-code-mode` binary, reworked for TASK-189: the agent
//! program now runs INSIDE an OpenSandbox sandbox (Docker
//! runtime + execd) — never on the host — and reaches the MCP
//! tools only through the host-enforced file bridge.
//!
//! Three groups:
//! - Always-run (no provider needed): the fail-closed gate.
//!   Without a configured provider, or with an unreachable one,
//!   the binary must reject with `provider_unavailable` and
//!   execute nothing anywhere.
//! - Always-run (TASK-625): the Rust data-plan lane (`--plan`).
//!   Data-only step batches run in the host binary against the
//!   trusted MCP server with bridge-equivalent permissions and
//!   NO provider/sandbox/Node/npm involvement; these tests scrub
//!   (or bogus-set) the provider env to prove independence.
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

/// TASK-625 (RS-04/R22): the former TASK-195 TS-SDK bundle recorrido
/// (`sdk_bundle_program_runs_inside_sandbox`, 12 calls through
/// `--bundle-dir`) is REMOVED: no compiled npm bundle is built,
/// staged or required by this lane anymore. Its replacement is
/// the Rust data-plan lane at the end of this file (`--plan`:
/// no provider, no sandbox, no Node), which proves the same
/// observable store result with data-only steps. Generic
/// `--bundle-dir` staging remains for the generator sandbox
/// harness (TASK-239, `generators` suite), not for any SDK.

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
    let denied = run_with_provider(&project, &program, &["--allow-tool", "game.plan"], &[]);
    assert_eq!(
        denied.envelope["outcome"], "program_error",
        "{}",
        denied.envelope
    );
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
            "--allow-tool",
            "game.plan",
            "--allow-tool",
            "game.build",
            "--allow-tool",
            "game.export",
            "--allow-tool",
            "game.verify",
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
    assert!(
        tail.contains("GAME_COMPOSED build_id="),
        "marker missing: {tail:?}"
    );
    let build_id = tail
        .split("build_id=")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .to_string();
    assert_eq!(
        build_id.len(),
        64,
        "build_id is a sha256 reference: {build_id}"
    );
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

// ---------------------------------------------------------------------------
// TASK-625 (RS-04/R22): Rust data-plan lane (`--plan`). These are
// ALWAYS-RUN tests: no OpenSandbox provider, no sandbox, no Node
// and no npm/SDK bundle participates. The provider env is scrubbed
// (or pointed at a closed loopback port) to prove the plan path
// never consults it. NOT_RUN for the isolated-program lane stays
// exactly as before: without a provider, `--program` rejects
// fail-closed (see `fail_closed_*` above) and never runs on host.
// ---------------------------------------------------------------------------

/// Run `editor-code-mode --plan` with the provider env scrubbed
/// first; `provider` only ever sets a BOGUS endpoint to prove the
/// plan path ignores it.
fn run_data_plan(
    project: &Path,
    plan: &Path,
    extra_args: &[&str],
    provider: Option<&str>,
) -> CodeModeRun {
    let mut cmd = Command::new(code_mode_binary());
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
    if let Some(url) = provider {
        cmd.env("EDITOR_CODEMODE_OPENSANDBOX_URL", url)
            .env("EDITOR_CODEMODE_OPENSANDBOX_API_KEY", "bogus-plan-key");
    }
    let started = Instant::now();
    let mut child = ChildGuard(cmd.spawn().expect("spawn editor-code-mode --plan"));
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
            "editor-code-mode --plan did not finish within 60s"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn write_plan(dir: &Path, name: &str, value: &Value) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, serde_json::to_string_pretty(value).unwrap()).unwrap();
    path
}

/// The scene round-trip as data: create -> save under the create
/// revision (`$create.revision`) -> get. Same document as the
/// TASK-177 composed JS fixture, performed without any program.
fn scene_plan_value() -> Value {
    json!({
        "version": 1,
        "steps": [
            { "id": "create", "tool": "scene.create", "args": {
                "path": "scenes/plan.scene.json",
                "scene_id": "scene-composed", "name": "Composed" } },
            { "id": "save", "tool": "scene.save", "args": {
                "path": "scenes/plan.scene.json",
                "document": composed_document(),
                "expected_revision": "$create.revision" } },
            { "id": "get", "tool": "scene.get", "args": {
                "path": "scenes/plan.scene.json" } },
        ]
    })
}

fn fixture_game_plan() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/code_mode_game_plan.json")
}

/// TASK-625 AC#2 (allowed operation): a data plan composes
/// create/save/get with `$ref` chaining and NO provider — here
/// the provider env even points at a closed loopback port and
/// the plan still completes, because no code runs anywhere.
#[test]
fn data_plan_composes_scene_without_provider() {
    let tmp = TempDir::new("plan-scene");
    let project = tmp.path().join("project");
    let plan = write_plan(tmp.path(), "scene-plan.json", &scene_plan_value());
    let bogus = format!("http://127.0.0.1:{}", closed_loopback_port());

    let run = run_data_plan(
        &project,
        &plan,
        &[
            "--allow-tool",
            "scene.create",
            "--allow-tool",
            "scene.save",
            "--allow-tool",
            "scene.get",
        ],
        Some(&bogus),
    );
    assert_eq!(run.exit_code, 0, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "completed");
    assert_eq!(run.envelope["ok"], true);
    assert_eq!(run.envelope["mode"], "data-plan");
    assert_eq!(run.envelope["provider_url"], Value::Null);
    assert_eq!(run.envelope["sandbox_id"], Value::Null);
    assert_eq!(run.envelope["mcp_calls"], 3);
    assert_eq!(run.envelope["denied_calls"], 0);
    let steps = run.envelope["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 3);
    assert!(steps.iter().all(|s| s["ok"] == json!(true)), "{steps:?}");
    assert_eq!(
        steps[1]["result"]["revision"], steps[2]["result"]["revision"],
        "save landed under the create revision and get re-reads it"
    );
    assert_eq!(steps[2]["result"]["entity_count"], json!(2));

    let stored: Value = serde_json::from_slice(
        &std::fs::read(project.join("scenes/plan.scene.json")).expect("scene in store"),
    )
    .unwrap();
    let mut names: Vec<&str> = stored["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, vec!["Coin", "Player"]);
}

/// TASK-625 headline: the TASK-588 plan->build->export->verify
/// recorrido (formerly the JS fixture inside OpenSandbox) as a
/// pure Rust data plan — same build_id binding, no provider.
#[test]
fn data_plan_game_compose_without_provider() {
    let tmp = TempDir::new("plan-game");
    let root = tmp.path().join("a");
    let project = write_game_project(&root, "Plan Game");

    let run = run_data_plan(
        &project,
        &fixture_game_plan(),
        &[
            "--allow-tool",
            "game.plan",
            "--allow-tool",
            "game.build",
            "--allow-tool",
            "game.export",
            "--allow-tool",
            "game.verify",
        ],
        None,
    );
    assert_eq!(run.exit_code, 0, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "completed");
    assert_eq!(run.envelope["mcp_calls"], 4);
    assert_eq!(run.envelope["denied_calls"], 0);
    let steps = run.envelope["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 4);
    assert!(steps.iter().all(|s| s["ok"] == json!(true)), "{steps:?}");
    let fingerprint = steps[0]["result"]["identity"]["revision"].as_str().unwrap();
    assert_eq!(steps[1]["result"]["identity"]["revision"], fingerprint);
    let build_id = steps[1]["result"]["identity"]["build_id"].as_str().unwrap();
    assert_eq!(build_id.len(), 64, "build_id is a sha256 reference");
    assert_eq!(steps[2]["result"]["identity"]["build_id"], build_id);
    assert_eq!(steps[3]["result"]["identity"]["build_id"], build_id);
    assert_eq!(steps[3]["result"]["status"], "verified_on_this_host");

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
}

/// TASK-605 AC#1+#2 (data-plan lane): composing plan+build over
/// a blocked project records both calls and their results with
/// the diagnosis intact — the plan step is a successful
/// `phase: "blocked"` result whose causes/identity equal the
/// CLI core receipt, and the build step fails with the whole
/// structured `blocked_plan` envelope (no flattening, no build
/// output). No provider participates in this lane.
#[test]
fn data_plan_blocked_game_plan_preserves_diagnosis() {
    let tmp = TempDir::new("plan-blocked605");
    let root = tmp.path().join("a");
    let project = write_game_project(&root, "Blocked Game");
    std::fs::write(
        project.join("project.json"),
        "{\"version\":\"0.1\",\"name\":\"Blocked Game\",\"scenes\":[\"main\"],\"active_scene\":\"ghost\"}",
    )
    .unwrap();

    // CLI core receipt for the same project/template.
    let cli_raw = editor_application::doctor::game_build_cli::execute(vec![
        "plan".into(),
        "--project-dir".into(),
        project.display().to_string(),
        "--template".into(),
        project.join("tpl/player").display().to_string(),
    ]);
    assert_eq!(cli_raw.exit_code, 1, "{}", cli_raw.stderr);
    let cli_plan: Value = serde_json::from_str(cli_raw.stdout.trim()).unwrap();
    let cli_revision = cli_plan["identity"]["revision"].as_str().unwrap();
    let cli_codes: Vec<String> = cli_plan["plan"]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap().to_string())
        .collect();
    assert!(cli_codes.iter().any(|c| c == "invalid_start_scene"));

    let plan = write_plan(
        tmp.path(),
        "blocked-game-plan.json",
        &json!({
            "version": 1,
            "steps": [
                { "id": "plan", "tool": "game.plan", "args": { "template": "tpl/player" } },
                { "id": "build", "tool": "game.build", "args": {
                    "out_dir": "game-build",
                    "template": "tpl/player",
                    "expected_revision": "$plan.identity.revision",
                    "ops_dir": "ops" } },
            ]
        }),
    );
    let run = run_data_plan(
        &project,
        &plan,
        &["--allow-tool", "game.plan", "--allow-tool", "game.build"],
        None,
    );
    assert_eq!(run.exit_code, 4, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "program_error");
    assert_eq!(run.envelope["mcp_calls"], 2, "{}", run.envelope);
    assert_eq!(run.envelope["denied_calls"], 0);
    let steps = run.envelope["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 2, "{steps:?}");

    // Plan step: successful blocked outcome, CLI-identical.
    assert_eq!(steps[0]["ok"], true, "{steps:?}");
    assert_eq!(steps[0]["result"]["phase"], "blocked", "{steps:?}");
    assert_eq!(steps[0]["result"]["blocked"], true, "{steps:?}");
    assert_eq!(
        steps[0]["result"]["identity"]["revision"], cli_revision,
        "{steps:?}"
    );
    let step_codes: Vec<String> = steps[0]["result"]["plan"]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(step_codes, cli_codes, "Code Mode causes must equal CLI");

    // Build step: structured blocked_plan failure, unflattened.
    assert_eq!(steps[1]["ok"], false, "{steps:?}");
    assert_eq!(steps[1]["error"]["phase"], "blocked", "{steps:?}");
    assert_eq!(
        steps[1]["error"]["error"]["code"], "blocked_plan",
        "{steps:?}"
    );
    let lines = steps[1]["error"]["error"]["diagnostics"]
        .as_array()
        .expect("blocked_plan diagnostics recorded");
    assert!(!lines.is_empty(), "{steps:?}");
    assert!(
        lines
            .iter()
            .any(|l| l.as_str().is_some_and(|s| s.contains("ghost"))),
        "build refusal must name the blocking cause: {steps:?}"
    );
    assert!(
        !root.join("game-build").exists(),
        "blocked composition must build nothing"
    );
}

/// TASK-625 AC#2 (rejection): a non-allowlisted tool and a
/// path-escaping argument are both denied at the same bridge
/// enforcement the sandbox uses; the plan stops at the denied
/// step (later steps never execute) and writes nothing.
#[test]
fn data_plan_rejects_denied_tool_and_path_escape() {
    let tmp = TempDir::new("plan-deny");
    let project = tmp.path().join("project");

    // Denied tool: only scene.get is allowed; create is refused
    // and the following get step must not run.
    let denied_plan = write_plan(
        tmp.path(),
        "denied.json",
        &json!({ "version": 1, "steps": [
            { "id": "create", "tool": "scene.create", "args": {
                "path": "scenes/nope.scene.json", "scene_id": "x", "name": "X" } },
            { "id": "get", "tool": "scene.get", "args": {
                "path": "scenes/nope.scene.json" } },
        ]}),
    );
    let run = run_data_plan(&project, &denied_plan, &["--allow-tool", "scene.get"], None);
    assert_eq!(run.exit_code, 4, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "program_error");
    assert_eq!(run.envelope["denied_calls"], 1);
    assert_eq!(run.envelope["mcp_calls"], 0);
    let steps = run.envelope["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 1, "plan must stop at the denied step");
    assert_eq!(steps[0]["error"]["code"], "denied");
    assert!(
        !project.join("scenes/nope.scene.json").exists(),
        "denied plan must write nothing"
    );

    // Path escape: allowed tool, escaping argument.
    let escape_plan = write_plan(
        tmp.path(),
        "escape.json",
        &json!({ "version": 1, "steps": [
            { "id": "create", "tool": "scene.create", "args": {
                "path": "../evil.scene.json", "scene_id": "x", "name": "X" } },
        ]}),
    );
    let run = run_data_plan(
        &project,
        &escape_plan,
        &["--allow-tool", "scene.create"],
        None,
    );
    assert_eq!(run.exit_code, 4, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["denied_calls"], 1);
    assert_eq!(run.envelope["mcp_calls"], 0);
    let steps = run.envelope["steps"].as_array().unwrap();
    assert_eq!(steps[0]["error"]["code"], "denied_path");
    assert!(
        !tmp.path().join("evil.scene.json").exists(),
        "escaping path must never land outside the project"
    );
}

/// TASK-625 AC#2 (limits + cancellation): the call budget stops
/// the plan after exactly the budgeted forwards, and an already
/// expired deadline cancels before the first step — in both
/// cases later steps are never executed.
#[test]
fn data_plan_limits_call_budget_and_cancels_on_timeout() {
    let tmp = TempDir::new("plan-limits");
    let project = tmp.path().join("project");
    let chatty = write_plan(
        tmp.path(),
        "chatty.json",
        &json!({ "version": 1, "steps": [
            { "id": "s1", "tool": "discover", "args": { "api": "editor-mcp", "limit": 1 } },
            { "id": "s2", "tool": "discover", "args": { "api": "editor-mcp", "limit": 1 } },
            { "id": "s3", "tool": "discover", "args": { "api": "editor-mcp", "limit": 1 } },
            { "id": "s4", "tool": "discover", "args": { "api": "editor-mcp", "limit": 1 } },
        ]}),
    );

    let run = run_data_plan(&project, &chatty, &["--max-calls", "2"], None);
    assert_eq!(run.exit_code, 7, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "call_limit");
    assert_eq!(run.envelope["mcp_calls"], 2, "budget forwards exactly 2");
    assert_eq!(run.envelope["steps"].as_array().unwrap().len(), 2);

    // Zero timeout: the deadline is already expired when the
    // step loop starts, so cancellation is deterministic.
    let run = run_data_plan(&project, &chatty, &["--timeout-ms", "0"], None);
    assert_eq!(run.exit_code, 5, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "timeout");
    assert_eq!(run.envelope["mcp_calls"], 0);
    assert_eq!(run.envelope["steps"].as_array().unwrap().len(), 0);
}

/// TASK-625 AC#3: repeating a write plan does not duplicate —
/// the replayed `scene.create` is rejected (`already_exists`
/// underneath), the plan stops before `save`, and the stored
/// scene stays byte-for-byte identical with its 2 entities.
#[test]
fn data_plan_repeated_write_does_not_duplicate() {
    let tmp = TempDir::new("plan-repeat");
    let project = tmp.path().join("project");
    let plan = write_plan(tmp.path(), "scene-plan.json", &scene_plan_value());
    let args = [
        "--allow-tool",
        "scene.create",
        "--allow-tool",
        "scene.save",
        "--allow-tool",
        "scene.get",
    ];

    let first = run_data_plan(&project, &plan, &args, None);
    assert_eq!(first.exit_code, 0, "first run: {}", first.envelope);
    let scene_path = project.join("scenes/plan.scene.json");
    let bytes_after_first = std::fs::read(&scene_path).unwrap();

    let second = run_data_plan(&project, &plan, &args, None);
    assert_eq!(
        second.exit_code, 4,
        "replay must be rejected: {}",
        second.envelope
    );
    assert_eq!(second.envelope["outcome"], "program_error");
    let steps = second.envelope["steps"].as_array().unwrap();
    assert_eq!(
        steps.len(),
        1,
        "replay stops at the create step; save never re-runs"
    );
    assert_eq!(steps[0]["ok"], json!(false));

    let bytes_after_second = std::fs::read(&scene_path).unwrap();
    assert_eq!(
        bytes_after_second, bytes_after_first,
        "repeated write execution must not duplicate or overwrite state"
    );
    let stored: Value = serde_json::from_slice(&bytes_after_second).unwrap();
    assert_eq!(stored["entities"].as_array().unwrap().len(), 2);
}

/// TASK-625 validation: a forward `$ref` and a duplicate step id
/// are `setup_error`s decided before anything executes (zero
/// forwarded calls, zero files) — malformed plans never run.
#[test]
fn data_plan_validation_rejects_bad_plans_without_executing() {
    let tmp = TempDir::new("plan-invalid");
    let project = tmp.path().join("project");
    let args = ["--allow-tool", "scene.create", "--allow-tool", "scene.save"];

    let forward = write_plan(
        tmp.path(),
        "forward.json",
        &json!({ "version": 1, "steps": [
            { "id": "save", "tool": "scene.save", "args": {
                "path": "scenes/x.scene.json", "document": composed_document(),
                "expected_revision": "$create.revision" } },
            { "id": "create", "tool": "scene.create", "args": {
                "path": "scenes/x.scene.json", "scene_id": "x", "name": "X" } },
        ]}),
    );
    let run = run_data_plan(&project, &forward, &args, None);
    assert_eq!(run.exit_code, 8, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "setup_error");
    assert_eq!(run.envelope["mcp_calls"], 0);
    assert!(
        run.envelope["error"]
            .as_str()
            .unwrap_or_default()
            .contains("not an earlier step"),
        "error: {}",
        run.envelope["error"]
    );

    let duplicate = write_plan(
        tmp.path(),
        "duplicate.json",
        &json!({ "version": 1, "steps": [
            { "id": "a", "tool": "scene.create", "args": {
                "path": "scenes/x.scene.json", "scene_id": "x", "name": "X" } },
            { "id": "a", "tool": "scene.create", "args": {
                "path": "scenes/y.scene.json", "scene_id": "y", "name": "Y" } },
        ]}),
    );
    let run = run_data_plan(&project, &duplicate, &args, None);
    assert_eq!(run.exit_code, 8, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "setup_error");
    assert_eq!(run.envelope["mcp_calls"], 0);
    assert!(
        run.envelope["error"]
            .as_str()
            .unwrap_or_default()
            .contains("duplicate"),
        "error: {}",
        run.envelope["error"]
    );
    assert!(
        !project.join("scenes/x.scene.json").exists(),
        "invalid plans must execute nothing"
    );
}

/// TASK-628 (AF-03): the runtime-session recorrido as a Rust
/// data plan — lectura (inspect) → acción (step) → espera
/// (tape with wait) → lote (batch) → cancelación, against the
/// trusted MCP server with the DEFAULT derived allowlist and NO
/// provider/sandbox/Node (bogus provider env proves the plan
/// path never consults it; isolated code stays the `--program`
/// lane). Final receipt equivalence with the MCP surface is
/// asserted on revision/tick/focus/call_cost.
#[test]
fn data_plan_runtime_session_recorrido_without_provider() {
    let tmp = TempDir::new("plan-runtime628");
    let project = tmp.path().join("project");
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

    let plan = write_plan(
        tmp.path(),
        "runtime-plan.json",
        &json!({
            "version": 1,
            "steps": [
                { "id": "launch", "tool": "runtime.launch", "args": {
                    "path": "scenes/a.scene.json" } },
                { "id": "inspect0", "tool": "runtime.inspect", "args": {
                    "session_id": "$launch.session_id" } },
                { "id": "step", "tool": "runtime.step", "args": {
                    "session_id": "$launch.session_id", "ticks": 2,
                    "input": { "right": true },
                    "expected_revision": "$inspect0.revision" } },
                { "id": "wait", "tool": "runtime.tape", "args": {
                    "session_id": "$launch.session_id",
                    "tape": [{ "right": true }, { "right": true }],
                    "wait_for_kind": "input_applied" } },
                { "id": "batch", "tool": "runtime.batch", "args": {
                    "session_id": "$launch.session_id",
                    "ops": [
                        { "method": "runtime.inspect" },
                        { "method": "runtime.step", "params": { "ticks": 1 } }
                    ] } },
                { "id": "cancel", "tool": "runtime.cancel", "args": {
                    "session_id": "$launch.session_id" } },
                { "id": "inspect1", "tool": "runtime.inspect", "args": {
                    "session_id": "$launch.session_id" } }
            ]
        }),
    );
    let bogus = format!("http://127.0.0.1:{}", closed_loopback_port());
    let run = run_data_plan(&project, &plan, &[], Some(&bogus));

    assert_eq!(run.exit_code, 0, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "completed", "{:?}", run.envelope);
    assert_eq!(run.envelope["mode"], "data-plan");
    assert_eq!(run.envelope["provider_url"], Value::Null);
    assert_eq!(run.envelope["sandbox_id"], Value::Null);
    // 7 steps, 7 forwarded MCP calls (the batch is ONE call).
    assert_eq!(run.envelope["mcp_calls"], 7, "{:?}", run.envelope);
    assert_eq!(run.envelope["denied_calls"], 0);
    let allowlist: Vec<&str> = run.envelope["allowlist"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(
        allowlist.contains(&"runtime.batch"),
        "derived allowlist carries runtime.batch: {allowlist:?}"
    );

    let steps = run.envelope["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 7);
    assert!(steps.iter().all(|s| s["ok"] == json!(true)), "{steps:?}");
    let by_id = |id: &str| {
        steps
            .iter()
            .find(|s| s["id"] == json!(id))
            .unwrap_or_else(|| panic!("step {id} recorded"))
            .clone()
    };
    assert_eq!(by_id("inspect0")["result"]["focus_entity"], json!("Player"));
    assert_eq!(by_id("step")["result"]["receipt"]["revision"], json!(1));
    assert_eq!(by_id("wait")["result"]["event_found"], json!(true));
    assert_eq!(by_id("batch")["result"]["ops_executed"], json!(2));
    assert_eq!(by_id("batch")["result"]["cost"]["calls"], json!(2));
    assert_eq!(
        by_id("batch")["result"]["receipt"]["action"],
        json!("runtime.batch")
    );
    assert_eq!(by_id("cancel")["result"]["cancel_requested"], json!(true));
    // Final receipt equivalence with MCP: after cancel the
    // session is inspectable, revision 3 (step+tape+batch-step),
    // focus intact, call cost saved.
    let fin = by_id("inspect1");
    assert_eq!(fin["result"]["focus_entity"], json!("Player"), "{fin}");
    assert_eq!(fin["result"]["revision"], json!(3), "{fin}");
    assert_eq!(fin["result"]["tick_count"], json!(4), "{fin}");
}

/// TASK-798 (Code Mode channel): the composed sprite case as a
/// Rust data-plan step — allowed through the catalog-derived
/// `--allow-external-write` surface with the same pixels hash and
/// durations as the service oracle, and denied with zero writes
/// when the tool is not in the allowlist (insufficient permission
/// on this channel).
#[test]
fn data_plan_sprite_compose_export_and_allowlist_denial() {
    use editor_application::sprite_cli::{
        apply_batch_op, load_sprite_sidecar, save_sprite_sidecar,
    };
    use editor_model::sprite::{
        BatchTransform, SpriteDocument, SpriteFrame, SpriteLayer, batch_transform_op,
        sprite_revision,
    };

    fn seed_project(root: &Path) -> (PathBuf, String) {
        let sprites = root.join("sprites");
        std::fs::create_dir_all(&sprites).unwrap();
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
        let sidecar = sprites.join("hero.sprite.json");
        save_sprite_sidecar(&doc, &sidecar).expect("seed sidecar");
        (sidecar, sprite_revision(&doc))
    }

    fn expected_hash(doc: &SpriteDocument) -> (String, SpriteDocument) {
        let mut expected = doc.clone();
        apply_batch_op(
            &mut expected,
            &batch_transform_op(&[0, 1], BatchTransform::FlipH),
        )
        .expect("oracle batch");
        let flat = expected.flatten_frame(1).unwrap();
        let mut bytes = Vec::new();
        for px in &flat {
            bytes.extend_from_slice(px);
        }
        (editor_model::revision::revision_of_bytes(&bytes), expected)
    }

    fn fixture_doc() -> SpriteDocument {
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

    fn plan_value(revision: &str) -> Value {
        json!({ "version": 1, "steps": [
            { "id": "compose", "tool": "sprite.compose_export", "args": {
                "sprite": "sprites/hero.sprite.json",
                "op": "flip-h",
                "all": true,
                "export_frame": 1,
                "expected_revision": revision,
                "png_out": "sprites/hero-frame1.png" } },
        ]})
    }

    let (expected_hash, expected_doc) = expected_hash(&fixture_doc());

    // Happy path through the derived external-write allowlist.
    let tmp = TempDir::new("plan-sprite798");
    let project = tmp.path().join("project");
    let (sidecar, revision) = seed_project(&project);
    let plan = write_plan(tmp.path(), "sprite-plan.json", &plan_value(&revision));
    let run = run_data_plan(&project, &plan, &["--allow-external-write"], None);
    assert_eq!(run.exit_code, 0, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "completed");
    assert_eq!(run.envelope["mcp_calls"], 1);
    let steps = run.envelope["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0]["ok"], json!(true), "{steps:?}");
    assert_eq!(steps[0]["result"]["pixels_hash"], expected_hash);
    assert_eq!(steps[0]["result"]["durations_ms"], json!([100, 250]));
    assert_eq!(steps[0]["result"]["frames_transformed"], 2);
    assert_eq!(load_sprite_sidecar(&sidecar).unwrap(), expected_doc);
    assert!(project.join("sprites/hero-frame1.png").is_file());

    // Insufficient permission: tool absent from the allowlist is
    // denied at the bridge and nothing is written.
    let tmp2 = TempDir::new("plan-sprite798-deny");
    let project2 = tmp2.path().join("project");
    let (sidecar2, revision2) = seed_project(&project2);
    let before = std::fs::read(&sidecar2).unwrap();
    let plan2 = write_plan(tmp2.path(), "sprite-plan.json", &plan_value(&revision2));
    let run = run_data_plan(&project2, &plan2, &["--allow-tool", "scene.get"], None);
    assert_eq!(run.exit_code, 4, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "program_error");
    assert_eq!(run.envelope["denied_calls"], 1);
    assert_eq!(run.envelope["mcp_calls"], 0);
    let steps = run.envelope["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 1, "plan must stop at the denied step");
    assert_eq!(steps[0]["error"]["code"], "denied");
    assert_eq!(std::fs::read(&sidecar2).unwrap(), before);
    assert!(
        !project2.join("sprites/hero-frame1.png").exists(),
        "denied plan must write nothing"
    );
    assert_eq!(load_sprite_sidecar(&sidecar2).unwrap(), fixture_doc());
}

/// TASK-800 (Code Mode channel): the collision-contour case as a
/// Rust data-plan step — allowed through the catalog-derived
/// `--allow-external-write` surface with the same footprint as
/// the Rust-service oracle, and denied with zero writes when the
/// tool is not in the allowlist (insufficient permission on this
/// channel).
#[test]
fn data_plan_physics_simplify_rebake_and_allowlist_denial() {
    use editor_application::scene_cli::execute;
    use editor_bevy::operation_log::ProcessorApply;
    use editor_model::geometry::{FillRule, Silhouette};
    use editor_model::ids::StableId;
    use editor_model::physics::{
        AuthoredCollider, BakeOptions, ColliderRole, ColliderSource, CollisionFilter, LAYER_PLAYER,
        PhysicsMaterial, PhysicsStudioState,
    };

    fn fixture_state() -> PhysicsStudioState {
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

    fn seed_project(root: &Path) -> (PathBuf, String) {
        let pd = root.to_str().unwrap();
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
            &serde_json::to_string(&fixture_state()).unwrap(),
        ]);
        (
            root.join("scenes/main.scene.json"),
            set["revision"].as_str().unwrap().to_string(),
        )
    }

    fn plan_value(revision: &str) -> Value {
        json!({ "version": 1, "steps": [
            { "id": "simplify", "tool": "physics.simplify_rebake", "args": {
                "path": "scenes/main.scene.json",
                "collider": "hero-collider",
                "tolerance": 0.1,
                "expected_revision": revision } },
        ]})
    }

    // Independent Rust-service oracle.
    let mut oracle_state = fixture_state();
    let oracle_fp = oracle_state
        .simplify_and_rebake(&StableId::new("hero-collider"), 0.1)
        .unwrap();

    // Happy path through the derived external-write allowlist.
    let tmp = TempDir::new("plan-physics800");
    let project = tmp.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let (scene_file, revision) = seed_project(&project);
    let plan = write_plan(tmp.path(), "physics-plan.json", &plan_value(&revision));
    let run_res = run_data_plan(&project, &plan, &["--allow-external-write"], None);
    assert_eq!(run_res.exit_code, 0, "envelope: {}", run_res.envelope);
    assert_eq!(run_res.envelope["outcome"], "completed");
    assert_eq!(run_res.envelope["mcp_calls"], 1);
    let steps = run_res.envelope["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0]["ok"], json!(true), "{steps:?}");
    assert_eq!(
        steps[0]["result"]["footprint"]["bake_hash"], oracle_fp.bake_hash,
        "Code Mode footprint == oracle: {steps:?}"
    );
    assert_eq!(
        steps[0]["result"]["footprint"]["total_area"]
            .as_f64()
            .unwrap(),
        f64::from(oracle_fp.total_area)
    );
    // Independent read-back: stored state equals the oracle state.
    let stored_doc = std::fs::read_to_string(&scene_file).unwrap();
    let stored_json: Value = serde_json::from_str(&stored_doc).unwrap();
    let stored_state: PhysicsStudioState =
        serde_json::from_value(stored_json["physics_studio"].clone()).unwrap();
    assert_eq!(stored_state, oracle_state);

    // Insufficient permission: tool absent from the allowlist is
    // denied at the bridge and nothing is written.
    let tmp2 = TempDir::new("plan-physics800-deny");
    let project2 = tmp2.path().join("project");
    std::fs::create_dir_all(&project2).unwrap();
    let (scene_file2, revision2) = seed_project(&project2);
    let before = std::fs::read(&scene_file2).unwrap();
    let plan2 = write_plan(tmp2.path(), "physics-plan.json", &plan_value(&revision2));
    let run2 = run_data_plan(&project2, &plan2, &["--allow-tool", "scene.get"], None);
    assert_eq!(run2.exit_code, 4, "envelope: {}", run2.envelope);
    assert_eq!(run2.envelope["outcome"], "program_error");
    assert_eq!(run2.envelope["denied_calls"], 1);
    assert_eq!(run2.envelope["mcp_calls"], 0);
    let steps2 = run2.envelope["steps"].as_array().unwrap();
    assert_eq!(steps2.len(), 1, "plan must stop at the denied step");
    assert_eq!(steps2[0]["error"]["code"], "denied");
    assert_eq!(std::fs::read(&scene_file2).unwrap(), before);
}
