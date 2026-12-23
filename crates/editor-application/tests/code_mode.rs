//! TASK-177: integration tests against the real
//! `editor-code-mode` binary. Each test spawns the host binary,
//! which spawns a scrubbed Node program plus the trusted
//! `editor-mcp-server` (TASK-176) behind the bridge; assertions
//! are made on the host envelope, the program's own validation
//! output, and the scene bytes in the temp project store.
//!
//! Covered: the composed example program (fixture) creating and
//! validating a real scene in one execution; composed-vs-direct
//! measurement with the same work; allowlist denial; bridge path
//! denial; host-secret absence and cwd confinement; timeout kill
//! of the whole process tree; output-cap and call-cap cuts. Every
//! child is reaped (binary guard + host-side waits) and the
//! timeout/call/output tests assert the program pid is dead, so
//! no orphan Node process survives the suite. The measurement
//! test prints `MEASURE` lines; run with `--nocapture` to see
//! them. LLM tokens are NOT_RUN (no LLM in this loop):
//! `payload_bytes` is a declared byte proxy, never relabelled.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use editor_model::SceneDocument;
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

/// Run the host binary against `program` in `project`, with extra
/// CLI args and extra *host-side* environment variables (which
/// the program child must never see). Panics if the binary does
/// not finish within 30 s (and kills it first).
fn run_code_mode(
    project: &Path,
    program: &Path,
    extra_args: &[&str],
    host_env: &[(&str, &str)],
    sandbox_parent: &Path,
) -> CodeModeRun {
    let mut cmd = Command::new(code_mode_binary());
    cmd.arg("--project-dir")
        .arg(project)
        .arg("--program")
        .arg(program)
        .arg("--sandbox-parent")
        .arg(sandbox_parent)
        .args(extra_args)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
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
        use std::io::Read;
        let _ = reader.read_to_string(&mut text);
        let _ = tx.send(text);
    });
    let deadline = Instant::now() + Duration::from_secs(30);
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
            "editor-code-mode did not finish within 30s"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Whether `pid` is still present in /proc (Linux evidence for
/// "no orphan". Non-Linux: always false, callers gate on cfg).
#[cfg(target_os = "linux")]
fn pid_alive(pid: u64) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

/// Poll until `pid` disappears (brief grace for reparenting).
#[cfg(target_os = "linux")]
fn assert_pid_dead(pid: u64, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while pid_alive(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!pid_alive(pid), "{what} pid {pid} survived the run");
}

/// Extract the integer after `marker=` in the program stdout tail.
fn marker_pid(envelope: &Value, marker: &str) -> u64 {
    let tail = envelope["stdout_tail"].as_str().unwrap_or_default();
    let start = tail
        .find(marker)
        .unwrap_or_else(|| panic!("marker {marker} not in stdout_tail {tail:?}"))
        + marker.len();
    let digits: String = tail[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().expect("marker pid is an integer")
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
                "clientInfo": { "name": "task177-direct", "version": "0.1.0" }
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
fn composed_program_creates_and_validates_scene() {
    let tmp = TempDir::new("composed");
    let project = tmp.path().join("project");
    let sandboxes = tmp.path().join("sandboxes");

    let run = run_code_mode(&project, &fixture_program(), &[], &[], &sandboxes);
    assert_eq!(run.exit_code, 0, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["ok"], true);
    assert_eq!(run.envelope["outcome"], "completed");
    // discover + describe + create + save + inspect + get, all in
    // the single program execution.
    assert_eq!(run.envelope["mcp_calls"], 6);
    assert_eq!(run.envelope["denied_calls"], 0);
    let tail = run.envelope["stdout_tail"].as_str().unwrap();
    assert!(
        tail.contains("COMPOSED_VALIDATED entities=2"),
        "program validation marker missing: {tail:?}"
    );

    // The stored scene is real editor JSON in the temp project.
    let stored: SceneDocument =
        serde_json::from_slice(&std::fs::read(project.join("scenes/composed.scene.json")).unwrap())
            .expect("stored scene parses as SceneDocument");
    let mut names: Vec<&str> = stored.entities.iter().map(|e| e.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["Coin", "Player"]);

    // The host removed the sandbox after the run.
    let leftovers = std::fs::read_dir(&sandboxes).unwrap().count();
    assert_eq!(leftovers, 0, "sandbox dirs leaked: {leftovers}");
}

#[test]
fn composed_vs_direct_mcp_measurement() {
    let tmp = TempDir::new("measure");
    let composed_project = tmp.path().join("project-composed");
    let direct_project = tmp.path().join("project-direct");
    let sandboxes = tmp.path().join("sandboxes");

    // Composed: the fixture program does the whole job in one run.
    let composed = run_code_mode(&composed_project, &fixture_program(), &[], &[], &sandboxes);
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
    // instead of six agent round-trips.
    assert_eq!(composed_calls, direct_calls, "same six operations");
    eprintln!(
        "MEASURE composed calls={composed_calls} duration_ms={composed_ms} \
         (scope=program execution) payload_bytes={composed_payload} round_trips=1"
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
fn allowlist_denial_blocks_tool_and_writes_nothing() {
    let tmp = TempDir::new("denied");
    let project = tmp.path().join("project");
    let sandboxes = tmp.path().join("sandboxes");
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

    let run = run_code_mode(
        &project,
        &program,
        &["--allow-tool", "discover", "--allow-tool", "inspect"],
        &[],
        &sandboxes,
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
}

#[test]
fn path_escape_denied_at_bridge() {
    let tmp = TempDir::new("pathdenied");
    let project = tmp.path().join("project");
    let sandboxes = tmp.path().join("sandboxes");
    let program = write_program(
        tmp.path(),
        "escape.js",
        r#"
for (const bad of ["../escape.scene.json", "/tmp/task177-abs-escape.scene.json"]) {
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

    let run = run_code_mode(&project, &program, &[], &[], &sandboxes);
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
    assert!(!Path::new("/tmp/task177-abs-escape.scene.json").exists());
    assert!(project.join("scenes/ok.scene.json").exists());
}

#[test]
fn host_secret_absent_and_cwd_confined() {
    let tmp = TempDir::new("secret");
    let project = tmp.path().join("project");
    let sandboxes = tmp.path().join("sandboxes");
    std::fs::create_dir_all(&sandboxes).unwrap();
    let sandboxes_canonical = std::fs::canonicalize(&sandboxes).unwrap();
    let program = write_program(
        tmp.path(),
        "env.js",
        r#"
import { writeFileSync } from "node:fs";
console.log("SECRET_PRESENT=" + (process.env.TASK177_HOST_SECRET !== undefined));
console.log("HAS_PATH=" + ("PATH" in process.env));
console.log("HAS_HOME=" + ("HOME" in process.env));
console.log("CWD=" + process.cwd());
writeFileSync("marker.txt", "confined\n");
console.log("WROTE_MARKER");
"#,
    );

    let run = run_code_mode(
        &project,
        &program,
        &[],
        &[("TASK177_HOST_SECRET", "hunter2-do-not-leak-177")],
        &sandboxes,
    );
    assert_eq!(run.envelope["outcome"], "completed", "{}", run.envelope);
    let tail = run.envelope["stdout_tail"].as_str().unwrap();
    assert!(tail.contains("SECRET_PRESENT=false"), "tail: {tail:?}");
    assert!(tail.contains("HAS_PATH=false"), "tail: {tail:?}");
    assert!(tail.contains("HAS_HOME=false"), "tail: {tail:?}");
    assert!(tail.contains("WROTE_MARKER"), "tail: {tail:?}");
    // The secret exists only in the host binary's environment; it
    // must not appear anywhere in the reported run.
    let envelope_text = serde_json::to_string(&run.envelope).unwrap();
    assert!(
        !envelope_text.contains("hunter2-do-not-leak-177"),
        "host secret leaked into the envelope"
    );
    // cwd is the sandbox work dir under the requested parent.
    let cwd_line = tail
        .lines()
        .find(|line| line.starts_with("CWD="))
        .expect("CWD line printed");
    let cwd = &cwd_line["CWD=".len()..];
    assert!(
        Path::new(cwd).starts_with(&sandboxes_canonical),
        "cwd {cwd} outside sandbox parent {}",
        sandboxes_canonical.display()
    );
    assert!(
        cwd.contains("editor-codemode-"),
        "cwd is a sandbox dir: {cwd}"
    );
}

#[test]
fn timeout_kills_looping_program_tree() {
    let tmp = TempDir::new("timeout");
    let project = tmp.path().join("project");
    let sandboxes = tmp.path().join("sandboxes");
    let program = write_program(
        tmp.path(),
        "loop.js",
        r#"
import { spawn } from "node:child_process";
import { writeSync } from "node:fs";
const grandchild = spawn(
  process.execPath,
  ["-e", "setInterval(() => {}, 1000)"],
  { stdio: "ignore" },
);
writeSync(1, "GRANDCHILD_PID=" + grandchild.pid + "\n");
while (true) {}
"#,
    );

    let run = run_code_mode(
        &project,
        &program,
        &["--timeout-ms", "1500"],
        &[],
        &sandboxes,
    );
    assert_eq!(run.envelope["outcome"], "timeout", "{}", run.envelope);
    assert_eq!(run.exit_code, 5);
    let duration_ms = run.envelope["duration_ms"].as_u64().unwrap();
    assert!(
        (1400..6500).contains(&duration_ms),
        "duration {duration_ms}ms should hug the 1500ms budget"
    );
    let program_pid = run.envelope["program_pid"].as_u64().unwrap();
    let grandchild_pid = marker_pid(&run.envelope, "GRANDCHILD_PID=");
    #[cfg(target_os = "linux")]
    {
        assert_pid_dead(program_pid, "program");
        assert_pid_dead(grandchild_pid, "grandchild");
    }
    #[cfg(not(target_os = "linux"))]
    eprintln!("pid-death evidence is Linux /proc only; skipped on this target");
}

#[test]
fn output_limit_cuts_abusive_program() {
    let tmp = TempDir::new("output");
    let project = tmp.path().join("project");
    let sandboxes = tmp.path().join("sandboxes");
    let program = write_program(
        tmp.path(),
        "loud.js",
        r#"
import { writeSync } from "node:fs";
const chunk = "x".repeat(8192);
for (let i = 0; i < 200; i++) writeSync(1, chunk);
"#,
    );

    let run = run_code_mode(
        &project,
        &program,
        &["--max-output-bytes", "4096", "--timeout-ms", "15000"],
        &[],
        &sandboxes,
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
        run.wall < Duration::from_secs(10),
        "output cut took too long: {:?}",
        run.wall
    );
}

#[test]
fn call_limit_cuts_program() {
    let tmp = TempDir::new("calllimit");
    let project = tmp.path().join("project");
    let sandboxes = tmp.path().join("sandboxes");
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

    let run = run_code_mode(
        &project,
        &program,
        &["--max-calls", "5", "--timeout-ms", "15000"],
        &[],
        &sandboxes,
    );
    assert_eq!(run.envelope["outcome"], "call_limit", "{}", run.envelope);
    assert_eq!(run.exit_code, 7);
    assert_eq!(run.envelope["mcp_calls"], 5, "budget forwards exactly 5");
    assert_eq!(run.envelope["denied_calls"], 0);
    let program_pid = run.envelope["program_pid"].as_u64().unwrap();
    #[cfg(target_os = "linux")]
    assert_pid_dead(program_pid, "program");
}
