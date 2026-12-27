//! `editor-sdk-server` — persistent stdio transport for the
//! TypeScript SDK (TASK-194), a thin transport over the extracted
//! [`editor_bevy::runtime_service::RuntimeService`] (TASK-627):
//! the session service (launch/step/run/tape/input/pause/
//! step_once/inspect/events/diagnose/receipts/cancel/close/export
//! and the playtest methods) lives in the library, so Rust hosts
//! call the identical dispatch in-process and this binary only
//! owns stdin/stdout framing.
//!
//! One long-lived process speaks newline-delimited JSON on
//! stdin/stdout (the same framing discipline as `editor-mcp-server`:
//! one JSON object per line, nothing else on stdout). Two request
//! shapes share the wire:
//!
//! - CLI parity: `{"id": n, "args": ["entity-create", ...]}` executes
//!   exactly one `editor-scene-cli` invocation in-process through
//!   [`editor_application::scene_cli::execute`] and answers
//!   `{"id": n, "ok": true, "exit_code": ..., "stdout": ..., "stderr": ...}` —
//!   the same streams/exit codes the short transport's spawned binary
//!   produces, so the existing SDK client works unchanged.
//! - Method calls: `{"id": n, "method": "runtime.launch", "params": {...}}`
//!   for the stateful runtime session, answered with `result` on
//!   success or a structured `error` (`not_found`, `invalid_input`,
//!   `revision_conflict`, `store_error`) on failure. See
//!   `runtime_service` for the method contracts, including the
//!   TASK-627 receipt/idempotency/revision guards, the bounded
//!   `runtime.tape`, and pause/step_once.
//!
//! Concurrency: a reader thread owns stdin and forwards lines to the
//! executor; it also spots `runtime.cancel` requests and sets the
//! session's cancel flag immediately, so a long `runtime.run` stops
//! between ticks even though its response is still pending. The
//! executor is otherwise sequential: one request at a time.
//!
//! Lifecycle: EOF on stdin or a `session.close` request ends the
//! process with exit 0. `--project-dir` optionally fixes the session
//! root; per-request `--project-dir` args (CLI parity) and runtime
//! `project_dir` params fall back to it when present.

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::collections::BTreeMap;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, mpsc};

    use clap::Parser;
    use editor_application::scene_cli;
    use editor_bevy::operation_log::ProcessorApply;
    use editor_bevy::runtime_service::{RuntimeService, error_value as err};
    use serde_json::{Value, json};

    /// TASK-330: canonical payload caps shared with the MCP
    /// server (`editor_model::limits`): 1 MiB documents, 8 MiB
    /// replays.
    const MAX_DOCUMENT_BYTES: usize = editor_model::MAX_DOCUMENT_BYTES;
    const MAX_REPLAY_BYTES: usize = editor_model::MAX_REPLAY_BYTES;
    /// Reader-line ceiling in bytes (TASK-330): one request line
    /// can legitimately carry BOTH a max-size replay string AND
    /// a max-size document object (`playtest.propose_correction`),
    /// so the line cap is their sum plus envelope/JSON-escaping
    /// slack — a coarse anti-runaway bound, never a substitute
    /// for the per-operation caps in the service.
    const MAX_LINE_BYTES: usize = MAX_REPLAY_BYTES + MAX_DOCUMENT_BYTES + 64 * 1024;

    /// Persistent SDK server over stdio for one optional session root.
    #[derive(Debug, Parser)]
    #[command(name = "editor-sdk-server", version, about, long_about = None)]
    struct Cli {
        /// Session project directory (default root for runtime ops).
        #[arg(long)]
        project_dir: Option<PathBuf>,
    }

    /// One unit of reader-thread output (TASK-330): a normal
    /// request line, or a line that exceeded
    /// [`MAX_LINE_BYTES`] and was discarded up to its newline.
    /// The executor answers the oversized case with the shared
    /// `invalid_input` shape so clients never wait in vain.
    enum ReaderMessage {
        Line(String),
        OversizedLine,
    }

    pub fn main() {
        let cli = Cli::parse();
        let mut service = RuntimeService::new(cli.project_dir);

        // Reader thread: forwards stdin lines to the executor and raises
        // the cancel flag for `runtime.cancel` requests as soon as they
        // arrive (the executor may be inside a long `runtime.run`).
        let cancel_flags: Arc<Mutex<BTreeMap<String, Arc<AtomicBool>>>> =
            Arc::new(Mutex::new(BTreeMap::new()));
        let (tx, rx) = mpsc::channel::<ReaderMessage>();
        let reader_flags = Arc::clone(&cancel_flags);
        std::thread::spawn(move || {
            let stdin = std::io::stdin();
            let mut reader = BufReader::new(stdin.lock());
            loop {
                // TASK-330: bounded read — at most the line cap
                // plus its newline and one probe byte, so an
                // over-long line never materializes unbounded in
                // memory. `read_line` keeps the trailing newline
                // (the JSON parser tolerates it downstream).
                let mut line = String::new();
                let read = reader
                    .by_ref()
                    .take((MAX_LINE_BYTES + 2) as u64)
                    .read_line(&mut line);
                match read {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                let content_len = line.strip_suffix('\n').unwrap_or(&line).len();
                if content_len > MAX_LINE_BYTES {
                    // Discard the remainder of the oversized line
                    // (in bounded chunks) so the NEXT request
                    // starts at a clean line boundary, then let
                    // the executor answer `invalid_input`.
                    if !line.ends_with('\n') {
                        let mut sink = Vec::new();
                        loop {
                            sink.clear();
                            match reader.by_ref().take(8192).read_until(b'\n', &mut sink) {
                                Ok(0) | Err(_) => break,
                                Ok(_) if sink.ends_with(b"\n") => break,
                                Ok(_) => {}
                            }
                        }
                    }
                    if tx.send(ReaderMessage::OversizedLine).is_err() {
                        break;
                    }
                    continue;
                }
                if let Ok(value) = serde_json::from_str::<Value>(&line) {
                    if value.get("method").and_then(Value::as_str) == Some("runtime.cancel") {
                        if let Some(id) = value
                            .get("params")
                            .and_then(|p| p.get("session_id"))
                            .and_then(Value::as_str)
                        {
                            if let Ok(map) = reader_flags.lock() {
                                if let Some(flag) = map.get(id) {
                                    flag.store(true, Ordering::SeqCst);
                                }
                            }
                        }
                    }
                }
                if tx.send(ReaderMessage::Line(line)).is_err() {
                    break;
                }
            }
        });

        let stdout = std::io::stdout();
        let mut out = std::io::BufWriter::new(stdout.lock());
        for message in rx {
            // Keep the reader's cancel registry in sync with sessions.
            {
                let mut map = cancel_flags.lock().expect("cancel registry lock");
                map.clear();
                for (id, flag) in service.cancel_flags() {
                    map.insert(id, flag);
                }
            }
            let (response, close) = match message {
                ReaderMessage::OversizedLine => (
                    json!({
                        "id": Value::Null,
                        "ok": false,
                        "error": err(
                            "invalid_input",
                            format!("request line exceeds the {MAX_LINE_BYTES} byte limit"),
                        ),
                    })
                    .to_string(),
                    false,
                ),
                ReaderMessage::Line(line) => {
                    let close = is_close_request(&line);
                    (handle(&mut service, &line), close)
                }
            };
            let _ = writeln!(out, "{response}");
            let _ = out.flush();
            if close {
                break;
            }
        }
    }

    fn is_close_request(line: &str) -> bool {
        match serde_json::from_str::<Value>(line) {
            Ok(v) => v.get("method").and_then(Value::as_str) == Some("session.close"),
            Err(_) => false,
        }
    }

    fn handle(service: &mut RuntimeService, line: &str) -> String {
        match serde_json::from_str::<Value>(line) {
            Err(error) => json!({
                "id": Value::Null,
                "ok": false,
                "error": err("invalid_input", format!("request line is not JSON: {error}")),
            })
            .to_string(),
            Ok(request) => {
                let id = request.get("id").cloned().unwrap_or(Value::Null);
                if let Some(args_value) = request.get("args") {
                    let args: Vec<String> = match args_value.as_array() {
                        Some(items) => items
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect(),
                        None => Vec::new(),
                    };
                    if args.len() != args_value.as_array().map(Vec::len).unwrap_or(0) {
                        return json!({
                        "id": id,
                        "ok": false,
                        "error": err("invalid_input", "argument `args` must be an array of strings".to_string()),
                    })
                    .to_string();
                    }
                    let result = scene_cli::execute(args, ProcessorApply);
                    return json!({
                        "id": id,
                        "ok": true,
                        "exit_code": result.exit_code,
                        "stdout": result.stdout,
                        "stderr": result.stderr,
                    })
                    .to_string();
                }
                let method = request.get("method").and_then(Value::as_str).unwrap_or("");
                let params = request
                    .get("params")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                if method == "session.close" {
                    return json!({ "id": id, "ok": true, "result": { "closed": true } })
                        .to_string();
                }
                match service.dispatch_method(method, &params) {
                    Ok(result) => json!({ "id": id, "ok": true, "result": result }).to_string(),
                    Err(error) => json!({ "id": id, "ok": false, "error": error }).to_string(),
                }
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    imp::main();
}

#[cfg(target_arch = "wasm32")]
fn main() {}
