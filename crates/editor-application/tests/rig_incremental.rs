//! TASK-260: consumer-observed rig revisions as a real CAS and
//! incremental mutation replies on the stored routes.
//!
//! Covered here (the WASM bridge route is
//! `editor-bevy/tests/rig_service_path.rs`):
//! - two consumers observe the same rig revision (`rig-get`);
//!   the second one's incompatible change is rejected with the
//!   typed `revision_conflict` (rig expected/actual), the stored
//!   rig is byte-identical afterwards (no loss, no silent
//!   application), and a re-observed retry succeeds;
//! - mutation replies are delta + confirmation by default (no
//!   `rig_state`); `--include-snapshot` opts into the full next
//!   state, whose revision matches the envelope's;
//! - the MCP generic dispatch forwards `include_snapshot`
//!   (bare boolean flag) and rejects non-boolean values.
//!
//! Measurements print `RIG260 …` lines (run with `--nocapture`):
//! byte counts are UTF-8 lengths of the CLI stdout envelopes for
//! identical rotations; latency is mean wall time per guarded
//! rotation through `scene_cli::execute` (includes store IO).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use editor_application::scene_cli::{ExecResult, execute};
use editor_bevy::operation_log::ProcessorApply;
use editor_model::rig_contract::rig_revision;
use editor_model::rig_studio::RigStudioState;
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
            "bevy2d-rig260-{tag}-{}-{n}-{nanos}",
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

fn run(args: &[&str]) -> ExecResult {
    execute(args.iter().map(|s| s.to_string()).collect(), ProcessorApply)
}

fn ok(args: &[&str]) -> Value {
    let out = run(args);
    assert_eq!(
        out.exit_code, 0,
        "expected success for {args:?}, stderr: {}",
        out.stderr
    );
    serde_json::from_str(&out.stdout).expect("stdout is JSON")
}

fn ok_raw(args: &[&str]) -> (String, Value) {
    let out = run(args);
    assert_eq!(
        out.exit_code, 0,
        "expected success for {args:?}, stderr: {}",
        out.stderr
    );
    let value: Value = serde_json::from_str(&out.stdout).expect("stdout is JSON");
    (out.stdout, value)
}

fn err(args: &[&str]) -> (i32, Value) {
    let out = run(args);
    assert_ne!(out.exit_code, 0, "expected failure for {args:?}");
    assert!(out.stdout.is_empty(), "failure writes nothing to stdout");
    let envelope: Value = serde_json::from_str(&out.stderr).expect("stderr is JSON");
    assert_eq!(envelope["ok"], json!(false));
    (out.exit_code, envelope)
}

const SCENE: &str = "scenes/main.scene.json";

fn rig_rev(dir: &Path) -> String {
    ok(&[
        "rig-get",
        "--project-dir",
        dir.to_str().unwrap(),
        "--path",
        SCENE,
    ])["rig"]["rig_revision"]
        .as_str()
        .expect("rig present")
        .to_string()
}

fn create_scene_and_rig(dir: &Path) -> String {
    let pd = dir.to_str().unwrap();
    ok(&[
        "create",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--scene-id",
        "main",
        "--name",
        "Main",
    ]);
    let created = ok(&[
        "rig-create",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--slug",
        "biped",
        "--size",
        "180",
        "--expected-revision",
        "",
    ]);
    created["rig_revision"]
        .as_str()
        .expect("rig_revision")
        .to_string()
}

fn rotate(dir: &Path, value: f64, expected: &str, snapshot: bool) -> (String, Value) {
    let pd = dir.to_str().unwrap();
    let value = value.to_string();
    let mut args = vec![
        "rig-set-bone-rotation",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--bone",
        "forearm_left",
        "--rotation-rad",
        &value,
        "--expected-revision",
        expected,
    ];
    if snapshot {
        args.push("--include-snapshot");
    }
    ok_raw(&args)
}

/// AC: two consumers start from the same observed revision; the
/// second incompatible change is rejected typed, without loss.
#[test]
fn two_consumers_same_revision_second_rejected_without_loss() {
    let dir = TempDir::new("cas");
    let rev0 = create_scene_and_rig(dir.path());

    // Both consumers observe the same revision via rig-get.
    let observed_a = rig_rev(dir.path());
    let observed_b = rig_rev(dir.path());
    assert_eq!(observed_a, rev0);
    assert_eq!(observed_b, rev0);

    // Consumer A commits first.
    let (_, a) = rotate(dir.path(), 0.3, &observed_a, false);
    assert!(
        a.get("rig_state").is_none(),
        "default reply is delta-only: {a}"
    );
    assert!(a["delta"].is_object(), "delta confirmation present: {a}");
    let rev_a = a["rig_revision"].as_str().expect("revA").to_string();
    assert_ne!(rev_a, rev0);
    assert_eq!(rig_rev(dir.path()), rev_a);

    // Consumer B replays its incompatible change on the stale
    // revision: exit 4, typed rig conflict, stored rig untouched.
    let pd = dir.path().to_str().unwrap();
    let (code, envelope) = err(&[
        "rig-set-bone-rotation",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--bone",
        "forearm_left",
        "--rotation-rad",
        "0.9",
        "--expected-revision",
        &observed_b,
    ]);
    assert_eq!(code, 4);
    assert_eq!(envelope["error"]["code"], "revision_conflict");
    assert_eq!(envelope["error"]["expected_revision"], observed_b);
    assert_eq!(envelope["error"]["actual_revision"], rev_a);
    assert_eq!(
        rig_rev(dir.path()),
        rev_a,
        "rejected writer must not move the stored rig"
    );

    // B re-observes and retries: now it lands.
    let observed_b2 = rig_rev(dir.path());
    let (_, b) = rotate(dir.path(), 0.9, &observed_b2, false);
    let rev_b = b["rig_revision"].as_str().expect("revB").to_string();
    assert_ne!(rev_b, rev_a);
    assert_eq!(rig_rev(dir.path()), rev_b);
}

/// Snapshot opt-in: full state only on request; bytes + latency
/// measured on identical rotations through the CLI dispatch.
#[test]
fn snapshot_only_on_explicit_opt_in_bytes_and_latency() {
    let dir = TempDir::new("snapshot");
    let rev0 = create_scene_and_rig(dir.path());

    let (bytes_default, default_env) = rotate(dir.path(), 0.3, &rev0, false);
    assert!(
        default_env.get("rig_state").is_none(),
        "default: {default_env}"
    );
    let rev1 = default_env["rig_revision"]
        .as_str()
        .expect("rev1")
        .to_string();

    let (bytes_snapshot, snapshot_env) = rotate(dir.path(), 0.4, &rev1, true);
    let rig_state = snapshot_env
        .get("rig_state")
        .expect("snapshot opt-in carries rig_state");
    let state: RigStudioState =
        serde_json::from_value(rig_state.clone()).expect("rig_state parses as RigStudioState");
    assert_eq!(
        rig_revision(&state),
        snapshot_env["rig_revision"]
            .as_str()
            .expect("envelope revision"),
        "snapshot state revision must match the envelope revision"
    );
    println!(
        "RIG260 cli_bytes default_reply={} snapshot_reply={}",
        bytes_default.len(),
        bytes_snapshot.len()
    );
    assert!(
        bytes_snapshot.len() > bytes_default.len() * 4,
        "snapshot reply must dwarf the delta reply ({} vs {})",
        bytes_default.len(),
        bytes_snapshot.len()
    );

    // Latency per mode: alternating guarded rotations (each lands),
    // mean wall time through execute() incl. store IO + serialize.
    let mut rev = snapshot_env["rig_revision"]
        .as_str()
        .expect("rev")
        .to_string();
    for (label, snapshot) in [("delta", false), ("snapshot", true)] {
        let n = 15;
        let start = Instant::now();
        for i in 0..n {
            let v = if i % 2 == 0 { 0.3 } else { 0.4 };
            let (_, env) = rotate(dir.path(), v, &rev, snapshot);
            rev = env["rig_revision"]
                .as_str()
                .expect("loop revision")
                .to_string();
        }
        let per_op_ms = start.elapsed().as_secs_f64() / n as f64 * 1000.0;
        println!("RIG260 cli_latency_ms_per_op mode={label} {per_op_ms:.3} (n={n})");
    }
}

// ── MCP route: include_snapshot boolean forwarding ──────────────────
// Minimal stdio client (same wire pattern as rig_parity path D).

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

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
        "MCP server binary at {} (build editor-mcp-server first)",
        candidate.display()
    );
    candidate
}

struct McpClient {
    _child: Child,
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
            _child: child,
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
            .expect("write to server stdin");
        self.stdin.as_mut().unwrap().flush().unwrap();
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
                Err(RecvTimeoutError::Disconnected) => panic!("server closed stdout"),
            };
            let msg: Value = serde_json::from_str(&line).expect("server line is JSON");
            if msg.get("id").and_then(Value::as_u64) == Some(id) {
                assert!(msg.get("error").is_none(), "wire error for {method}: {msg}");
                return msg.get("result").cloned().expect("result present");
            }
        }
    }

    fn handshake(&mut self) {
        let init = self.request(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "task260-test", "version": "0.1.0" }
            }),
        );
        assert_eq!(init["serverInfo"]["name"], "editor-mcp-server");
        self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    }

    /// Full `tools/call` result (isError is asserted by callers).
    fn call_raw(&mut self, name: &str, arguments: Value) -> Value {
        self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )
    }

    fn call_ok(&mut self, name: &str, arguments: Value) -> Value {
        let result = self.call_raw(name, arguments);
        assert_eq!(
            result["isError"],
            Value::Bool(false),
            "{name} failed: {result}"
        );
        result["structuredContent"].clone()
    }

    fn shutdown(mut self) {
        drop(self.stdin.take());
        let _ = self._child.wait();
    }
}

/// MCP: `include_snapshot: true` forwards the bare flag (reply
/// carries `rig_state`), `false`/absent does not, and a
/// non-boolean value is rejected typed.
#[test]
fn mcp_include_snapshot_forwarding_and_bool_validation() {
    let dir = TempDir::new("mcp-snapshot");
    let rev0 = create_scene_and_rig(dir.path());

    let mut client = McpClient::spawn(dir.path());
    client.handshake();

    let snapshot = client.call_ok(
        "rig.set_bone_rotation",
        json!({
            "path": SCENE, "bone": "forearm_left", "rotation_rad": 0.3,
            "expected_revision": rev0, "include_snapshot": true,
        }),
    );
    assert!(
        snapshot.get("rig_state").is_some(),
        "MCP snapshot opt-in must carry rig_state: {snapshot}"
    );
    let rev1 = snapshot["rig_revision"].as_str().expect("rev1").to_string();

    let delta = client.call_ok(
        "rig.set_bone_rotation",
        json!({
            "path": SCENE, "bone": "forearm_left", "rotation_rad": 0.4,
            "expected_revision": rev1, "include_snapshot": false,
        }),
    );
    assert!(
        delta.get("rig_state").is_none(),
        "explicit false must stay delta: {delta}"
    );
    let rev2 = delta["rig_revision"].as_str().expect("rev2").to_string();

    let plain = client.call_ok(
        "rig.set_bone_rotation",
        json!({
            "path": SCENE, "bone": "forearm_left", "rotation_rad": 0.3,
            "expected_revision": rev2,
        }),
    );
    assert!(
        plain.get("rig_state").is_none(),
        "absent must stay delta: {plain}"
    );

    let rev3 = plain["rig_revision"].as_str().expect("rev3").to_string();
    let bad = client.call_raw(
        "rig.set_bone_rotation",
        json!({
            "path": SCENE, "bone": "forearm_left", "rotation_rad": 0.4,
            "expected_revision": rev3, "include_snapshot": "yes",
        }),
    );
    assert_eq!(
        bad["isError"],
        Value::Bool(true),
        "non-boolean must fail: {bad}"
    );
    assert_eq!(
        bad["structuredContent"]["error"]["code"], "invalid_input",
        "typed bool rejection: {bad}"
    );
    assert_eq!(rig_rev(dir.path()), rev3, "rejected bool op wrote nothing");

    client.shutdown();
}
