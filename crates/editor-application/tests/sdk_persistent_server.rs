//! TASK-194: integration test against the real `editor-sdk-server`
//! binary over stdio (newline-delimited JSON). Covers CLI-parity
//! args requests (same exit codes/envelopes as the short transport),
//! the programmable runtime session (launch/step/run/input/inspect/
//! cancel/export) over the shared `gameplay-runtime` stack, clean
//! shutdown, and structured errors. The child is always reaped
//! (kill on drop) so no orphan server survives the test; every read
//! has a timeout so a wedged server fails instead of hanging.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

/// Unique temp directory, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-sdk194-{tag}-{}-{nanos}",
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

fn binary() -> PathBuf {
    if let Some(p) = option_env!("CARGO_BIN_EXE_editor-sdk-server") {
        return PathBuf::from(p);
    }
    let exe = std::env::current_exe().expect("test exe path");
    let candidate = exe
        .parent()
        .and_then(|deps| deps.parent())
        .map(|profile| profile.join("editor-sdk-server"))
        .expect("binary sibling of the test target dir");
    assert!(
        candidate.exists(),
        "SDK server binary at {}",
        candidate.display()
    );
    candidate
}

struct ServerChild(Child);

impl Drop for ServerChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct SdkClient {
    _child: ServerChild,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: u64,
}

impl SdkClient {
    fn spawn(project_dir: &Path) -> Self {
        let mut child = Command::new(binary())
            .arg("--project-dir")
            .arg(project_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn editor-sdk-server");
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
            next_id: 1,
        }
    }

    fn send(&mut self, payload: Value) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let mut payload = payload;
        payload["id"] = json!(id);
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{payload}").expect("write request");
        stdin.flush().expect("flush request");
        id
    }

    fn read_response(&self, expect_id: u64) -> Value {
        loop {
            match self.lines.recv_timeout(Duration::from_secs(30)) {
                Ok(line) => {
                    let value: Value =
                        serde_json::from_str(&line).expect("server line is JSON");
                    if value.get("id").and_then(Value::as_u64) == Some(expect_id) {
                        return value;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    panic!("timed out waiting for response {expect_id}")
                }
                Err(RecvTimeoutError::Disconnected) => {
                    panic!("server closed stdout waiting for response {expect_id}")
                }
            }
        }
    }

    fn call(&mut self, payload: Value) -> Value {
        let id = self.send(payload);
        self.read_response(id)
    }

    fn args(&mut self, args: Vec<String>) -> (i64, String, String) {
        let response = self.call(json!({ "args": args }));
        assert_eq!(response["ok"], json!(true), "args call ok: {response}");
        (
            response["exit_code"].as_i64().expect("exit_code"),
            response["stdout"].as_str().expect("stdout").to_string(),
            response["stderr"].as_str().expect("stderr").to_string(),
        )
    }

    fn method_ok(&mut self, method: &str, params: Value) -> Value {
        let response = self.call(json!({ "method": method, "params": params }));
        assert_eq!(
            response["ok"],
            json!(true),
            "{method} ok: {response}"
        );
        response["result"].clone()
    }
}

fn player_x(snapshot: &Value) -> f64 {
    let entities = snapshot["entities"].as_array().expect("entities array");
    let player = entities
        .iter()
        .find(|e| e["name"] == json!("Player"))
        .expect("Player entity in snapshot");
    player["translation"][0].as_f64().expect("translation x")
}

#[test]
fn persistent_server_args_runtime_cancel_and_export() {
    let project = TempDir::new("proj");
    let dir = project.path().to_path_buf();
    let dir_str = dir.to_string_lossy().to_string();
    let mut client = SdkClient::spawn(&dir);

    // ping
    let pong = client.method_ok("ping", json!({}));
    assert_eq!(pong["pong"], json!(true));

    // CLI parity: create + author a player entity + read back.
    let (code, stdout, stderr) = client.args(vec![
        "create".into(),
        "--project-dir".into(),
        dir_str.clone(),
        "--path".into(),
        "scenes/main.scene.json".into(),
        "--scene-id".into(),
        "main".into(),
    ]);
    assert_eq!(code, 0, "create exit: {stderr}");
    let created: Value = serde_json::from_str(&stdout).expect("create envelope");
    assert_eq!(created["entity_count"], json!(0));

    let components = json!([
        {"type_id": "editor.Name", "values": {"name": "Player"}},
        {"type_id": "editor.Transform2D", "values": {
            "translation": {"x": 0.0, "y": 0.0},
            "rotation": 0.0,
            "scale": {"x": 1.0, "y": 1.0}
        }},
        {"type_id": "game.PlayerController", "values": {"speed": 200.0}}
    ])
    .to_string();
    let (code, _stdout, stderr) = client.args(vec![
        "entity-create".into(),
        "--project-dir".into(),
        dir_str.clone(),
        "--path".into(),
        "scenes/main.scene.json".into(),
        "--id".into(),
        "player".into(),
        "--name".into(),
        "Player".into(),
        "--components".into(),
        components,
    ]);
    assert_eq!(code, 0, "entity-create exit: {stderr}");

    // Error parity: missing scene -> exit 3 + not_found envelope.
    let (code, stdout, stderr) = client.args(vec![
        "get".into(),
        "--project-dir".into(),
        dir_str.clone(),
        "--path".into(),
        "scenes/missing.scene.json".into(),
    ]);
    assert_eq!(code, 3, "not_found exit code");
    assert!(stdout.is_empty(), "nothing on stdout on failure");
    let envelope: Value = serde_json::from_str(&stderr).expect("error envelope");
    assert_eq!(envelope["error"]["code"], json!("not_found"));

    // Runtime session: launch, step right 3 ticks (200 * 0.1 * 3 = 60).
    let launched = client.method_ok(
        "runtime.launch",
        json!({ "path": "scenes/main.scene.json" }),
    );
    let session_id = launched["session_id"].as_str().expect("session id").to_string();
    assert_eq!(launched["entity_count"], json!(1));

    let stepped = client.method_ok(
        "runtime.step",
        json!({ "session_id": session_id, "ticks": 3, "input": {"right": true} }),
    );
    let snapshot = &stepped["snapshot"];
    assert_eq!(snapshot["tick_count"], json!(3));
    let x = player_x(snapshot);
    assert!((x - 60.0).abs() < 0.5, "player x after 3 right ticks ≈ 60, got {x}");

    // input sets the held keys without ticking.
    let held = client.method_ok(
        "runtime.input",
        json!({ "session_id": session_id, "input": {"left": true} }),
    );
    assert_eq!(held["left"], json!(true));
    let inspected = client.method_ok(
        "runtime.inspect",
        json!({ "session_id": session_id }),
    );
    assert_eq!(inspected["tick_count"], json!(3), "input alone does not tick");

    // Cancellable long run: start it, cancel from the same wire, and
    // prove it stopped early while the session stays responsive.
    let run_id = client.send(json!({
        "method": "runtime.run",
        "params": {
            "session_id": session_id,
            "ticks": 10_000_000,
            "input": {"right": true}
        }
    }));
    std::thread::sleep(Duration::from_millis(200));
    let cancel_id = client.send(json!({
        "method": "runtime.cancel",
        "params": { "session_id": session_id }
    }));
    let run_response = client.read_response(run_id);
    assert_eq!(run_response["ok"], json!(true), "run ok: {run_response}");
    let result = &run_response["result"];
    assert_eq!(result["cancelled"], json!(true), "run cancelled: {result}");
    let executed = result["ticks_executed"].as_u64().expect("ticks_executed");
    assert!(
        executed < 10_000_000,
        "cancel stopped the run early, executed {executed}"
    );
    let after_cancel = result["snapshot"]["tick_count"].as_u64().expect("tick_count");
    assert_eq!(after_cancel, 3 + executed, "snapshot matches executed ticks");

    let cancel_response = client.read_response(cancel_id);
    assert_eq!(cancel_response["ok"], json!(true), "cancel ok: {cancel_response}");

    // Session still responsive after cancellation.
    let inspected = client.method_ok(
        "runtime.inspect",
        json!({ "session_id": session_id }),
    );
    assert_eq!(inspected["tick_count"], json!(3 + executed));

    // Unknown session -> structured not_found.
    let response = client.call(json!({
        "method": "runtime.inspect",
        "params": { "session_id": "runtime-9999" }
    }));
    assert_eq!(response["ok"], json!(false));
    assert_eq!(response["error"]["code"], json!("not_found"));

    // Export: generated Rust source written and hash-verified.
    let export_path = dir.join("export/scene.rs");
    let exported = client.method_ok(
        "runtime.export",
        json!({
            "path": "scenes/main.scene.json",
            "output_path": export_path.to_string_lossy()
        }),
    );
    assert_eq!(exported["entity_count"], json!(1));
    let metadata = std::fs::metadata(&export_path).expect("export file exists");
    assert_eq!(
        exported["size_bytes"].as_u64().expect("size_bytes"),
        metadata.len(),
        "reported size matches the artifact on disk"
    );
    let source = std::fs::read_to_string(&export_path).expect("export readable");
    assert!(source.contains("Player"), "exported source includes the entity");

    // Close the runtime session, then the server process cleanly.
    let closed = client.method_ok(
        "runtime.close",
        json!({ "session_id": session_id }),
    );
    assert_eq!(closed["closed"], json!(true));

    let response = client.call(json!({ "method": "session.close", "params": {} }));
    assert_eq!(response["ok"], json!(true));
    let status = client
        ._child
        .0
        .try_wait()
        .expect("poll child");
    // The executor breaks after answering close; give it a moment.
    let status = match status {
        Some(s) => s,
        None => {
            std::thread::sleep(Duration::from_millis(500));
            client
                ._child
                .0
                .try_wait()
                .expect("poll child after close")
                .expect("child exits after session.close")
        }
    };
    assert!(status.success(), "clean shutdown, got {status}");
}
