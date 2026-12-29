//! TASK-628 (AF-03), WebMCP host surface: the real loopback
//! HTTP sidecar of `editor-mcp-server` (`POST /v1/runtime/
//! dispatch`, TASK-639 channel) driven over real sockets —
//! the same executor contract the browser `webmcp-runtime-host`
//! speaks. No browser here: the TS node proof pins the executor
//! against a declared stub; THIS test pins the wire against the
//! real Rust sidecar + real `RuntimeService` sessions.
//!
//! Covers: token issue/refusal, the lectura → acción → espera
//! → cancelación recorrido with service receipts, in-flight
//! `runtime.run` cancellation from a second connection, the
//! admitted-method boundary, and the non-loopback Host refusal.
//! The child is always reaped (kill + wait on drop); ports come
//! from the reserved 53628+ range.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

/// Startup budget for the sidecar process: the debug binary is
/// large and the host may be under contention, so this is a
/// harness allowance, not a product latency budget.
const STARTUP_TIMEOUT: Duration = Duration::from_secs(60);

/// Bounded read timeout for each startup probe so a stalled
/// connection can never outlive the startup deadline.
const STARTUP_READ_TIMEOUT: Duration = Duration::from_secs(2);

/// Read timeout for normal sidecar exchanges after startup.
const REQUEST_READ_TIMEOUT: Duration = Duration::from_secs(120);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-628sidecar-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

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

fn free_port() -> u16 {
    for port in 53628..53680 {
        if TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
    panic!("no free loopback port in the reserved 53628+ range");
}

fn write_scene(dir: &Path) {
    let scenes = dir.join("scenes");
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

/// One raw HTTP/1.1 exchange against the sidecar (content-length
/// responses, connection close). Returns (status, parsed body).
fn http(
    port: u16,
    method: &str,
    path: &str,
    host: &str,
    token: Option<&str>,
    body: Option<&Value>,
) -> (u16, Value) {
    http_try(port, method, path, host, token, body).expect("sidecar exchange")
}

fn http_try(
    port: u16,
    method: &str,
    path: &str,
    host: &str,
    token: Option<&str>,
    body: Option<&Value>,
) -> Option<(u16, Value)> {
    http_try_with_timeout(port, method, path, host, token, body, REQUEST_READ_TIMEOUT)
}

fn http_try_with_timeout(
    port: u16,
    method: &str,
    path: &str,
    host: &str,
    token: Option<&str>,
    body: Option<&Value>,
    read_timeout: Duration,
) -> Option<(u16, Value)> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream.set_read_timeout(Some(read_timeout)).unwrap();
    let payload = body.map(|b| b.to_string()).unwrap_or_default();
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nhost: {host}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n",
        payload.len()
    );
    if let Some(token) = token {
        request.push_str(&format!("x-studio-session: {token}\r\n"));
    }
    request.push_str("\r\n");
    request.push_str(&payload);
    stream.write_all(request.as_bytes()).ok()?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw).ok()?;
    let status: u16 = raw.split_whitespace().nth(1)?.parse().ok()?;
    let json_text = raw
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or("");
    let parsed = if json_text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(json_text).unwrap_or(Value::Null)
    };
    Some((status, parsed))
}

fn read_stderr(path: &Path) -> String {
    match std::fs::read_to_string(path) {
        Ok(text) if !text.trim().is_empty() => text,
        Ok(_) => "<empty>".to_string(),
        Err(err) => format!("<unreadable stderr log {}: {err}>", path.display()),
    }
}

fn dispatch(port: u16, token: &str, method: &str, params: Value) -> (u16, Value) {
    http(
        port,
        "POST",
        "/v1/runtime/dispatch",
        &format!("127.0.0.1:{port}"),
        Some(token),
        Some(&json!({ "method": method, "params": params })),
    )
}

#[test]
fn sidecar_runtime_recorrido_and_guards() {
    let tmp = TempDir::new("sidecar");
    let project = tmp.0.join("project");
    let out_dir = tmp.0.join("out");
    std::fs::create_dir_all(&project).unwrap();
    write_scene(&project);
    let port = free_port();

    let stderr_path = tmp.0.join("sidecar.stderr");
    let stderr_file = std::fs::File::create(&stderr_path).expect("create sidecar stderr log");
    let child = Command::new(binary())
        .arg("--project-dir")
        .arg(&project)
        .arg("--allow-game-build")
        .arg("--http-port")
        .arg(port.to_string())
        .arg("--http-out-dir")
        .arg(&out_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .expect("spawn editor-mcp-server sidecar");
    let mut guard = ChildGuard(child);

    let host = format!("127.0.0.1:{port}");
    let deadline = Instant::now() + STARTUP_TIMEOUT;
    let mut last_probe: Option<String> = None;
    let token = loop {
        if let Some(status) = guard.0.try_wait().expect("poll sidecar exit") {
            panic!(
                "sidecar exited before issuing a token ({status}); last HTTP probe: {}; stderr:\n{}",
                last_probe.as_deref().unwrap_or("<none>"),
                read_stderr(&stderr_path)
            );
        }
        let probe = http_try_with_timeout(
            port,
            "GET",
            "/v1/session",
            &host,
            None,
            None,
            STARTUP_READ_TIMEOUT,
        );
        match probe {
            Some((200, body)) => break body["token"].as_str().expect("token issued").to_string(),
            other => {
                last_probe = Some(format!("{other:?}"));
                if Instant::now() >= deadline {
                    panic!(
                        "sidecar never issued a token within {STARTUP_TIMEOUT:?}; last HTTP probe: {}; stderr:\n{}",
                        last_probe.as_deref().unwrap_or("<none>"),
                        read_stderr(&stderr_path)
                    );
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    };

    // No token -> 401, nothing dispatched.
    let (status, _) = http(
        port,
        "POST",
        "/v1/runtime/dispatch",
        &host,
        None,
        Some(&json!({ "method": "runtime.launch", "params": { "path": "scenes/a.scene.json" } })),
    );
    assert_eq!(status, 401, "dispatch without token refused");

    // Non-loopback Host -> 403 (DNS-rebinding guard).
    let (status, _) = http(
        port,
        "POST",
        "/v1/runtime/dispatch",
        "evil.example.com",
        Some(&token),
        Some(&json!({ "method": "runtime.inspect", "params": { "session_id": "x" } })),
    );
    assert_eq!(status, 403, "non-loopback Host refused");

    // Non-session method -> 400, never forwarded to the service.
    let (status, body) = dispatch(port, &token, "runtime.export", json!({}));
    assert_eq!(status, 400, "{body}");
    assert_eq!(body["error"], json!("invalid_input"), "{body}");

    // Recorrido: launch -> inspect -> step -> tape(wait) ->
    // batch -> cancel -> inspect(focus recovered) -> close.
    let (status, body) = dispatch(
        port,
        &token,
        "runtime.launch",
        json!({ "path": "scenes/a.scene.json" }),
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["ok"], json!(true), "{body}");
    let session_id = body["result"]["session_id"]
        .as_str()
        .expect("session id")
        .to_string();
    assert_eq!(body["result"]["revision"], json!(0), "{body}");

    let (_, body) = dispatch(
        port,
        &token,
        "runtime.inspect",
        json!({ "session_id": session_id }),
    );
    assert_eq!(body["result"]["focus_entity"], json!("Player"), "{body}");

    let (_, body) = dispatch(
        port,
        &token,
        "runtime.step",
        json!({ "session_id": session_id, "ticks": 2, "input": { "right": true } }),
    );
    assert_eq!(body["result"]["receipt"]["revision"], json!(1), "{body}");

    let (_, body) = dispatch(
        port,
        &token,
        "runtime.tape",
        json!({
            "session_id": session_id,
            "tape": [{ "right": true }, { "right": true }],
            "wait_for_kind": "input_applied"
        }),
    );
    assert_eq!(body["result"]["event_found"], json!(true), "{body}");
    assert_eq!(body["result"]["timed_out"], json!(false), "{body}");

    let (_, body) = dispatch(
        port,
        &token,
        "runtime.batch",
        json!({
            "session_id": session_id,
            "ops": [{ "method": "runtime.step", "params": { "ticks": 1 } }]
        }),
    );
    assert_eq!(body["result"]["ops_executed"], json!(1), "{body}");
    assert_eq!(body["result"]["cost"]["ticks_executed"], json!(1), "{body}");

    let (_, body) = dispatch(
        port,
        &token,
        "runtime.cancel",
        json!({ "session_id": session_id }),
    );
    assert_eq!(body["result"]["cancel_requested"], json!(true), "{body}");

    let (_, body) = dispatch(
        port,
        &token,
        "runtime.inspect",
        json!({ "session_id": session_id }),
    );
    assert_eq!(body["result"]["focus_entity"], json!("Player"), "{body}");
    assert_eq!(body["result"]["revision"], json!(3), "{body}");
    assert!(
        body["result"]["call_cost"]["ticks_executed"]
            .as_u64()
            .is_some_and(|t| t >= 4),
        "call cost saved: {body}"
    );

    // In-flight cancel: a long run on its own connection stops
    // when a second connection cancels the session.
    let (_, body) = dispatch(
        port,
        &token,
        "runtime.launch",
        json!({ "path": "scenes/a.scene.json" }),
    );
    let run_session = body["result"]["session_id"]
        .as_str()
        .expect("run session")
        .to_string();
    let run_token = token.clone();
    let run_handle = std::thread::spawn(move || {
        dispatch(
            port,
            &run_token,
            "runtime.run",
            json!({ "session_id": run_session, "ticks": 60000 }),
        )
    });
    std::thread::sleep(Duration::from_millis(400));
    let (_, cancel_body) = dispatch(
        port,
        &token,
        "runtime.cancel",
        json!({ "session_id": body["result"]["session_id"] }),
    );
    assert_eq!(
        cancel_body["result"]["cancel_requested"],
        json!(true),
        "{cancel_body}"
    );
    let (_, run_body) = run_handle.join().expect("run thread");
    assert_eq!(run_body["ok"], json!(true), "{run_body}");
    assert_eq!(run_body["result"]["cancelled"], json!(true), "{run_body}");
    assert!(
        run_body["result"]["ticks_executed"]
            .as_u64()
            .is_some_and(|t| t < 60000),
        "run stopped early: {run_body}"
    );

    let (_, body) = dispatch(
        port,
        &token,
        "runtime.close",
        json!({ "session_id": session_id }),
    );
    assert_eq!(body["result"]["closed"], json!(true), "{body}");
    let (_, body) = dispatch(
        port,
        &token,
        "runtime.inspect",
        json!({ "session_id": session_id }),
    );
    assert_eq!(body["ok"], json!(false), "{body}");
    assert_eq!(body["error"]["code"], json!("not_found"), "{body}");
}
