//! Shared test support for `editor-application` integration tests
//! (TASK-334), following the `editor-bevy/tests/support/` pattern.
//!
//! ## `SdkClient` — one newline-JSON client for `editor-sdk-server`
//!
//! Unified from five per-file copies (`differential_contract`,
//! `forest_adventure`, `sdk_persistent_server`, `composable_demo`,
//! `composition_lab`). The child is always reaped on drop and every
//! read times out instead of hanging. The per-call timeout is
//! configurable: `spawn` uses [`DEFAULT_RPC_TIMEOUT`] (30 s, the
//! historical default of four copies); a caller whose scenario
//! needs a tighter hang guard passes its own via
//! `spawn_with_timeout` or `call_with_timeout` (the composition-lab
//! copy used a 10 s diagnostic guard, TASK-293). Slow first
//! `runtime.launch` responses are server-side artefact hashing
//! (see `docs/testing/pyramid.md`, TASK-334), not client waits —
//! the timeout is a hang guard, never a pass/fail budget to tune.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::Duration;

use serde_json::{json, Value};

/// Default per-response hang guard (the former 30 s copies).
pub const DEFAULT_RPC_TIMEOUT: Duration = Duration::from_secs(30);

/// `editor-sdk-server` binary: `CARGO_BIN_EXE` when cargo builds it
/// for this test crate, else the sibling of the test binary in the
/// shared target dir (the contracts prelude builds `editor-bevy`
/// first so the sibling is fresh, TASK-326).
pub fn sdk_server_binary() -> PathBuf {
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

/// Minimal newline-JSON client for `editor-sdk-server`.
pub struct SdkClient {
    child: ServerChild,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: u64,
    timeout: Duration,
}

#[allow(dead_code)]
impl SdkClient {
    pub fn spawn(project_dir: &Path) -> Self {
        Self::spawn_with_timeout(project_dir, DEFAULT_RPC_TIMEOUT)
    }

    pub fn spawn_with_timeout(project_dir: &Path, timeout: Duration) -> Self {
        let mut child = Command::new(sdk_server_binary())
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
            child: ServerChild(child),
            stdin: Some(stdin),
            lines: rx,
            next_id: 1,
            timeout,
        }
    }

    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    pub fn send(&mut self, payload: Value) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let mut payload = payload;
        payload["id"] = json!(id);
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{payload}").expect("write request");
        stdin.flush().expect("flush request");
        id
    }

    pub fn read_response(&self, expect_id: u64) -> Value {
        self.read_response_with_timeout(expect_id, self.timeout)
    }

    pub fn read_response_with_timeout(&self, expect_id: u64, timeout: Duration) -> Value {
        loop {
            match self.lines.recv_timeout(timeout) {
                Ok(line) => {
                    let value: Value = serde_json::from_str(&line).expect("server line is JSON");
                    if value.get("id").and_then(Value::as_u64) == Some(expect_id) {
                        return value;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    panic!("timed out after {timeout:?} waiting for response {expect_id}")
                }
                Err(RecvTimeoutError::Disconnected) => {
                    panic!("server closed stdout waiting for response {expect_id}")
                }
            }
        }
    }

    /// Next response line regardless of id (e.g. the oversized-line
    /// rejection carries `id: null`, TASK-330).
    pub fn next_response(&self) -> Value {
        self.next_response_with_timeout(self.timeout)
    }

    pub fn next_response_with_timeout(&self, timeout: Duration) -> Value {
        match self.lines.recv_timeout(timeout) {
            Ok(line) => serde_json::from_str(&line).expect("server line is JSON"),
            Err(RecvTimeoutError::Timeout) => {
                panic!("timed out after {timeout:?} waiting for a response")
            }
            Err(RecvTimeoutError::Disconnected) => {
                panic!("server closed stdout waiting for a response")
            }
        }
    }

    pub fn call(&mut self, payload: Value) -> Value {
        self.call_with_timeout(payload, self.timeout)
    }

    pub fn call_with_timeout(&mut self, payload: Value, timeout: Duration) -> Value {
        let id = self.send(payload);
        self.read_response_with_timeout(id, timeout)
    }

    /// Write one raw line verbatim (oversized-line probes whose
    /// rejection carries `id: null`, TASK-330).
    pub fn write_raw_line(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{line}").expect("write raw line");
        stdin.flush().expect("flush raw line");
    }

    pub fn method_ok(&mut self, method: &str, params: Value) -> Value {
        let response = self.call(json!({ "method": method, "params": params }));
        assert_eq!(response["ok"], json!(true), "{method} ok: {response}");
        response["result"].clone()
    }

    /// CLI-parity args call asserting exit 0; returns the parsed
    /// stdout envelope (or `Value::Null` when stdout is not JSON).
    pub fn args_ok(&mut self, args: Vec<String>) -> Value {
        let response = self.call(json!({ "args": args }));
        assert_eq!(response["ok"], json!(true), "args ok: {response}");
        assert_eq!(response["exit_code"], json!(0), "args exit 0: {response}");
        let stdout = response["stdout"].as_str().unwrap_or("");
        serde_json::from_str(stdout).unwrap_or(Value::Null)
    }

    /// CLI-parity args call returning the raw envelope fields.
    pub fn args(&mut self, args: Vec<String>) -> (i64, String, String) {
        let response = self.call(json!({ "args": args }));
        assert_eq!(response["ok"], json!(true), "args call ok: {response}");
        (
            response["exit_code"].as_i64().expect("exit_code"),
            response["stdout"].as_str().expect("stdout").to_string(),
            response["stderr"].as_str().expect("stderr").to_string(),
        )
    }

    /// Poll the server child (clean-shutdown checks after
    /// `session.close`).
    pub fn try_wait(&mut self) -> std::io::Result<Option<ExitStatus>> {
        self.child.0.try_wait()
    }
}
