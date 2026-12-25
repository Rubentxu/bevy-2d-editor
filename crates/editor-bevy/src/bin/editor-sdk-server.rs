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
//! - Causal evidence (TASK-197): `runtime.events` (bounded
//!   incremental queries over the session's TASK-178 event log:
//!   tick range / entity / kind filters, offset+limit pagination
//!   with a `next_offset` cursor), `runtime.diagnose_jump`
//!   (stage diagnosis with per-stage provenance),
//!   `runtime.receipt` (evidence bound to scene revision +
//!   executable artefact + runtime environment + hashed inputs)
//!   and `runtime.verify_receipt` (stale-evidence rejection). No
//!   second event system: queries reuse the harness
//!   `query_event_log` over the very log `HeadlessRunner` records;
//!   the entity-name key is the same one the TASK-181 testing
//!   lens projects assertable entities by. Provenance is labelled
//!   per event/stage: applied inputs and snapshots are
//!   `observed`; diff-derived events are `inferred`.
//! - Playtest (TASK-254/TASK-267): `playtest.verify` (playback
//!   over the reference Lab world, or over the world built from
//!   an optional `document` scene object — user projects;
//!   divergence is a result carrying the first divergent tick +
//!   report, a foreign fingerprint is a typed `world_mismatch`
//!   error), `playtest.inspect` (recorded-side tick inspection,
//!   plus document playback outcome when `document` is given)
//!   and `playtest.propose_correction` (stages — never applies —
//!   a PendingChangeSet correcting a document translation drift).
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

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::collections::BTreeMap;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;

    use clap::Parser;
    use editor_application::playtest::{
        EntityIdHint, PlaytestError, ProposeCorrectionError, default_window_radius,
        inspect_replay_document_text, inspect_replay_text, propose_correction_with_service,
        verify_replay_document_text, verify_replay_text,
    };
    use editor_application::scene_cli;
    use editor_application::scene_service::{SceneService, SemanticError, parse_scene_document};
    use editor_bevy::adapter_impls::playtest_app::BevyDocumentPlayback;
    use editor_bevy::operation_log::ProcessorApply;
    use editor_model::SceneDocument;
    use editor_model::ids::StableId;
    use editor_model::revision::revision_of_bytes;
    use editor_model::scene_asset::{SceneAssetDocument, SceneAssetEntity, SceneAssetRole};
    use examples_bevy_harness::{
        CausalEvent, EventKind, EventKindFilter, EventQuery, HeadlessOptions, HeadlessRunner,
        RUNTIME_PROTOCOL_VERSION, RUNTIME_STACK_VERSION, ReceiptOutcome, ReceiptTolerances,
        TickInput, ValidationReceipt, current_artefact_id, inputs_hash,
    };
    use serde_json::{Map, Value, json};

    /// TASK-330: canonical payload caps shared with the MCP
    /// server (`editor_model::limits`): 1 MiB documents, 8 MiB
    /// replays. The fine per-operation checks below reject with
    /// the MCP's exact `invalid_input` messages.
    const MAX_DOCUMENT_BYTES: usize = editor_model::MAX_DOCUMENT_BYTES;
    const MAX_REPLAY_BYTES: usize = editor_model::MAX_REPLAY_BYTES;
    /// Reader-line ceiling in bytes (TASK-330): one request line
    /// can legitimately carry BOTH a max-size replay string AND
    /// a max-size document object (`playtest.propose_correction`),
    /// so the line cap is their sum plus envelope/JSON-escaping
    /// slack — a coarse anti-runaway bound, never a substitute
    /// for the per-operation caps above. A max replay (8 MiB)
    /// alone therefore still passes the reader and is rejected
    /// by the fine replay check with the canonical message.
    const MAX_LINE_BYTES: usize = MAX_REPLAY_BYTES + MAX_DOCUMENT_BYTES + 64 * 1024;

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
        /// This process's one session ChangeSet service (TASK-288):
        /// `playtest.propose_correction` stages into its book instead of
        /// a per-call throwaway.
        change_sets: Arc<editor_application::ChangeSetService>,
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
                    err(
                        "invalid_input",
                        "argument `input` must be an object".to_string(),
                    )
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

        fn open_scene(
            &self,
            params: &Map<String, Value>,
        ) -> Result<(SceneDocument, PathBuf), Value> {
            let path = arg_string(params, "path")?;
            let project_dir = self.project_dir(params)?;
            let service = SceneService::open_project(&project_dir).map_err(|e| semantic_err(e))?;
            let (_info, doc) = service.open(&path).map_err(|e| semantic_err(e))?;
            Ok((doc, project_dir))
        }

        fn session_mut(
            &mut self,
            params: &Map<String, Value>,
        ) -> Result<&mut RuntimeSession, Value> {
            let id = arg_string(params, "session_id")?;
            self.sessions
                .get_mut(&id)
                .ok_or_else(|| err("not_found", format!("runtime session not found: {id}")))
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
            let metrics = runner.metrics();
            // TASK-203: product match state (score/outcome) from the
            // shared runtime, additive fields — positions-only snapshot
            // consumers are unaffected.
            let match_state = runner.match_state();
            json!({
                "session_id": "",
                "scene_path": session.scene_path,
                "tick_count": runner.tick_count(),
                "score": match_state.score,
                "total_pickups": match_state.total_pickups,
                "match_outcome": match_state.outcome.as_str(),
                "outcome_tick": match_state.outcome_tick,
                "run_id": runner.run_id(),
                "scene_revision": runner.scene_revision(),
                // TASK-197: snapshot states are observed directly;
                // the causal events derived from their diffs are
                // inferred and labelled as such by runtime.events.
                "snapshot_provenance": "observed",
                "artefact_id": current_artefact_id(),
                "runtime_version": RUNTIME_STACK_VERSION,
                "protocol_version": RUNTIME_PROTOCOL_VERSION,
                "inputs_hash": inputs_hash(runner.inputs()),
                "tick_dt_secs": runner.tick_dt().as_secs_f32(),
                "total_events": metrics.total_events,
                "events_truncated": metrics.truncated,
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
                    local_id: editor_model::ids::SceneAssetLocalId::new(e.id.to_string()),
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
            // TASK-197: `jump_enabled=false` launches the shared stack
            // without the jump system — the supported way to provoke a
            // failed jump (input applied, no impulse) and diagnose it
            // through runtime.diagnose_jump. Default stays enabled.
            let jump_enabled = match params.get("jump_enabled") {
                None | Some(Value::Null) => true,
                Some(Value::Bool(b)) => *b,
                Some(_) => {
                    return Err(err(
                        "invalid_input",
                        "argument `jump_enabled` must be a boolean".to_string(),
                    ));
                }
            };
            let runner = HeadlessRunner::with_options(
                &assets,
                HeadlessOptions {
                    jump_enabled,
                    ..HeadlessOptions::default()
                },
            );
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
            let ticks = arg_u64(params, "ticks")?
                .ok_or_else(|| err("invalid_input", "argument `ticks` is required".to_string()))?;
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

        /// TASK-197: bounded incremental query over the session's
        /// recorded causal log. Filters: `entity` (stable Name — the
        /// key the TASK-181 testing lens projects by), `kind` (stable
        /// kind name), `tick_from`/`tick_to` (inclusive). Pagination:
        /// `offset` + `limit` (default/clamped by the harness query),
        /// with `next_offset` as continuation cursor (`null` at end).
        /// Every event carries provenance: `input_applied` is
        /// `observed`; all diff-derived kinds are `inferred`.
        fn runtime_events(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
            let id = arg_string(params, "session_id")?;
            let kind = match arg_opt_string(params, "kind") {
                Some(name) => Some(EventKindFilter::parse(&name).ok_or_else(|| {
                    err(
                        "invalid_input",
                        format!("argument `kind` is not a known event kind: {name}"),
                    )
                })?),
                None => None,
            };
            let offset = arg_u64(params, "offset")?.unwrap_or(0) as usize;
            let limit = arg_u64(params, "limit")?.unwrap_or(0) as usize;
            let query = EventQuery {
                entity: arg_opt_string(params, "entity"),
                kind,
                tick_from: arg_u64(params, "tick_from")?,
                tick_to: arg_u64(params, "tick_to")?,
                offset,
                limit,
            };
            let session = self.session_mut(params)?;
            let page = session.runner.query_events(&query);
            let events: Vec<Value> = page.events.iter().map(Self::event_json).collect();
            let consumed = page.offset + events.len();
            Ok(json!({
                "session_id": id,
                "run_id": session.runner.run_id(),
                "scene_revision": session.runner.scene_revision(),
                "events": events,
                "total_matching": page.total_matching,
                "offset": page.offset,
                "limit": page.limit,
                "next_offset": if consumed < page.total_matching {
                    json!(consumed)
                } else {
                    Value::Null
                },
                "provenance_key": {
                    "observed": "input applied by the runner, or a snapshot state read from the world",
                    "inferred": "derived by diffing two observed snapshots of a tick; not a directly observed fact",
                },
            }))
        }

        fn event_json(event: &CausalEvent) -> Value {
            let (kind_name, detail) = match &event.kind {
                EventKind::InputApplied { left, right, jump } => (
                    "input_applied",
                    json!({ "left": left, "right": right, "jump": jump }),
                ),
                EventKind::Movement { delta_x } => ("movement", json!({ "delta_x": delta_x })),
                EventKind::JumpImpulse {
                    delta_y,
                    resulting_y,
                } => (
                    "jump_impulse",
                    json!({ "delta_y": delta_y, "resulting_y": resulting_y }),
                ),
                EventKind::PatrolStep { delta_x, direction } => (
                    "patrol_step",
                    json!({ "delta_x": delta_x, "direction": direction }),
                ),
                EventKind::PatrolReflected { new_direction } => (
                    "patrol_reflected",
                    json!({ "new_direction": new_direction }),
                ),
                EventKind::PickupCollected => ("pickup_collected", json!({})),
                EventKind::Grounded { y } => ("grounded", json!({ "y": y })),
                EventKind::Airborne { y } => ("airborne", json!({ "y": y })),
            };
            json!({
                "seq": event.seq,
                "tick": event.tick,
                "run_id": event.run_id,
                "scene_revision": event.scene_revision,
                "entity": event.entity,
                "kind": kind_name,
                "provenance": event.provenance().name(),
                "detail": detail,
            })
        }

        /// TASK-197: stage diagnosis of a jump attempt. Observed facts
        /// (the applied input) are reported apart from inferred ones
        /// (impulse/airborne, derived from snapshot diffs); a missing
        /// inferred stage is reported as missing, never as observed.
        fn runtime_diagnose_jump(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
            let id = arg_string(params, "session_id")?;
            let entity = arg_string(params, "entity")?;
            let tick = arg_u64(params, "tick")?
                .ok_or_else(|| err("invalid_input", "argument `tick` is required".to_string()))?;
            let session = self.session_mut(params)?;
            let diagnosis = session.runner.diagnose_jump(tick, &entity);
            let mut observed_facts = Vec::new();
            let mut inferred_facts = Vec::new();
            if diagnosis.input_observed {
                observed_facts.push(format!("input_applied(jump=true)@{tick}"));
            }
            if diagnosis.impulse_observed {
                inferred_facts.push(format!("jump_impulse@{tick}"));
            }
            if diagnosis.airborne_observed {
                inferred_facts.push(format!("airborne@{tick}"));
            }
            Ok(json!({
                "session_id": id,
                "entity": entity,
                "tick": tick,
                "input_observed": diagnosis.input_observed,
                "impulse_observed": diagnosis.impulse_observed,
                "airborne_observed": diagnosis.airborne_observed,
                "input_provenance": diagnosis.input_provenance.name(),
                "impulse_provenance": diagnosis.impulse_provenance.name(),
                "airborne_provenance": diagnosis.airborne_provenance.name(),
                "first_missing_stage": diagnosis.first_missing_stage,
                "observed_facts": observed_facts,
                "inferred_facts": inferred_facts,
                "summary": diagnosis.summary,
            }))
        }

        /// TASK-197: issue a receipt for the session run, bound to
        /// scene revision + executable artefact + runtime environment
        /// (stack/protocol versions, tick dt, tolerances) + hashed
        /// input sequence. `outcome`: `"passed"` (default) or
        /// `"failed"` with optional `failure_detail`.
        fn runtime_receipt(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
            let id = arg_string(params, "session_id")?;
            let outcome_name = arg_opt_string(params, "outcome").unwrap_or_else(|| "passed".into());
            let outcome = match outcome_name.as_str() {
                "passed" => ReceiptOutcome::Passed,
                "failed" => ReceiptOutcome::Failed(
                    arg_opt_string(params, "failure_detail")
                        .unwrap_or_else(|| "failed (no detail given)".to_string()),
                ),
                other => {
                    return Err(err(
                        "invalid_input",
                        format!("argument `outcome` must be \"passed\" or \"failed\", got {other}"),
                    ));
                }
            };
            let session = self.session_mut(params)?;
            let receipt = session.runner.receipt(outcome);
            Ok(Self::receipt_json(&id, &receipt))
        }

        fn receipt_json(session_id: &str, receipt: &ValidationReceipt) -> Value {
            let outcome = match &receipt.outcome {
                ReceiptOutcome::Passed => json!("passed"),
                ReceiptOutcome::Failed(detail) => json!({ "failed": detail }),
            };
            let by_kind: Map<String, Value> = receipt
                .metrics
                .events_by_kind
                .iter()
                .map(|(k, v)| (k.clone(), json!(v)))
                .collect();
            json!({
                "session_id": session_id,
                "run_id": receipt.run_id,
                "scene_revision": receipt.scene_revision,
                "inputs_hash": receipt.inputs_hash,
                "artefact_id": receipt.artefact_id,
                "runtime_version": receipt.runtime_version,
                "protocol_version": receipt.protocol_version,
                "tick_dt_secs": receipt.tick_dt_secs,
                "tolerances": {
                    "position": receipt.tolerances.position,
                    "analytic": receipt.tolerances.analytic,
                },
                "ticks_executed": receipt.ticks_executed,
                "outcome": outcome,
                "metrics": {
                    "ticks_executed": receipt.metrics.ticks_executed,
                    "inputs_applied": receipt.metrics.inputs_applied,
                    "total_events": receipt.metrics.total_events,
                    "events_by_kind": by_kind,
                    "entities_despawned": receipt.metrics.entities_despawned,
                    "truncated": receipt.metrics.truncated,
                },
                "binding": "scene_revision + artefact_id + runtime_version + protocol_version + tick_dt_secs + tolerances + inputs_hash",
            })
        }

        /// TASK-197: verify a client-presented receipt (as issued by
        /// `runtime.receipt`) against this session's current identity.
        /// `valid:true` only when revision/inputs/tolerances/artefact/
        /// environment all match; otherwise `valid:false` with the
        /// explicit stale reason — never a PASS.
        fn runtime_verify_receipt(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
            let id = arg_string(params, "session_id")?;
            let presented = params
                .get("receipt")
                .and_then(Value::as_object)
                .ok_or_else(|| {
                    err(
                        "invalid_input",
                        "argument `receipt` must be an object".to_string(),
                    )
                })?;
            let text = |key: &str| -> Result<String, Value> {
                presented
                    .get(key)
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .ok_or_else(|| err("invalid_input", format!("receipt.{key} must be a string")))
            };
            let session = self.session_mut(params)?;
            let runner = &session.runner;
            let candidate = ValidationReceipt {
                run_id: text("run_id")?,
                scene_revision: text("scene_revision")?,
                inputs_hash: text("inputs_hash")?,
                artefact_id: text("artefact_id")?,
                runtime_version: text("runtime_version")?,
                protocol_version: presented
                    .get("protocol_version")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| {
                        err(
                            "invalid_input",
                            "receipt.protocol_version must be a non-negative integer".to_string(),
                        )
                    })? as u32,
                tick_dt_secs: presented
                    .get("tick_dt_secs")
                    .and_then(Value::as_f64)
                    .ok_or_else(|| {
                        err(
                            "invalid_input",
                            "receipt.tick_dt_secs must be a number".to_string(),
                        )
                    })? as f32,
                tolerances: {
                    let tol = presented
                        .get("tolerances")
                        .and_then(Value::as_object)
                        .ok_or_else(|| {
                            err(
                                "invalid_input",
                                "receipt.tolerances must be an object".to_string(),
                            )
                        })?;
                    let num = |key: &str| -> Result<f32, Value> {
                        tol.get(key)
                            .and_then(Value::as_f64)
                            .map(|v| v as f32)
                            .ok_or_else(|| {
                                err(
                                    "invalid_input",
                                    format!("receipt.tolerances.{key} must be a number"),
                                )
                            })
                    };
                    ReceiptTolerances {
                        position: num("position")?,
                        analytic: num("analytic")?,
                    }
                },
                ticks_executed: presented
                    .get("ticks_executed")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                metrics: runner.metrics(),
                outcome: ReceiptOutcome::Passed,
            };
            let verdict = candidate.verify_bound(
                runner.scene_revision(),
                runner.inputs(),
                ReceiptTolerances::default(),
                &current_artefact_id(),
                RUNTIME_STACK_VERSION,
                RUNTIME_PROTOCOL_VERSION,
            );
            match verdict {
                Ok(()) => Ok(json!({
                    "session_id": id,
                    "valid": true,
                    "stale": false,
                    "run_id": candidate.run_id,
                })),
                Err(reason) => Ok(json!({
                    "session_id": id,
                    "valid": false,
                    "stale": true,
                    "reason": reason,
                    "run_id": candidate.run_id,
                })),
            }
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
            let warnings: Vec<String> = result.warnings.iter().map(|w| format!("{w:?}")).collect();
            if let Some(parent) = output_path.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        err(
                            "store_error",
                            format!("cannot create export directory: {e}"),
                        )
                    })?;
                }
            }
            std::fs::write(&output_path, &result.source).map_err(|e| {
                err(
                    "store_error",
                    format!("cannot write export {}: {e}", output_path.display()),
                )
            })?;
            // Verify the artifact: re-read and hash what landed on disk.
            let written = std::fs::read(&output_path).map_err(|e| {
                err(
                    "store_error",
                    format!("cannot re-read export {}: {e}", output_path.display()),
                )
            })?;
            let sha256 = revision_of_bytes(&written);
            Ok(json!({
                "output_path": output_path.to_string_lossy(),
                "size_bytes": written.len(),
                "sha256": sha256,
                "entity_count": doc.entities.len(),
                "warnings": warnings,
            }))
        }

        /// TASK-254/TASK-267 playtest methods: same
        /// `editor_application::playtest` core the CLI and MCP tools
        /// call. `playtest.verify` plays the replay back over the
        /// reference Lab world by default, or over the world built
        /// from the optional `document` scene object (TASK-267: the
        /// fingerprint is derived from that document); a divergence
        /// is a *result* (outcome=diverged), not a transport error,
        /// while a foreign fingerprint is a typed error.
        /// Replay string argument with the canonical cap and
        /// the MCP server's exact error shape (TASK-330):
        /// `invalid_input`, "replay is N bytes, over the M byte
        /// limit" — identical code and message on both servers.
        fn arg_replay(params: &Map<String, Value>) -> Result<String, Value> {
            let replay = arg_string(params, "replay")?;
            if replay.len() > MAX_REPLAY_BYTES {
                return Err(err(
                    "invalid_input",
                    format!(
                        "replay is {} bytes, over the {MAX_REPLAY_BYTES} byte limit",
                        replay.len()
                    ),
                ));
            }
            Ok(replay)
        }

        fn playtest_radius(params: &Map<String, Value>) -> Result<u64, Value> {
            let radius = arg_u64(params, "radius")?.unwrap_or_else(default_window_radius);
            if radius > 10_000 {
                return Err(err(
                    "invalid_input",
                    format!("radius {radius} exceeds the 10000 sanity cap"),
                ));
            }
            Ok(radius)
        }

        /// Optional `document` scene object (TASK-267): absent/null
        /// keeps the reference Lab default world. TASK-330: same
        /// canonical cap and parser as the MCP server — the
        /// encoded size is checked BEFORE parsing, with the
        /// MCP's exact error shape (`invalid_input`,
        /// "scene document is N bytes, over the M byte limit").
        fn playtest_document(params: &Map<String, Value>) -> Result<Option<SceneDocument>, Value> {
            let Some(value) = params.get("document").filter(|v| !v.is_null()) else {
                return Ok(None);
            };
            let encoded = serde_json::to_vec(value).map_err(|e| {
                err(
                    "invalid_input",
                    format!("argument `document` is not serializable: {e}"),
                )
            })?;
            if encoded.len() > MAX_DOCUMENT_BYTES {
                return Err(err(
                    "invalid_input",
                    format!(
                        "scene document is {} bytes, over the {MAX_DOCUMENT_BYTES} byte limit",
                        encoded.len()
                    ),
                ));
            }
            parse_scene_document(&encoded).map(Some).map_err(|e| {
                err(
                    "invalid_input",
                    format!("document is not valid editor JSON: {e}"),
                )
            })
        }

        fn playtest_verify(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
            let replay = Self::arg_replay(params)?;
            let radius = Self::playtest_radius(params)?;
            let document = Self::playtest_document(params)?;
            let result = match &document {
                Some(doc) => {
                    verify_replay_document_text(&replay, doc, radius, &BevyDocumentPlayback)
                }
                None => verify_replay_text(&replay, radius),
            };
            result.map_err(|e: PlaytestError| err(e.code.as_str(), e.message))
        }

        fn playtest_inspect(&mut self, params: &Map<String, Value>) -> Result<Value, Value> {
            let replay = Self::arg_replay(params)?;
            let tick = arg_u64(params, "tick")?;
            let radius = Self::playtest_radius(params)?;
            let document = Self::playtest_document(params)?;
            let result = match &document {
                Some(doc) => {
                    inspect_replay_document_text(&replay, doc, tick, radius, &BevyDocumentPlayback)
                }
                None => inspect_replay_text(&replay, tick, radius),
            };
            result.map_err(|e: PlaytestError| err(e.code.as_str(), e.message))
        }

        /// TASK-280: thin wrapper over the shared
        /// `playtest::propose_correction` core. This server only
        /// decodes its arguments (required document, radius,
        /// timestamps) and encodes the typed outcome and its errors
        /// (`{code, message}` verbatim). TASK-288: staging goes into
        /// this process's one session ChangeSet service (the `Server`
        /// field), never a per-call throwaway.
        fn playtest_propose_correction(
            &mut self,
            params: &Map<String, Value>,
        ) -> Result<Value, Value> {
            let replay_text = Self::arg_replay(params)?;
            let radius = Self::playtest_radius(params)?;
            let doc = Self::playtest_document(params)?.ok_or_else(|| {
                err(
                    "invalid_input",
                    "argument `document` must be a scene JSON object".to_string(),
                )
            })?;
            let now_ms = arg_u64(params, "submitted_at_ms")?.unwrap_or_else(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0)
            });
            let entity_id = match params.get("entity_id") {
                None | Some(Value::Null) => EntityIdHint::Absent,
                Some(Value::String(raw)) => EntityIdHint::StableId(StableId::new(raw.clone())),
                Some(_) => EntityIdHint::InvalidType,
            };
            let outcome = propose_correction_with_service(
                &replay_text,
                &doc,
                radius,
                entity_id,
                now_ms,
                &self.change_sets,
            )
            .map_err(|error| match error {
                ProposeCorrectionError::InvalidEntityIdArgument => err(
                    "invalid_input",
                    ProposeCorrectionError::INVALID_ENTITY_ID_MESSAGE.to_string(),
                ),
                ProposeCorrectionError::Playtest(error) => err(error.code.as_str(), error.message),
            })?;
            Ok(outcome.to_value("method"))
        }

        fn dispatch_method(
            &mut self,
            method: &str,
            params: &Map<String, Value>,
        ) -> Result<Value, Value> {
            match method {
                "ping" => Ok(json!({ "pong": true, "protocol": RUNTIME_PROTOCOL_VERSION })),
                "runtime.launch" => self.runtime_launch(params),
                "runtime.step" => self.runtime_step(params),
                "runtime.run" => self.runtime_run(params),
                "runtime.input" => self.runtime_input(params),
                "runtime.inspect" => self.runtime_inspect(params),
                "runtime.events" => self.runtime_events(params),
                "runtime.diagnose_jump" => self.runtime_diagnose_jump(params),
                "runtime.receipt" => self.runtime_receipt(params),
                "runtime.verify_receipt" => self.runtime_verify_receipt(params),
                "runtime.cancel" => self.runtime_cancel(params),
                "runtime.close" => self.runtime_close(params),
                "runtime.export" => self.runtime_export(params),
                "playtest.verify" => self.playtest_verify(params),
                "playtest.inspect" => self.playtest_inspect(params),
                "playtest.propose_correction" => self.playtest_propose_correction(params),
                other => Err(err("invalid_input", format!("unknown method: {other}"))),
            }
        }
    }

    pub fn main() {
        let cli = Cli::parse();
        let mut server = Server {
            project_dir: cli.project_dir,
            sessions: BTreeMap::new(),
            next_session: 1,
            change_sets: Arc::new(editor_application::ChangeSetService::new()),
        };

        // Reader thread: forwards stdin lines to the executor and raises
        // the cancel flag for `runtime.cancel` requests as soon as they
        // arrive (the executor may be inside a long `runtime.run`).
        let cancel_flags: Arc<std::sync::Mutex<BTreeMap<String, Arc<AtomicBool>>>> =
            Arc::new(std::sync::Mutex::new(BTreeMap::new()));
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
                for (id, session) in &server.sessions {
                    map.insert(id.clone(), Arc::clone(&session.cancelled));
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
                    (handle(&mut server, &line), close)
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
                match server.dispatch_method(method, &params) {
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
