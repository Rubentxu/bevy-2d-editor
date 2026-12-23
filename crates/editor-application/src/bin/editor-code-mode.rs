//! `editor-code-mode` — isolated composed execution over the MCP
//! tools (TASK-177, proposal A07 "Code Mode").
//!
//! The agent writes one JavaScript program against a small typed
//! SDK (`globalThis.mcp`, injected by a host-side shim) and the
//! program composes many editor operations in a single execution
//! instead of one agent round-trip per MCP tool call. This binary
//! is the host side of that execution:
//!
//! 1. The program file is copied into a fresh, unique sandbox
//!    directory (mode `0700`); the Node child runs with that
//!    directory's `work/` as its cwd.
//! 2. The child environment is scrubbed (`env_clear`): zero host
//!    variables are inherited. The only variables set are
//!    `EDITOR_CODEMODE_SOCKET` (the bridge path, not a secret).
//! 3. `editor-mcp-server` (TASK-176) runs as a trusted host child
//!    rooted at the one authorized `--project-dir`. The program
//!    never talks to it directly: every `mcp.call(...)` crosses a
//!    Unix-socket bridge to this process, which enforces, before
//!    forwarding anything:
//!    - the tool allowlist (`--allow-tool`, repeatable; the
//!      default is the full TASK-176 tool surface);
//!    - path confinement for `path`/`prefix` arguments (absolute
//!      paths and `..` escapes are denied at the bridge; the MCP
//!      store enforces the same rule again underneath);
//!    - the call budget (`--max-calls`): the call that would
//!      exceed it is refused and the program tree is killed.
//! 4. Budgets with teeth: `--timeout-ms` kills the child's whole
//!    process group (SIGKILL to `-pgid`), and `--max-output-bytes`
//!    (per stream) kills it as soon as stdout or stderr passes the
//!    cap. Output is counted and only a bounded tail is retained.
//!
//! Sandbox provider evaluation (2026-12-23, this machine): the
//! OpenSandbox control plane is not installed as a usable provider
//! (`opensandbox`/`opensandbox-server` binaries absent from PATH,
//! no pip module, no Cargo crate in the local registry cache).
//! Offline ingredients do exist — wheels 1.3.1 in the uv cache and
//! the `opensandbox/execd:release-1.3.0` Docker image — but execd
//! is an internal runtime meant to be driven by that absent
//! server, and adopting the stack here would mean a Python +
//! Docker + HTTP control plane driven from a Rust binary under
//! `bld cargo test`, plus a bridge design across the container
//! boundary. That is not usable as a focal, offline provider in
//! this increment, so the minimal honest mechanism above is the
//! shipped provider; adopting OpenSandbox is a separate task.
//! `bwrap` is also present on this host and passed a trivial
//! `--unshare-net` probe, but a conditional provider would make
//! the guarantee machine-dependent, so it is not adopted either.
//!
//! Guarantees, precisely:
//! - REAL: scrubbed child environment (no host secrets), cwd and
//!   program copy confined to the unique sandbox dir, MCP tools
//!   confined to `--project-dir` by the store, allowlist + path
//!   denials enforced host-side before any forwarding, call/
//!   output budgets and timeout kill the whole process group.
//! - NOT_RUN: network isolation. The Node child runs as the same
//!   uid with no network namespace, so it *can* open sockets, and
//!   it can read host files by absolute path. No claim is made.
//!   Same-uid processes are also not kept off the bridge socket
//!   beyond the sandbox dir's `0700` mode and the socket's `0600`.
//!
//! Programs are ES modules (`package.json` type:module is written
//! into the sandbox) using top-level await and the injected
//! `mcp` global:
//!
//! ```js
//! const created = await mcp.sceneCreate({
//!   path: "scenes/main.scene.json", scene_id: "main", name: "Main",
//! });
//! await mcp.sceneSave({
//!   path: "scenes/main.scene.json", document,
//!   expected_revision: created.revision,
//! });
//! const seen = await mcp.inspect({ path: "scenes/main.scene.json" });
//! ```
//!
//! Output contract: exactly one JSON envelope on stdout.
//! `outcome` is one of `completed`, `program_error`, `timeout`,
//! `output_limit`, `call_limit`, `setup_error`; exit codes are
//! 0 (completed, program exit 0), 4 (program_error), 5 (timeout),
//! 6 (output_limit), 7 (call_limit), 8 (setup_error); clap usage
//! errors exit 2. `payload_bytes` counts bridge request+response
//! line bytes between the program and this host process — a byte
//! proxy for caller-side traffic, deliberately not labelled as
//! LLM tokens (no LLM is in this loop). `denied_calls` counts
//! allowlist and path denials; denied calls are never forwarded.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use clap::Parser;
use serde_json::{Value, json};

/// Default wall-clock budget for one program execution.
const DEFAULT_TIMEOUT_MS: u64 = 10_000;
/// Default cap on forwarded MCP calls per execution.
const DEFAULT_MAX_CALLS: u64 = 32;
/// Default per-stream output cap (stdout and stderr separately).
const DEFAULT_MAX_OUTPUT_BYTES: u64 = 65_536;
/// Bytes of program output retained in the envelope tails.
const TAIL_BYTES: usize = 2048;
/// Maximum accepted program file size (1 MiB).
const MAX_PROGRAM_BYTES: u64 = 1024 * 1024;

/// Every TASK-176 MCP tool: the default Code Mode allowlist.
const ALL_TOOLS: [&str; 7] = [
    "discover",
    "describe",
    "inspect",
    "scene.create",
    "scene.get",
    "scene.save",
    "scene.list",
];

/// Isolated composed execution of a JS program against the MCP tools.
#[derive(Debug, Parser)]
#[command(name = "editor-code-mode", version, about, long_about = None)]
struct Cli {
    /// Authorized project directory for the MCP server; all scene
    /// paths resolve inside it.
    #[arg(long)]
    project_dir: PathBuf,
    /// JavaScript program (ES module) to run in the sandbox. It is
    /// copied into the sandbox and executed with Node.
    #[arg(long)]
    program: PathBuf,
    /// Node binary to run the program with (default: first `node`
    /// found on the host PATH, resolved before env scrubbing).
    #[arg(long)]
    node: Option<PathBuf>,
    /// `editor-mcp-server` binary (default: sibling of this binary).
    #[arg(long)]
    mcp_server: Option<PathBuf>,
    /// Tool the program may invoke through the bridge. Repeatable;
    /// when any `--allow-tool` is given it replaces the default
    /// full TASK-176 surface.
    #[arg(long)]
    allow_tool: Vec<String>,
    /// Wall-clock budget in milliseconds; on expiry the child's
    /// whole process group is killed.
    #[arg(long, default_value_t = DEFAULT_TIMEOUT_MS)]
    timeout_ms: u64,
    /// Maximum number of forwarded MCP calls; the call that would
    /// exceed the budget is refused and the program is killed.
    #[arg(long, default_value_t = DEFAULT_MAX_CALLS)]
    max_calls: u64,
    /// Per-stream output cap in bytes (stdout and stderr); passing
    /// it kills the program.
    #[arg(long, default_value_t = DEFAULT_MAX_OUTPUT_BYTES)]
    max_output_bytes: u64,
    /// Parent directory for the unique sandbox dir (default: the
    /// OS temp directory).
    #[arg(long)]
    sandbox_parent: Option<PathBuf>,
}

/// State shared between the supervision loop, the bridge thread
/// and the output pumps.
struct Shared {
    forwarded_calls: AtomicU64,
    denied_calls: AtomicU64,
    payload_bytes: AtomicU64,
    /// Set once the outcome is decided; the bridge stops serving.
    stop: AtomicBool,
    /// Set by the bridge when a call would exceed the budget.
    call_limit_hit: AtomicBool,
    tools_used: Mutex<Vec<String>>,
    deadline: Instant,
}

impl Shared {
    /// Time left before the execution deadline, saturating at 0.
    fn remaining(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }
}

/// Owning guard for the MCP server child: kill + wait on drop, so
/// no server outlives the run even on early error paths.
struct McpChildGuard(Child);

impl Drop for McpChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Minimal synchronous JSON-RPC client for the trusted MCP server,
/// mirroring the wire pattern of the TASK-176 integration test.
struct McpClient {
    _child: McpChildGuard,
    stdin: Option<ChildStdin>,
    lines: mpsc::Receiver<String>,
    next_id: u64,
}

impl McpClient {
    fn spawn(server: &Path, project_dir: &Path) -> Result<Self, String> {
        let mut child = Command::new(server)
            .arg("--project-dir")
            .arg(project_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("spawn {}: {e}", server.display()))?;
        let stdin = child.stdin.take().expect("child stdin");
        let stdout = child.stdout.take().expect("child stdout");
        let (tx, rx) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            let reader = std::io::BufReader::new(stdout);
            use std::io::BufRead;
            for line in reader.lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            _child: McpChildGuard(child),
            stdin: Some(stdin),
            lines: rx,
            next_id: 0,
        })
    }

    fn send(&mut self, value: &Value) -> Result<(), String> {
        let mut line = serde_json::to_string(value).map_err(|e| e.to_string())?;
        line.push('\n');
        let stdin = self.stdin.as_mut().ok_or("mcp stdin closed")?;
        stdin
            .write_all(line.as_bytes())
            .and_then(|()| stdin.flush())
            .map_err(|e| format!("write to mcp server: {e}"))
    }

    /// One request/response round-trip; notifications are skipped.
    fn request(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({
            "jsonrpc": "2.0", "id": id, "method": method, "params": params,
        }))?;
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(format!("timeout waiting for {method} response"));
            }
            let line = self
                .lines
                .recv_timeout(left)
                .map_err(|_| format!("timeout waiting for {method} response"))?;
            let msg: Value =
                serde_json::from_str(&line).map_err(|e| format!("mcp line not JSON: {e}"))?;
            if msg.get("id").and_then(Value::as_u64) == Some(id) {
                if let Some(error) = msg.get("error") {
                    return Err(format!("wire error for {method}: {error}"));
                }
                return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
            }
        }
    }

    /// `tools/call` returning the structured payload, or the tool's
    /// structured `(code, message)` error as `Err`.
    fn call_tool(
        &mut self,
        name: &str,
        arguments: &Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        let result = self
            .request(
                "tools/call",
                json!({ "name": name, "arguments": arguments }),
                timeout,
            )
            .map_err(|e| format!("transport: {e}"))?;
        let structured = result["structuredContent"].clone();
        if result.get("isError").and_then(Value::as_bool) == Some(true) {
            let code = structured["error"]["code"]
                .as_str()
                .unwrap_or("tool_error")
                .to_string();
            let message = structured["error"]["message"]
                .as_str()
                .unwrap_or("tool failed")
                .to_string();
            return Err(format!("{code}: {message}"));
        }
        if structured.is_null() {
            return Err("transport: mcp result carried no structuredContent".to_string());
        }
        Ok(structured)
    }

    /// MCP handshake (`initialize` + `initialized` notification).
    fn handshake(&mut self) -> Result<(), String> {
        self.request(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "editor-code-mode", "version": "0.1.0" }
            }),
            Duration::from_secs(10),
        )?;
        self.send(&json!({
            "jsonrpc": "2.0", "method": "notifications/initialized"
        }))
    }
}

/// JS shim written into the sandbox and injected with
/// `node --import`. It owns the bridge socket and exposes the
/// typed `mcp` global; calls are serialized so bridge responses
/// pair with requests in order. It never writes to stdout/stderr.
const SHIM_SOURCE: &str = r##"
import { connect } from "node:net";

const socketPath = process.env.EDITOR_CODEMODE_SOCKET;
if (!socketPath) {
  throw new Error("codemode shim: EDITOR_CODEMODE_SOCKET is not set");
}
const socket = connect(socketPath);
await new Promise((resolve, reject) => {
  socket.once("connect", resolve);
  socket.once("error", reject);
});
socket.setEncoding("utf8");
socket.unref();

let buffer = "";
const waiters = [];
function failWaiters(error) {
  const failure = JSON.stringify({
    ok: false,
    error: { code: "transport", message: String(error) },
  });
  while (waiters.length > 0) waiters.shift()(failure);
}
socket.on("data", (chunk) => {
  buffer += chunk;
  let index;
  while ((index = buffer.indexOf("\n")) >= 0) {
    const line = buffer.slice(0, index);
    buffer = buffer.slice(index + 1);
    const waiter = waiters.shift();
    if (waiter) waiter(line);
  }
});
socket.on("error", failWaiters);
socket.on("close", () => failWaiters(new Error("bridge socket closed")));

function requestOnce(tool, args) {
  return new Promise((resolve) => {
    // Keep the event loop alive only while a call is in flight;
    // an idle socket must not stop the program from exiting.
    socket.ref();
    waiters.push((line) => {
      socket.unref();
      try {
        resolve(JSON.parse(line));
      } catch {
        resolve({
          ok: false,
          error: { code: "transport", message: "invalid bridge response" },
        });
      }
    });
    socket.write(JSON.stringify({ tool, args }) + "\n");
  });
}

let chain = Promise.resolve();
function call(tool, args = {}) {
  const run = chain.then(async () => {
    const response = await requestOnce(tool, args);
    if (!response.ok) {
      const error = new Error(response.error?.message ?? "bridge error");
      error.code = response.error?.code ?? "transport";
      error.tool = tool;
      throw error;
    }
    return response.result;
  });
  chain = run.catch(() => {});
  return run;
}

globalThis.mcp = {
  call,
  discover: (args = {}) => call("discover", args),
  describe: (id) => call("describe", { id }),
  inspect: (args) => call("inspect", args),
  sceneCreate: (args) => call("scene.create", args),
  sceneSave: (args) => call("scene.save", args),
  sceneGet: (path) => call("scene.get", { path }),
  sceneList: (args = {}) => call("scene.list", args),
};
"##;

/// One prepared sandbox directory tree.
struct Sandbox {
    root: PathBuf,
    work: PathBuf,
    socket: PathBuf,
    shim: PathBuf,
    program: PathBuf,
}

impl Sandbox {
    /// Create the unique sandbox, copy the program in, and write
    /// the shim + `package.json`. The root is mode `0700`.
    fn create(parent: &Path, program: &Path) -> Result<Self, String> {
        let size = std::fs::metadata(program)
            .map_err(|e| format!("cannot stat program {}: {e}", program.display()))?
            .len();
        if size > MAX_PROGRAM_BYTES {
            return Err(format!(
                "program is {size} bytes, over the {MAX_PROGRAM_BYTES} byte limit"
            ));
        }
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = parent.join(format!("editor-codemode-{}-{nanos}", std::process::id()));
        // The bridge socket lives on a short temp path: sun_path
        // caps at ~108 bytes, and a deep sandbox parent (long
        // TMPDIR, CI paths) would overflow it. The sandbox dir
        // keeps the program/cwd confinement; the socket file is
        // chmodded 0600 at bind time.
        let socket_name = format!("ecm-{}-{nanos}.sock", std::process::id());
        let mut socket = std::env::temp_dir().join(&socket_name);
        if socket.to_string_lossy().len() > 100 {
            socket = Path::new("/tmp").join(&socket_name);
        }
        let work = root.join("work");
        std::fs::create_dir_all(&work)
            .map_err(|e| format!("create sandbox {}: {e}", root.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700));
        }
        let program_copy = work.join("program.js");
        std::fs::copy(program, &program_copy)
            .map_err(|e| format!("copy program into sandbox: {e}"))?;
        let shim = work.join("codemode-shim.mjs");
        std::fs::write(&shim, SHIM_SOURCE).map_err(|e| format!("write shim: {e}"))?;
        std::fs::write(work.join("package.json"), "{\"type\":\"module\"}\n")
            .map_err(|e| format!("write package.json: {e}"))?;
        Ok(Self {
            socket,
            root,
            work,
            shim,
            program: program_copy,
        })
    }

    /// Best-effort removal of the socket file and sandbox tree.
    fn cleanup(&self) {
        let _ = std::fs::remove_file(&self.socket);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Bridge-side path confinement: `path`/`prefix` arguments must be
/// relative and free of `..` segments. The MCP store repeats this
/// check underneath; denying here keeps escapes out of the wire.
fn path_violation(args: &serde_json::Map<String, Value>) -> Option<String> {
    for key in ["path", "prefix"] {
        if let Some(Value::String(text)) = args.get(key) {
            let absolute = text.starts_with('/') || text.starts_with('\\');
            let escapes = text.split('/').any(|segment| segment == "..");
            if absolute || escapes {
                return Some(format!("argument `{key}` escapes the project dir: {text}"));
            }
        }
    }
    None
}

/// Serialize one bridge response line and count its bytes.
fn bridge_respond<W: Write>(writer: &mut W, shared: &Shared, value: &Value) -> bool {
    let mut line = match serde_json::to_string(value) {
        Ok(line) => line,
        Err(_) => return false,
    };
    line.push('\n');
    shared
        .payload_bytes
        .fetch_add(line.len() as u64, Ordering::SeqCst);
    writer.write_all(line.as_bytes()).is_ok() && writer.flush().is_ok()
}

/// Handle one bridge request line. Returns false when the bridge
/// should stop serving (socket write failed).
fn bridge_handle<W: Write>(
    line: &str,
    writer: &mut W,
    client: &mut McpClient,
    shared: &Arc<Shared>,
    allowlist: &HashSet<String>,
    max_calls: u64,
) -> bool {
    shared
        .payload_bytes
        .fetch_add(line.len() as u64 + 1, Ordering::SeqCst);
    let request: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(_) => {
            return bridge_respond(
                writer,
                shared,
                &json!({ "ok": false, "error": { "code": "invalid_request",
                    "message": "bridge request is not JSON" } }),
            );
        }
    };
    let tool = request.get("tool").and_then(Value::as_str).unwrap_or("");
    let args = request.get("args").cloned().unwrap_or(Value::Null);
    let error_response = |code: &str, message: String| json!({ "ok": false, "error": { "code": code, "message": message } });
    if !allowlist.contains(tool) {
        shared.denied_calls.fetch_add(1, Ordering::SeqCst);
        return bridge_respond(
            writer,
            shared,
            &error_response(
                "denied",
                format!("tool `{tool}` is not in the Code Mode allowlist"),
            ),
        );
    }
    if let Some(args_map) = args.as_object() {
        if let Some(message) = path_violation(args_map) {
            shared.denied_calls.fetch_add(1, Ordering::SeqCst);
            return bridge_respond(writer, shared, &error_response("denied_path", message));
        }
    }
    if shared.forwarded_calls.load(Ordering::SeqCst) >= max_calls {
        shared.call_limit_hit.store(true, Ordering::SeqCst);
        return bridge_respond(
            writer,
            shared,
            &error_response(
                "call_limit",
                format!("Code Mode call budget of {max_calls} exhausted"),
            ),
        );
    }
    shared.forwarded_calls.fetch_add(1, Ordering::SeqCst);
    {
        let mut used = shared.tools_used.lock().expect("tools_used lock");
        if !used.iter().any(|t| t == tool) {
            used.push(tool.to_string());
        }
    }
    // The MCP server is a trusted local child; give an in-flight
    // call the remaining budget plus a grace tail, never forever.
    let timeout = shared.remaining() + Duration::from_secs(2);
    let response = match client.call_tool(tool, &args, timeout) {
        Ok(result) => json!({ "ok": true, "result": result }),
        Err(failure) => {
            let (code, message) = failure
                .split_once(": ")
                .unwrap_or(("tool_error", failure.as_str()));
            error_response(code, message.to_string())
        }
    };
    bridge_respond(writer, shared, &response)
}

/// Bridge thread body: accept the shim's one connection and serve
/// request lines until EOF or `stop`. Reads use a short timeout so
/// the thread observes `stop` promptly and can be joined.
fn bridge_serve(
    listener: UnixListener,
    mut client: McpClient,
    shared: Arc<Shared>,
    allowlist: HashSet<String>,
    max_calls: u64,
) {
    let _ = listener.set_nonblocking(true);
    let mut stream = loop {
        if shared.stop.load(Ordering::SeqCst) {
            return;
        }
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => return,
        }
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => {
                buffer.extend_from_slice(&chunk[..n]);
                while let Some(pos) = buffer.iter().position(|b| *b == b'\n') {
                    let line_bytes: Vec<u8> = buffer.drain(..=pos).collect();
                    let line = String::from_utf8_lossy(&line_bytes);
                    let line = line.trim_end_matches(['\n', '\r']);
                    if line.is_empty() {
                        continue;
                    }
                    if !bridge_handle(
                        line,
                        &mut writer,
                        &mut client,
                        &shared,
                        &allowlist,
                        max_calls,
                    ) {
                        return;
                    }
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) =>
            {
                if shared.stop.load(Ordering::SeqCst) {
                    return;
                }
            }
            Err(_) => return,
        }
    }
}

/// Pump one program stream: count every byte, retain only the
/// bounded tail, and signal EOF on `done` so the supervisor can
/// wait (briefly) for the counters to settle after the child dies.
fn pump_stream<R: Read>(
    mut source: R,
    counter: Arc<AtomicU64>,
    tail: Arc<Mutex<Vec<u8>>>,
    done: mpsc::Sender<()>,
) {
    let mut chunk = [0u8; 8192];
    loop {
        match source.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                counter.fetch_add(n as u64, Ordering::SeqCst);
                let mut tail = tail.lock().expect("tail lock");
                tail.extend_from_slice(&chunk[..n]);
                if tail.len() > TAIL_BYTES {
                    let excess = tail.len() - TAIL_BYTES;
                    tail.drain(..excess);
                }
            }
            Err(_) => break,
        }
    }
    let _ = done.send(());
}

/// Kill the child's whole process group (SIGKILL to `-pgid`), then
/// the child itself as a fallback. The child was spawned with
/// `process_group(0)`, so its pgid equals its pid.
fn kill_tree(child: &mut Child) {
    #[cfg(unix)]
    {
        let pid = child.id() as i32;
        if pid > 1 {
            // SAFETY: pid/pgid are positive and owned by the child
            // we just spawned; kill() on a dead pgid only errors.
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
        }
    }
    let _ = child.kill();
}

/// Resolve the Node binary host-side (before any env scrubbing):
/// explicit `--node`, else the first `node` on PATH, else the
/// literal name (spawn will then fail as a setup error).
fn resolve_node(explicit: &Option<PathBuf>) -> PathBuf {
    if let Some(path) = explicit {
        return path.clone();
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join("node");
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    PathBuf::from("node")
}

/// Resolve the MCP server binary: explicit `--mcp-server`, else
/// the sibling of this binary (the cargo layout TASK-176 uses).
fn resolve_mcp_server(explicit: &Option<PathBuf>) -> PathBuf {
    if let Some(path) = explicit {
        return path.clone();
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("editor-mcp-server");
            if sibling.exists() {
                return sibling;
            }
        }
    }
    PathBuf::from("editor-mcp-server")
}

/// Build the result envelope printed on stdout.
#[allow(clippy::too_many_arguments)]
fn envelope(
    outcome: &str,
    exit_code: Option<i32>,
    duration_ms: u128,
    program_pid: Option<u32>,
    shared: &Shared,
    stdout_bytes: u64,
    stderr_bytes: u64,
    stdout_tail: &[u8],
    stderr_tail: &[u8],
    allowlist: &HashSet<String>,
    cli: &Cli,
    error: Option<String>,
) -> Value {
    let mut sorted_allowlist: Vec<&String> = allowlist.iter().collect();
    sorted_allowlist.sort();
    let mut out = json!({
        "ok": outcome == "completed" && exit_code == Some(0),
        "outcome": outcome,
        "exit_code": exit_code,
        "duration_ms": duration_ms,
        "program_pid": program_pid,
        "mcp_calls": shared.forwarded_calls.load(Ordering::SeqCst),
        "denied_calls": shared.denied_calls.load(Ordering::SeqCst),
        "payload_bytes": shared.payload_bytes.load(Ordering::SeqCst),
        "stdout_bytes": stdout_bytes,
        "stderr_bytes": stderr_bytes,
        "stdout_tail": String::from_utf8_lossy(stdout_tail),
        "stderr_tail": String::from_utf8_lossy(stderr_tail),
        "stdout_truncated": stdout_bytes as usize > stdout_tail.len(),
        "tools_used": shared.tools_used.lock().expect("tools_used lock").clone(),
        "allowlist": sorted_allowlist,
        "limits": {
            "timeout_ms": cli.timeout_ms,
            "max_calls": cli.max_calls,
            "max_output_bytes": cli.max_output_bytes,
        },
    });
    if let Some(error) = error {
        out["error"] = json!(error);
    }
    out
}

/// Process exit code per outcome (documented in the module header).
fn exit_code_for(outcome: &str) -> u8 {
    match outcome {
        "completed" => 0,
        "program_error" => 4,
        "timeout" => 5,
        "output_limit" => 6,
        "call_limit" => 7,
        _ => 8,
    }
}

/// Run one composed program under the Code Mode budgets and
/// return the envelope value plus the process exit code.
fn run(cli: Cli) -> (Value, u8) {
    let allowlist: HashSet<String> = if cli.allow_tool.is_empty() {
        ALL_TOOLS.iter().map(|t| t.to_string()).collect()
    } else {
        cli.allow_tool.iter().cloned().collect()
    };
    let empty_shared_hint = Shared {
        forwarded_calls: AtomicU64::new(0),
        denied_calls: AtomicU64::new(0),
        payload_bytes: AtomicU64::new(0),
        stop: AtomicBool::new(false),
        call_limit_hit: AtomicBool::new(false),
        tools_used: Mutex::new(Vec::new()),
        deadline: Instant::now() + Duration::from_millis(cli.timeout_ms),
    };
    // Setup phase: every failure here is a `setup_error` envelope
    // with zeroed counters (nothing was forwarded or executed).
    let setup = (|| -> Result<(Sandbox, UnixListener, PathBuf), String> {
        std::fs::create_dir_all(&cli.project_dir)
            .map_err(|e| format!("create project dir: {e}"))?;
        let project_dir = std::fs::canonicalize(&cli.project_dir)
            .map_err(|e| format!("canonicalize project dir: {e}"))?;
        let parent = match &cli.sandbox_parent {
            Some(parent) => parent.clone(),
            None => std::env::temp_dir(),
        };
        std::fs::create_dir_all(&parent).map_err(|e| format!("create sandbox parent: {e}"))?;
        let sandbox = Sandbox::create(&parent, &cli.program)?;
        let listener = match UnixListener::bind(&sandbox.socket) {
            Ok(listener) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(
                        &sandbox.socket,
                        std::fs::Permissions::from_mode(0o600),
                    );
                }
                listener
            }
            Err(e) => {
                sandbox.cleanup();
                return Err(format!(
                    "bind bridge socket {}: {e}",
                    sandbox.socket.display()
                ));
            }
        };
        Ok((sandbox, listener, project_dir))
    })();
    let (sandbox, listener, project_dir) = match setup {
        Ok(setup) => setup,
        Err(message) => {
            let env = envelope(
                "setup_error",
                None,
                0,
                None,
                &empty_shared_hint,
                0,
                0,
                &[],
                &[],
                &allowlist,
                &cli,
                Some(message),
            );
            return (env, exit_code_for("setup_error"));
        }
    };

    let finish = |shared: &Shared,
                  outcome: &str,
                  code: Option<i32>,
                  duration_ms: u128,
                  pid: Option<u32>,
                  out_bytes: u64,
                  err_bytes: u64,
                  out_tail: &[u8],
                  err_tail: &[u8],
                  error: Option<String>|
     -> (Value, u8) {
        let env = envelope(
            outcome,
            code,
            duration_ms,
            pid,
            shared,
            out_bytes,
            err_bytes,
            out_tail,
            err_tail,
            &allowlist,
            &cli,
            error,
        );
        (env, exit_code_for(outcome))
    };

    // Trusted MCP server + handshake, still before any program runs.
    let mcp_server = resolve_mcp_server(&cli.mcp_server);
    let mut client = match McpClient::spawn(&mcp_server, &project_dir) {
        Ok(client) => client,
        Err(message) => {
            let result = finish(
                &empty_shared_hint,
                "setup_error",
                None,
                0,
                None,
                0,
                0,
                &[],
                &[],
                Some(message),
            );
            sandbox.cleanup();
            return result;
        }
    };
    if let Err(message) = client.handshake() {
        let result = finish(
            &empty_shared_hint,
            "setup_error",
            None,
            0,
            None,
            0,
            0,
            &[],
            &[],
            Some(message),
        );
        sandbox.cleanup();
        return result;
    }

    let shared = Arc::new(Shared {
        forwarded_calls: AtomicU64::new(0),
        denied_calls: AtomicU64::new(0),
        payload_bytes: AtomicU64::new(0),
        stop: AtomicBool::new(false),
        call_limit_hit: AtomicBool::new(false),
        tools_used: Mutex::new(Vec::new()),
        deadline: Instant::now() + Duration::from_millis(cli.timeout_ms),
    });
    let bridge = {
        let shared = Arc::clone(&shared);
        let bridge_allowlist = allowlist.clone();
        let max_calls = cli.max_calls;
        std::thread::spawn(move || {
            bridge_serve(listener, client, shared, bridge_allowlist, max_calls)
        })
    };

    // The program child: scrubbed environment, sandbox cwd, own
    // process group so timeouts take the whole tree down.
    let node = resolve_node(&cli.node);
    let shim_url = format!(
        "file://{}",
        sandbox
            .shim
            .display()
            .to_string()
            .replace(' ', "%20")
            .replace('#', "%23")
            .replace('?', "%3F")
    );
    let started = Instant::now();
    let mut child = match Command::new(&node)
        .arg("--import")
        .arg(&shim_url)
        .arg("--max-old-space-size=256")
        .arg(&sandbox.program)
        .current_dir(&sandbox.work)
        .env_clear()
        .env("EDITOR_CODEMODE_SOCKET", sandbox.socket.as_os_str())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            shared.stop.store(true, Ordering::SeqCst);
            let _ = bridge.join();
            let message = format!("spawn {}: {error}", node.display());
            let result = finish(
                &shared,
                "setup_error",
                None,
                started.elapsed().as_millis(),
                None,
                0,
                0,
                &[],
                &[],
                Some(message),
            );
            sandbox.cleanup();
            return result;
        }
    };
    let program_pid = child.id();
    let stdout_counter = Arc::new(AtomicU64::new(0));
    let stderr_counter = Arc::new(AtomicU64::new(0));
    let stdout_tail = Arc::new(Mutex::new(Vec::new()));
    let stderr_tail = Arc::new(Mutex::new(Vec::new()));
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let mut pump_handles = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        let counter = Arc::clone(&stdout_counter);
        let tail = Arc::clone(&stdout_tail);
        let done = done_tx.clone();
        pump_handles.push(std::thread::spawn(move || {
            pump_stream(stdout, counter, tail, done);
        }));
    }
    if let Some(stderr) = child.stderr.take() {
        let counter = Arc::clone(&stderr_counter);
        let tail = Arc::clone(&stderr_tail);
        let done = done_tx.clone();
        pump_handles.push(std::thread::spawn(move || {
            pump_stream(stderr, counter, tail, done);
        }));
    }
    drop(done_tx);
    let started = Instant::now();

    // Supervision loop: the child's own exit wins; otherwise the
    // first budget to trip kills the whole process group.
    let mut kill_reason: Option<&'static str> = None;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {
                let reason = if Instant::now() >= shared.deadline {
                    Some("timeout")
                } else if stdout_counter.load(Ordering::SeqCst) > cli.max_output_bytes
                    || stderr_counter.load(Ordering::SeqCst) > cli.max_output_bytes
                {
                    Some("output_limit")
                } else if shared.call_limit_hit.load(Ordering::SeqCst) {
                    Some("call_limit")
                } else {
                    None
                };
                if let Some(reason) = reason {
                    kill_reason = Some(reason);
                    kill_tree(&mut child);
                    match child.wait() {
                        Ok(status) => break Ok(status),
                        Err(error) => break Err(error),
                    }
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => break Err(error),
        }
    };
    let duration_ms = started.elapsed().as_millis();

    // Let the pumps drain what is already in the pipes (bounded),
    // so byte counters and tails reflect the whole run.
    let pumps = pump_handles.len();
    let drain_deadline = Instant::now() + Duration::from_millis(250);
    let mut drained = 0;
    while drained < pumps && Instant::now() < drain_deadline {
        match done_rx.recv_timeout(Duration::from_millis(25)) {
            Ok(()) => drained += 1,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    // Post-exit flag precedence: a budget tripped by the run is
    // reported even if the program managed to exit 0 first.
    let stdout_bytes = stdout_counter.load(Ordering::SeqCst);
    let stderr_bytes = stderr_counter.load(Ordering::SeqCst);
    let (outcome, exit_code, error) = match (&status, kill_reason) {
        (_, Some("timeout")) => (
            "timeout",
            None,
            Some(format!(
                "program exceeded the {}ms timeout; process group killed",
                cli.timeout_ms
            )),
        ),
        (_, Some("output_limit")) => (
            "output_limit",
            None,
            Some(
                "program output exceeded the per-stream byte cap; process group killed".to_string(),
            ),
        ),
        (_, Some("call_limit")) => (
            "call_limit",
            None,
            Some(format!(
                "program exceeded the {}-call budget; process group killed",
                cli.max_calls
            )),
        ),
        (_, Some(_)) => (
            "program_error",
            None,
            Some("program killed by budget enforcement".to_string()),
        ),
        (Ok(_), None)
            if stdout_bytes > cli.max_output_bytes || stderr_bytes > cli.max_output_bytes =>
        {
            (
                "output_limit",
                None,
                Some("program output exceeded the per-stream byte cap".to_string()),
            )
        }
        (Ok(_), None) if shared.call_limit_hit.load(Ordering::SeqCst) => (
            "call_limit",
            None,
            Some(format!(
                "program exceeded the {}-call budget",
                cli.max_calls
            )),
        ),
        (Ok(status), None) if status.success() => ("completed", status.code(), None),
        (Ok(status), None) => (
            "program_error",
            status.code(),
            Some(format!("program exited with status {status}")),
        ),
        (Err(error), _) => (
            "program_error",
            None,
            Some(format!("failed to wait for program child: {error}")),
        ),
    };

    shared.stop.store(true, Ordering::SeqCst);
    let _ = bridge.join();
    // Pump threads are detached beyond the drain window; they end
    // at pipe EOF and never outlive this process meaningfully.

    let result = finish(
        &shared,
        outcome,
        exit_code,
        duration_ms,
        Some(program_pid),
        stdout_bytes,
        stderr_bytes,
        &stdout_tail.lock().expect("tail lock"),
        &stderr_tail.lock().expect("tail lock"),
        error,
    );
    sandbox.cleanup();
    result
}

fn main() -> ExitCode {
    let (envelope, code) = run(Cli::parse());
    println!(
        "{}",
        serde_json::to_string(&envelope).expect("envelope always serializes")
    );
    ExitCode::from(code)
}
