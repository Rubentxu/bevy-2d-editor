//! `editor-sdk-server` — persistent stdio transport for the
//! TypeScript SDK (TASK-194).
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
//!   for the stateful runtime session (launch/step/run/input/inspect/
//!   cancel/export/close), answered with `result` on success or a
//!   structured `error` (`not_found`, `invalid_input`, `store_error` —
//!   the shared service codes) on failure.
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
//!
//! Runtime construction reuses the shared stack only: scenes open
//! through [`SceneService`], spawn through the harness loader, and
//! simulate through `gameplay-runtime` via `HeadlessRunner` — no
//! parallel simulator. A launched scene's entities are converted to
//! a synthetic `SceneAssetDocument` for the loader (the loader's
//! input type); placed Scene Instances inside scenes are not
//! expanded (declared limit, same subset as the generated export).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;

use clap::Parser;
use editor_application::scene_cli;
use editor_application::scene_service::{SceneService, SemanticError};
use editor_model::SceneDocument;
use editor_model::scene_asset::{SceneAssetDocument, SceneAssetEntity, SceneAssetRole};
use examples_bevy_harness::{HeadlessRunner, TickInput};
use serde_json::{json, Map, Value};

/// Hard cap for one `runtime.step` call (bounded synchronous advance).
const MAX_STEP_TICKS: u64 = 100_000;
/// Hard cap for one `runtime.run` call (the cancellable advance).
const MAX_RUN_TICKS: u64 = 100_000_000;

/// Persistent SDK server over stdio for one optional session root.
#[derive(Debug, Parser)]
#[command(name = "editor-sdk-server", version, about, long_about = None)]
struct Cli {
    /// Session project directory (default root for runtime ops).
    #[arg(long)]
    project_dir: Option<PathBuf>,
}

/// One launched runtime session.
struct RuntimeSession {
    runner: HeadlessRunner,
    scene_path: String,
    held: TickInput,
    cancelled: Arc<AtomicBool>,
}

/// Server state shared by the reader thread (cancel flag) only via
/// per-session flags; sessions themselves live on the executor.
struct Server {
    project_dir: Option<PathBuf>,
    sessions: BTreeMap<String, RuntimeSession>,
    next_session: u64,
}

fn err(code: &str, message: String) -> Value {
    json!({ "code": code, "message": message })
}

fn semantic_err(error: SemanticError) -> Value {
    json!({ "code": error.code(), "message": error.message() })
}

fn arg_string(params: &Map<String, Value>, key: &str) -> Result<String, Value> {
    match params.get(key) {
        Some(Value::String(text)) if !text.is_empty() => Ok(text.clone()),
        _ => Err(err(
            "invalid_input",
            format!("argument `{key}` must be a non-empty string"),
        )),
    }
}

fn arg_opt_string(params: &Map<String, Value>, key: &str) -> Option<String> {
    match params.get(key) {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

fn arg_u64(params: &Map<String, Value>, key: &str) -> Result<Option<u64>, Value> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => match n.as_u64() {
            Some(v) => Ok(Some(v)),
            None => Err(err(
                "invalid_input",
                format!("argument `{key}` must be a non-negative integer"),
            )),
        },
        _ => Err(err(
            "invalid_input",
            format!("argument `{key}` must be a non-negative integer"),
        )),
    }
}

fn parse_tick_input(params: &Map<String, Value>) -> Result<TickInput, Value> {
    match params.get("input") {
        None | Some(Value::Null) => Ok(TickInput::NONE),
        Some(value) => {
            let obj = value.as_object().ok_or_else(|| {
                err("invalid_input", "argument `input` must be an object".to_string())
            })?;
            let flag = |key: &str| -> Result<bool, Value> {
                match obj.get(key) {
                    None | Some(Value::Null) => Ok(false),
                    Some(Value::Bool(b)) => Ok(*b),
                    _ => Err(err(
                        "invalid_input",
                        format!("argument `input.{key}` must be a boolean"),
                    )),
                }
            };
            Ok(TickInput {
                left: flag("left")?,
                right: flag("right")?,
                jump: flag("jump")?,
            })
        }
    }
}

impl Server {
    fn project_dir(&self, params: &Map<String, Value>) -> Result<PathBuf, Value> {
        if let Some(dir) = arg_opt_string(params, "project_dir") {
            return Ok(PathBuf::from(dir));
        }
        self.project_dir.clone().ok_or_else(|| {
            err(
                "invalid_input",
                "no project directory: pass `project_dir` or start the server with --project-dir"
                    .to_string(),
            )
        })
    }

    fn open_scene(&self, params: &Map<String, Value>) -> Result<(SceneDocument, PathBuf), Value> {
        let path = arg_string(params, "path")?;
        let project_dir = self.project_dir(params)?;
        let service =
            SceneService::open_project(&project_dir).map_err(|e| semantic_err(e))?;
        let (_info, doc) = service.open(&path).map_err(|e| semantic_err(e))?;
        Ok((doc, project_dir))
    }

    fn session_mut(&mut self, params: &Map<String, Value>) -> Result<&mut RuntimeSession, Value> {
        let id = arg_string(params, "session_id")?;
        self.sessions.get_mut(&id).ok_or_else(|| {
            err("not_found", format!("runtime session not found: {id}"))
        })
    }

    fn snapshot_json(session: &RuntimeSession) -> Value {
        let runner = &session.runner;
        let snapshot = runner.snapshot();
        let entities: Vec<Value> = snapshot
            .entities
            .iter()
            .map(|(name, e)| {
                json!({
                    "name": name,
                    "translation": e.translation,
                    "enemy_direction": e.enemy_direction,
                })
            })
            .collect();
        json!({
            "session_id": "",
            "scene_path": session.scene_path,
            "tick_count": runner.tick_count(),
            "run_id": runner.run_id(),
            "scene_revision": runner.scene_revision(),
            "entities": entities,
        })
    }

    fn snapshot_for(id: &str, session: &RuntimeSession) -> Value {
        let mut out = Self::snapshot_json(session);
        out["session_id"] = json!(id);
        out
    }

    fn runtime_launch(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
        let (doc, _dir) = self.open_scene(params)?;
        let path = arg_string(params, "path")?;
        let entities: Vec<SceneAssetEntity> = doc
            .entities
            .iter()
            .map(|e| SceneAssetEntity {
                local_id: editor_model::ids::SceneAssetLocalId::new(
                    e.id.to_string(),
                ),
                local_path: e.id.to_string(),
                name: e.name.clone(),
                components: e.components.clone(),
                extension_data: Default::default(),
            })
            .collect();
        let entity_count = entities.len();
        let asset = SceneAssetDocument {
            asset_id: doc.scene_id.clone(),
            logical_path: path.clone(),
            role: SceneAssetRole::Level,
            version: 1,
            entities,
            relationships: Vec::new(),
            exposed_properties: Vec::new(),
            metadata: Default::default(),
            layers: Vec::new(),
            extension_data: Default::default(),
        };
        let mut assets = BTreeMap::new();
        assets.insert(path.clone(), asset);
        let runner = HeadlessRunner::new(&assets);
        let session_id = format!("runtime-{}", self.next_session);
        self.next_session += 1;
        let session = RuntimeSession {
            runner,
            scene_path: path,
            held: TickInput::NONE,
            cancelled: Arc::new(AtomicBool::new(false)),
        };
        let snapshot = Self::snapshot_for(&session_id, &session);
        self.sessions.insert(session_id.clone(), session);
        Ok(json!({
            "session_id": session_id,
            "entity_count": entity_count,
            "snapshot": snapshot,
        }))
    }

    fn runtime_step(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
        let ticks = arg_u64(params, "ticks")?.unwrap_or(1);
        if ticks > MAX_STEP_TICKS {
            return Err(err(
                "invalid_input",
                format!("argument `ticks` exceeds the step cap of {MAX_STEP_TICKS}"),
            ));
        }
        let input_given = params.get("input").is_some_and(|v| !v.is_null());
        let id = arg_string(params, "session_id")?;
        let session = self.session_mut(params)?;
        if input_given {
            session.held = parse_tick_input(params)?;
        }
        let held = session.held;
        for _ in 0..ticks {
            session.runner.tick(held);
        }
        Ok(json!({ "snapshot": Self::snapshot_for(&id.clone(), session) }))
    }

    fn runtime_run(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
        let ticks = arg_u64(params, "ticks")?.ok_or_else(|| {
            err("invalid_input", "argument `ticks` is required".to_string())
        })?;
        if ticks > MAX_RUN_TICKS {
            return Err(err(
                "invalid_input",
                format!("argument `ticks` exceeds the run cap of {MAX_RUN_TICKS}"),
            ));
        }
        let input_given = params.get("input").is_some_and(|v| !v.is_null());
        let id = arg_string(params, "session_id")?;
        let session = self.session_mut(params)?;
        if input_given {
            session.held = parse_tick_input(params)?;
        }
        session.cancelled.store(false, Ordering::SeqCst);
        let flag = Arc::clone(&session.cancelled);
        let held = session.held;
        let mut executed: u64 = 0;
        while executed < ticks {
            if flag.load(Ordering::SeqCst) {
                break;
            }
            session.runner.tick(held);
            executed += 1;
        }
        let cancelled = executed < ticks;
        Ok(json!({
            "ticks_requested": ticks,
            "ticks_executed": executed,
            "cancelled": cancelled,
            "snapshot": Self::snapshot_for(&id, session),
        }))
    }

    fn runtime_input(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
        let held = parse_tick_input(params)?;
        let session = self.session_mut(params)?;
        session.held = held;
        Ok(json!({
            "left": held.left,
            "right": held.right,
            "jump": held.jump,
        }))
    }

    fn runtime_inspect(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
        let id = arg_string(params, "session_id")?;
        let session = self.session_mut(params)?;
        Ok(Self::snapshot_for(&id, session))
    }

    fn runtime_cancel(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
        let id = arg_string(params, "session_id")?;
        let session = self.session_mut(params)?;
        session.cancelled.store(true, Ordering::SeqCst);
        Ok(json!({ "session_id": id, "cancel_requested": true }))
    }

    fn runtime_close(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
        let id = arg_string(params, "session_id")?;
        match self.sessions.remove(&id) {
            Some(_) => Ok(json!({ "session_id": id, "closed": true })),
            None => Err(err("not_found", format!("runtime session not found: {id}"))),
        }
    }

    fn runtime_export(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
        let (doc, project_dir) = self.open_scene(params)?;
        let path = arg_string(params, "path")?;
        let output_path = match arg_opt_string(params, "output_path") {
            Some(p) => PathBuf::from(p),
            None => {
                let stem = Path::new(&path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("scene");
                let stem = stem.strip_suffix(".scene").unwrap_or(stem);
                project_dir.join("export").join(format!("{stem}.rs"))
            }
        };
        editor_bevy::schema::__test_only::register_builtins();
        let schemas = editor_bevy::schema::combined_registry();
        let bevy_doc: editor_bevy::SceneDocument = serde_json::from_value(
            serde_json::to_value(&doc).expect("model scene always serializes"),
        )
        .map_err(|e| err("invalid_input", format!("scene is not exportable: {e}")))?;
        let result = editor_bevy::export_rust_source(&bevy_doc, &schemas);
        let warnings: Vec<String> = result
            .warnings
            .iter()
            .map(|w| format!("{w:?}"))
            .collect();
        if let Some(parent) = output_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    err("store_error", format!("cannot create export directory: {e}"))
                })?;
            }
        }
        std::fs::write(&output_path, &result.source).map_err(|e| {
            err("store_error", format!("cannot write export {}: {e}", output_path.display()))
        })?;
        // Verify the artifact: re-read and hash what landed on disk.
        let written = std::fs::read(&output_path).map_err(|e| {
            err("store_error", format!("cannot re-read export {}: {e}", output_path.display()))
        })?;
        use sha2::Digest;
        let sha256 = hex::encode(sha2::Sha256::digest(&written));
        Ok(json!({
            "output_path": output_path.to_string_lossy(),
            "size_bytes": written.len(),
            "sha256": sha256,
            "entity_count": doc.entities.len(),
            "warnings": warnings,
        }))
    }

    fn dispatch_method(&mut self, method: &str, params: &Map<String, Value>) -> Result<Value, Value> {
        match method {
            "ping" => Ok(json!({ "pong": true, "protocol": 1 })),
            "runtime.launch" => self.runtime_launch(params),
            "runtime.step" => self.runtime_step(params),
            "runtime.run" => self.runtime_run(params),
            "runtime.input" => self.runtime_input(params),
            "runtime.inspect" => self.runtime_inspect(params),
            "runtime.cancel" => self.runtime_cancel(params),
            "runtime.close" => self.runtime_close(params),
            "runtime.export" => self.runtime_export(params),
            other => Err(err("invalid_input", format!("unknown method: {other}"))),
        }
    }
}

fn main() {
    let cli = Cli::parse();
    let mut server = Server {
        project_dir: cli.project_dir,
        sessions: BTreeMap::new(),
        next_session: 1,
    };

    // Reader thread: forwards stdin lines to the executor and raises
    // the cancel flag for `runtime.cancel` requests as soon as they
    // arrive (the executor may be inside a long `runtime.run`).
    let cancel_flags: Arc<std::sync::Mutex<BTreeMap<String, Arc<AtomicBool>>>> =
        Arc::new(std::sync::Mutex::new(BTreeMap::new()));
    let (tx, rx) = mpsc::channel::<String>();
    let reader_flags = Arc::clone(&cancel_flags);
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        let reader = BufReader::new(stdin.lock());
        for line in reader.lines() {
            let Ok(line) = line else { break };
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
            if tx.send(line).is_err() {
                break;
            }
        }
    });

    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    for line in rx {
        // Keep the reader's cancel registry in sync with sessions.
        {
            let mut map = cancel_flags.lock().expect("cancel registry lock");
            map.clear();
            for (id, session) in &server.sessions {
                map.insert(id.clone(), Arc::clone(&session.cancelled));
            }
        }
        let response = handle(&mut server, &line);
        let close = is_close_request(&line);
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

fn handle(server: &mut Server, line: &str) -> String {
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
                let result = scene_cli::execute(args);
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
                return json!({ "id": id, "ok": true, "result": { "closed": true } }).to_string();
            }
            match server.dispatch_method(method, &params) {
                Ok(result) => json!({ "id": id, "ok": true, "result": result }).to_string(),
                Err(error) => json!({ "id": id, "ok": false, "error": error }).to_string(),
            }
        }
    }
}
